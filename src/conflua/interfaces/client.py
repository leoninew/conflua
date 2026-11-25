from __future__ import annotations

import json
import math
import mimetypes
from collections.abc import Mapping
from http.client import HTTPException
from pathlib import Path
from typing import Annotated, Any, NoReturn, Protocol, cast
from urllib.error import HTTPError, URLError
from urllib.parse import quote, urlencode, urlsplit
from urllib.request import HTTPRedirectHandler, Request, build_opener

from pydantic import Field

from conflua.interfaces.dto import ApiResult


class HttpResponse(Protocol):
    status: int
    headers: Mapping[str, str]

    def read(self) -> bytes: ...
    def close(self) -> None: ...


class RequestOpener(Protocol):
    def __call__(self, request: Request, *, timeout: float) -> HttpResponse: ...


class ConfluaClientError(Exception):
    def __init__(
        self,
        exit_code: int,
        code: str,
        message: str,
        *,
        request_id: str | None = None,
        http_status: int | None = None,
        outcome: str | None = None,
    ) -> None:
        super().__init__(message)
        self.exit_code = exit_code
        self.request_id = request_id
        self.error: dict[str, object] = {"code": code, "message": message}
        if http_status is not None:
            self.error["httpStatus"] = http_status
        if outcome is not None:
            self.error["outcome"] = outcome


class NoRedirectHandler(HTTPRedirectHandler):
    def redirect_request(
        self,
        req: Request,
        fp: Any,
        code: int,
        msg: str,
        headers: Any,
        newurl: str,
    ) -> None:
        return None


class ConfluaClient:
    def __init__(
        self,
        base_url: str,
        timeout: float,
        *,
        opener: RequestOpener | None = None,
        session_id: str | None = None,
        channel_id: str | None = None,
    ) -> None:
        try:
            parsed = urlsplit(base_url)
            host = parsed.hostname
            _ = parsed.port
            has_credentials = parsed.username is not None or parsed.password is not None
        except ValueError as exc:
            raise ConfluaClientError(2, "invalid_base_url", "服务地址格式无效") from exc
        if (
            parsed.scheme not in {"http", "https"}
            or not host
            or has_credentials
            or parsed.query
            or parsed.fragment
        ):
            raise ConfluaClientError(
                2, "invalid_base_url", "服务地址只能包含 HTTP(S) scheme、主机和路径"
            )
        if not math.isfinite(timeout) or timeout <= 0:
            raise ConfluaClientError(2, "invalid_timeout", "HTTP 超时必须为大于 0 的有限数值")
        self.base_url = base_url.rstrip("/")
        self.timeout = timeout
        self.session_id = session_id
        self.channel_id = channel_id
        self.opener = opener or cast(RequestOpener, build_opener(NoRedirectHandler()).open)

    def for_session(self, session_id: str) -> ConfluaClient:
        return ConfluaClient(
            self.base_url,
            self.timeout,
            opener=self.opener,
            session_id=session_id,
            channel_id=self.channel_id,
        )

    def for_channel(self, channel_id: str) -> ConfluaClient:
        return ConfluaClient(
            self.base_url,
            self.timeout,
            opener=self.opener,
            session_id=self.session_id,
            channel_id=channel_id,
        )

    def _member_id(self, room_id: str, member_id: str | None = None) -> str:
        if member_id is not None:
            return member_id
        if not self.session_id:
            raise ConfluaClientError(2, "session_required", "当前调用没有 Codex 会话上下文")
        result = self.request(
            "GET", f"{self._channel_path(room_id)}/session/{_segment(self.session_id)}/member"
        )
        if not isinstance(result.data, dict) or not isinstance(result.data.get("id"), str):
            raise ConfluaClientError(
                4, "invalid_response", "Conflua 未返回成员身份", request_id=result.request_id
            )
        return str(result.data["id"])

    def request(
        self,
        method: str,
        path: str,
        *,
        params: Mapping[str, str | int | None] | None = None,
        body: Mapping[str, object] | None = None,
    ) -> ApiResult:
        encoded_body = (
            json.dumps(body, ensure_ascii=False).encode("utf-8") if body is not None else None
        )
        return self._request_encoded(method, path, params, encoded_body, "application/json")

    def _request_encoded(
        self,
        method: str,
        path: str,
        params: Mapping[str, str | int | None] | None,
        body: bytes | None,
        content_type: str | None,
    ) -> ApiResult:
        query = urlencode(
            [(key, value) for key, value in (params or {}).items() if value is not None]
        )
        url = f"{self.base_url}/{path.lstrip('/')}"
        if query:
            url = f"{url}?{query}"
        headers = {"Accept": "application/json", "X-Conflua-Image-Paths": "local"}
        if self.session_id:
            headers["X-Conflua-Session-Id"] = self.session_id
        if body is not None and content_type is not None:
            headers["Content-Type"] = content_type
        request = Request(url, data=body, headers=headers, method=method)
        is_write = method.upper() not in {"GET", "HEAD", "OPTIONS"}
        request_id = None

        try:
            try:
                response = self.opener(request, timeout=self.timeout)
            except HTTPError as exc:
                response = cast(HttpResponse, exc)
            try:
                status = response.status
                request_id = _header(response.headers, "X-Request-Id")
                response_body = response.read()
            finally:
                response.close()
        except KeyboardInterrupt as exc:
            raise ConfluaClientError(
                130,
                "interrupted",
                "请求已中断；写入结果请先查询服务记录" if is_write else "请求已中断",
                request_id=request_id,
                outcome="unknown" if is_write else None,
            ) from exc
        except (URLError, OSError, HTTPException) as exc:
            raise ConfluaClientError(
                5,
                "transport_error",
                "无法取得 Conflua HTTP 响应；写入结果请先查询服务记录"
                if is_write
                else "无法取得 Conflua HTTP 响应，请检查服务地址和运行状态",
                request_id=request_id,
                outcome="unknown" if is_write else None,
            ) from exc

        if not 200 <= status < 300:
            self._raise_http_error(status, response_body, request_id, is_write)
        try:
            data = _decode_json(response_body)
        except (UnicodeDecodeError, json.JSONDecodeError) as exc:
            raise ConfluaClientError(
                4,
                "invalid_response",
                "Conflua 返回的响应不是有效 JSON",
                request_id=request_id,
                http_status=status,
                outcome="unknown" if is_write else None,
            ) from exc
        return ApiResult(data, request_id)

    def request_multipart(
        self,
        method: str,
        path: str,
        *,
        field_name: str,
        filename: str,
        content: bytes,
        media_type: str | None = None,
    ) -> ApiResult:
        """Send one local file as multipart/form-data and decode its JSON response."""
        boundary = "----conflua-" + format(id(content), "x")
        part_type = media_type or mimetypes.guess_type(filename)[0] or "application/octet-stream"
        body = b"".join(
            (
                f"--{boundary}\r\n".encode(),
                (
                    f'Content-Disposition: form-data; name="{field_name}"; '
                    f'filename="{Path(filename).name}"\r\n'
                ).encode(),
                f"Content-Type: {part_type}\r\n\r\n".encode(),
                content,
                f"\r\n--{boundary}--\r\n".encode(),
            )
        )
        return self._request_encoded(
            method,
            path,
            None,
            body,
            f"multipart/form-data; boundary={boundary}",
        )

    @staticmethod
    def _raise_http_error(
        status: int,
        response_body: bytes,
        header_request_id: str | None,
        is_write: bool,
    ) -> NoReturn:
        try:
            payload = _decode_json(response_body)
        except (UnicodeDecodeError, json.JSONDecodeError):
            payload = None
        error = payload if isinstance(payload, dict) else {}
        request_id = header_request_id
        api_code = _string(error.get("code"))
        message = _string(error.get("error"))
        body_request_id = _string(error.get("requestId"))
        if not (api_code and message and body_request_id):
            api_code = "invalid_response"
            message = f"Conflua 返回 HTTP {status}，错误响应不符合约定"
        else:
            request_id = body_request_id
        server_outcome = _string(error.get("outcome"))
        rejected = 400 <= status < 500
        failure = ConfluaClientError(
            3 if rejected else 4,
            api_code,
            message,
            request_id=request_id,
            http_status=status,
            outcome=(server_outcome or ("rejected" if rejected else "unknown"))
            if is_write
            else None,
        )
        for key in ("sessionId", "recovery"):
            value = _string(error.get(key))
            if value is not None:
                failure.error[key] = value
        raise failure

    def room_list(self) -> ApiResult:
        """List the available chatrooms."""
        return self.request("GET", "/api/room")

    def channel_list(self, room_id: str) -> ApiResult:
        """List channels and their working directories."""
        return self.request("GET", f"{_room_path(room_id)}/channel")

    def channel_get(self, room_id: str, channel_id: str) -> ApiResult:
        """Look up a channel creation result without sending another create request."""
        return self.request("GET", f"{_room_path(room_id)}/channel/{_segment(channel_id)}")

    def channel_create(
        self, room_id: str, name: str, use_worktree: bool = False, description: str = ""
    ) -> ApiResult:
        """Create a channel, optionally with a worktree from current HEAD. Keep the returned ID."""
        path = f"{_room_path(room_id)}/channel"
        issued = self.request("POST", f"{path}/issue-id")
        channel_id = (
            _string(issued.data.get("channelId")) if isinstance(issued.data, dict) else None
        )
        if channel_id is None:
            raise ConfluaClientError(
                4, "invalid_response", "Conflua 未返回频道编号", request_id=issued.request_id
            )
        try:
            return self.request(
                "POST",
                path,
                body={
                    "name": name,
                    "description": description,
                    "useWorktree": use_worktree,
                    "channelId": channel_id,
                },
            )
        except ConfluaClientError as exc:
            exc.error["channelId"] = channel_id
            raise

    def channel_archive(self, room_id: str, target_channel_id: str) -> ApiResult:
        """Hide a non-default channel by status, preserving all resources and deliveries."""
        return self.request(
            "POST", f"{_room_path(room_id)}/channel/{_segment(target_channel_id)}/archive"
        )

    def channel_update(
        self, room_id: str, target_channel_id: str, name: str, description: str = ""
    ) -> ApiResult:
        """Update channel display metadata without changing its working directory."""
        return self.request(
            "PATCH",
            f"{_room_path(room_id)}/channel/{_segment(target_channel_id)}",
            body={"name": name, "description": description},
        )

    def channel_delete(self, room_id: str, target_channel_id: str) -> ApiResult:
        """Delete a non-default channel and its active membership."""
        return self.request(
            "DELETE", f"{_room_path(room_id)}/channel/{_segment(target_channel_id)}"
        )

    def room_create(self, name: str, workspace_path: str) -> ApiResult:
        """Create a chatroom for an absolute workspace directory."""
        return self.request(
            "POST", "/api/room", body={"name": name, "workspacePath": workspace_path}
        )

    def room_update(self, room_id: str, name: str, workspace_path: str | None = None) -> ApiResult:
        """Update a chatroom name and optionally its managed workspace path."""
        return self.request(
            "PATCH",
            f"{_room_path(room_id)}",
            body={"name": name, "workspacePath": workspace_path},
        )

    def room_delete(self, room_id: str) -> ApiResult:
        """Delete a chatroom and its persisted resources."""
        return self.request("DELETE", f"{_room_path(room_id)}")

    def room_clear(self, room_id: str) -> ApiResult:
        """Clear the selected channel's room resources while preserving the channel."""
        return self.request("POST", f"{self._channel_path(room_id)}/clear")

    def room_get(
        self,
        room_id: str,
        topic_id: str | None = None,
        member_id: str | None = None,
        before_seq: Annotated[int | None, Field(ge=1)] = None,
        limit: Annotated[int, Field(ge=1, le=200)] = 50,
        keyword: Annotated[str | None, Field(max_length=200)] = None,
    ) -> ApiResult:
        """Read the selected channel snapshot and messages; member_id matches sender or recipients.

        topic_id and member_id are intersected. keyword is a literal content substring;
        before_seq is exclusive and limit is 1..200.
        """
        return self.request(
            "GET",
            f"{self._channel_path(room_id)}/snapshot",
            params={
                "topic_id": topic_id,
                "member_id": member_id,
                "keyword": keyword,
                "before_seq": before_seq,
                "limit": limit,
            },
        )

    def room_metadata(self, room_id: str) -> ApiResult:
        """Read channel resources, delivery counts, query positions and the event cursor."""
        return self.request("GET", f"{self._channel_path(room_id)}/metadata")

    def room_events(self, room_id: str, after_event_id: int = 0, limit: int = 200) -> ApiResult:
        """Read one bounded page of persisted channel events after the supplied cursor."""
        return self.request(
            "GET",
            f"{self._channel_path(room_id)}/event",
            params={"after_event_id": after_event_id, "limit": limit},
        )

    def topic_list(self, room_id: str) -> ApiResult:
        """List room topics, including records marked deleted_at."""
        result = self.room_metadata(room_id)
        return ApiResult(self._rows(result, "topics"), result.request_id)

    def topic_create(self, room_id: str, name: str, description: str = "") -> ApiResult:
        """Create a topic; its creation is independent of member forms."""
        return self.request(
            "POST",
            f"{self._channel_path(room_id)}/topic",
            body={"name": name, "description": description},
        )

    def topic_update(self, room_id: str, topic_id: str, name: str, description: str) -> ApiResult:
        """Update a topic's name and description; an empty description clears it."""
        return self.request(
            "PATCH",
            f"{self._channel_path(room_id)}/topic/{_segment(topic_id)}",
            body={"name": name, "description": description},
        )

    def topic_delete(self, room_id: str, topic_id: str) -> ApiResult:
        """Delete a topic and clear its subscriptions without changing saved deliveries."""
        return self.request("DELETE", f"{self._channel_path(room_id)}/topic/{_segment(topic_id)}")

    def topic_set_activation(self, room_id: str, topic_id: str, is_active: bool) -> ApiResult:
        """Enable or disable a topic in the selected channel."""
        return self.request(
            "PUT",
            f"{self._channel_path(room_id)}/topic/{_segment(topic_id)}/activation",
            body={"isActive": is_active},
        )

    def member_list(self, room_id: str) -> ApiResult:
        """List members and their subscriptions, including records marked deleted_at."""
        result = self.room_metadata(room_id)
        return ApiResult(self._rows(result, "members"), result.request_id)

    def member_sessions(self, room_id: str) -> ApiResult:
        """Refresh Codex session candidates for the room's directory and their usability."""
        return self.request("GET", f"{self._channel_path(room_id)}/session")

    def member_add(
        self, room_id: str, session_id: str, name: str, topic_ids: list[str] | None = None
    ) -> ApiResult:
        """Join a usable existing Codex session; subscriptions can be empty."""
        return self.request(
            "POST",
            f"{self._channel_path(room_id)}/member",
            body={"sessionId": session_id, "name": name, "topicIds": topic_ids or []},
        )

    def member_create(
        self,
        room_id: str,
        name: str,
        model: str,
        cwd: str | None = None,
        topic_ids: list[str] | None = None,
        role_id: str | None = None,
    ) -> ApiResult:
        """Create a Codex session in the channel directory and join it as a member."""
        body: dict[str, object] = {
            "name": name,
            "model": model,
            "topicIds": topic_ids or [],
        }
        if cwd is not None:
            body["cwd"] = cwd
        if role_id is not None:
            body["roleId"] = role_id
        return self.request("POST", f"{self._channel_path(room_id)}/session", body=body)

    def member_update(
        self, room_id: str, member_id: str, name: str, topic_ids: list[str] | None = None
    ) -> ApiResult:
        """Update a member's name and subscriptions; omitted topic_ids clears subscriptions."""
        return self.request(
            "PATCH",
            self._member_path(room_id, member_id),
            body={"name": name, "topicIds": topic_ids or []},
        )

    def member_delete(self, room_id: str, member_id: str) -> ApiResult:
        """Remove a member from new routing without modifying its original Codex session."""
        return self.request("DELETE", self._member_path(room_id, member_id))

    def member_interrupt(self, room_id: str, member_id: str) -> ApiResult:
        """Interrupt a running member turn; the server reports when it was not running."""
        return self.request("POST", f"{self._member_path(room_id, member_id)}/interrupt")

    def member_model(self, room_id: str, member_id: str) -> ApiResult:
        """Read the bound session's model catalog and current model."""
        return self.request("GET", f"{self._member_path(room_id, member_id)}/model")

    def member_model_update(
        self, room_id: str, member_id: str, session_id: str, model: str
    ) -> ApiResult:
        """Set the model for subsequent turns, bound to the expected session ID."""
        return self.request(
            "PATCH",
            f"{self._member_path(room_id, member_id)}/model",
            body={"sessionId": session_id, "model": model},
        )

    def member_catalog(self, room_id: str, member_id: str | None = None) -> ApiResult:
        """Read room/project context, active topic/member IDs and this member's subscriptions."""
        return self.request(
            "GET", f"{self._member_path(room_id, self._member_id(room_id, member_id))}/catalog"
        )

    def member_context(
        self,
        room_id: str,
        member_id: str | None = None,
        message_id: str | None = None,
        topic_id: str | None = None,
        keyword: str | None = None,
        before_seq: int | None = None,
        after_seq: int | None = None,
        limit: int = 50,
    ) -> ApiResult:
        """Read recent messages visible to this member, optionally selecting a subscribed topic,
        literal keyword or single message. Own publications are also visible. A message ID
        excludes other filters. Choose at most one cursor direction; limit is 1..200.
        Records returned are persisted as provided and advance query positions, not read receipts.
        """
        values = {
            "messageId": message_id,
            "topicId": topic_id,
            "keyword": keyword,
            "beforeSeq": before_seq,
            "afterSeq": after_seq,
            "limit": limit,
        }
        return self.request(
            "POST",
            f"{self._member_path(room_id, self._member_id(room_id, member_id))}/context",
            body={key: value for key, value in values.items() if value is not None},
        )

    def member_positions(self, room_id: str, member_id: str | None = None) -> ApiResult:
        """Read this member's topic query positions and later message counts, without advancing."""
        return self.request(
            "GET", f"{self._member_path(room_id, self._member_id(room_id, member_id))}/position"
        )

    def message_list(
        self,
        room_id: str,
        topic_id: str | None = None,
        member_id: str | None = None,
        before_seq: Annotated[int | None, Field(ge=1)] = None,
        limit: Annotated[int, Field(ge=1, le=200)] = 50,
        keyword: Annotated[str | None, Field(max_length=200)] = None,
    ) -> ApiResult:
        """Read messages; member_id matches sender or actual recipients.

        topic_id and member_id are intersected. keyword is a literal content substring;
        before_seq is exclusive and limit is 1..200.
        """
        return self.request(
            "GET",
            f"{self._channel_path(room_id)}/message",
            params={
                "topic_id": topic_id,
                "member_id": member_id,
                "keyword": keyword,
                "before_seq": before_seq,
                "limit": limit,
            },
        )

    def queue_list(
        self,
        room_id: str,
        topic_id: str | None = None,
        member_id: str | None = None,
        before_seq: Annotated[int | None, Field(ge=1)] = None,
        limit: Annotated[int, Field(ge=1, le=200)] = 50,
    ) -> ApiResult:
        """Read current active queue messages, newest first, paging toward older seq values.

        A message is active when it has an undeleted pending, submitting or queued delivery.
        member_id matches sender or saved recipient; topic_id and member_id are intersected.
        """
        return self.request(
            "GET",
            f"{self._channel_path(room_id)}/queue",
            params={
                "topic_id": topic_id,
                "member_id": member_id,
                "before_seq": before_seq,
                "limit": limit,
            },
        )

    def queue_clear(
        self,
        room_id: str,
        topic_id: str | None = None,
        member_id: str | None = None,
        clear_codex: bool = False,
    ) -> ApiResult:
        """Remove unfinished deliveries from every matching message, preserving history.

        member_id matches sender or saved recipient and affects all unfinished Agent deliveries
        on matching messages. Defaults to Conflua only. Set clear_codex=true to also delete waiting
        Codex items identified by Conflua receipts in scope, including previously cleared records.
        Does not interrupt running turns. An unknown outcome must not be retried blindly.
        """
        result = self.request(
            "DELETE",
            f"{self._channel_path(room_id)}/queue",
            params={
                "topic_id": topic_id,
                "member_id": member_id,
                "clear_codex": "true" if clear_codex else None,
            },
        )
        if clear_codex and (
            not isinstance(result.data, dict) or not isinstance(result.data.get("codexQueue"), dict)
        ):
            raise ConfluaClientError(
                4,
                "invalid_response",
                "服务未返回 Codex 队列清理结果；Conflua 记录可能已清空，请核对服务版本",
                request_id=result.request_id,
                outcome="unknown",
            )
        return result

    def queue_delete_message(self, room_id: str, message_id: str) -> ApiResult:
        """Remove unfinished deliveries for one message while preserving its history."""
        return self.request("DELETE", f"{self._channel_path(room_id)}/queue/{_segment(message_id)}")

    def activity(self, room_id: str) -> ApiResult:
        """Read lightweight activity, positions, summary and event cursor for a channel."""
        return self.request("GET", f"{self._channel_path(room_id)}/activity")

    def message_updates(
        self,
        room_id: str,
        message_ids: list[str],
        retained_ids: list[str] | None = None,
        topic_id: str | None = None,
        member_id: str | None = None,
        keyword: str | None = None,
    ) -> ApiResult:
        """Read a bounded batch of messages and retain selected current messages."""
        if len(message_ids) > 200 or len(retained_ids or []) > 200:
            raise ConfluaClientError(2, "message_ids_limit", "消息 ID 每批最多 200 个")
        if keyword is not None and len(keyword) > 200:
            raise ConfluaClientError(2, "keyword_too_long", "关键词最多 200 字符")
        return self.request(
            "POST",
            f"{self._channel_path(room_id)}/message/updates",
            body={
                "messageIds": message_ids,
                "retainedIds": retained_ids or [],
                "topicId": topic_id,
                "memberId": member_id,
                "keyword": keyword,
            },
        )

    def message_get(self, room_id: str, message_id: str) -> ApiResult:
        """Read one saved message and its persisted per-member delivery history."""
        return self.request("GET", f"{self._channel_path(room_id)}/message/{_segment(message_id)}")

    def message_publish(
        self,
        room_id: str,
        publication_id: str,
        content: str,
        topic_ids: list[str] | None = None,
        mentioned_member_ids: list[str] | None = None,
        reply_to_message_id: str | None = None,
        as_member: str | None = None,
    ) -> ApiResult:
        """Publish with explicit topics and/or member mentions, including the human user.
        as_member selects an active member publisher (excluded from recipients); otherwise
        publish as the room user. Retain publication_id for lookup if the outcome is unknown.
        References do not inherit targets. A saved message does not confirm queue reception.
        """
        if not topic_ids and not mentioned_member_ids:
            raise ConfluaClientError(
                2,
                "message_targets_required",
                "消息至少需要一个话题或直接提及成员",
            )
        publisher = self._member_id(room_id, as_member) if self.session_id else as_member
        path = (
            self._member_path(room_id, publisher)
            if publisher is not None
            else self._channel_path(room_id)
        )
        return self.request(
            "POST",
            f"{path}/message",
            body={
                "publicationId": publication_id,
                "content": content,
                "topicIds": topic_ids or [],
                "mentionedMemberIds": mentioned_member_ids or [],
                "replyToMessageId": reply_to_message_id,
            },
        )

    def publication_get(
        self, room_id: str, publication_id: str, as_member: str | None = None
    ) -> ApiResult:
        """Find the original saved publication without sending again; use the same as_member."""
        publisher = self._member_id(room_id, as_member) if self.session_id else as_member
        path = (
            self._member_path(room_id, publisher)
            if publisher is not None
            else self._channel_path(room_id)
        )
        return self.request("GET", f"{path}/publication/{_segment(publication_id)}")

    def delivery_list(
        self,
        room_id: str,
        message_id: str,
        status: str | None = None,
        member_id: str | None = None,
    ) -> ApiResult:
        """Read persisted delivery history, optionally filtering status and recipient.

        Original status and deleted_at are preserved; use queue_list for the active queue.
        """
        result = self.message_get(room_id, message_id)
        deliveries = [
            row
            for row in self._rows(result, "deliveries")
            if (status is None or row.get("status") == status)
            and (member_id is None or row.get("targetMemberId") == member_id)
        ]
        return ApiResult({"messageId": message_id, "deliveries": deliveries}, result.request_id)

    def delivery_get(self, room_id: str, message_id: str, delivery_id: str) -> ApiResult:
        """Read one delivery's persisted queue/reception evidence."""
        result = self.message_get(room_id, message_id)
        for delivery in self._rows(result, "deliveries"):
            if delivery.get("id") == delivery_id:
                return ApiResult(delivery, result.request_id)
        raise ConfluaClientError(
            3, "delivery_not_found", "消息中不存在该投递记录", request_id=result.request_id
        )

    def image_upload(self, room_id: str, file_path: str) -> ApiResult:
        """Upload one local image and return its service URL and Markdown snippet."""
        path = Path(file_path)
        try:
            content = path.read_bytes()
        except OSError as exc:
            raise ConfluaClientError(2, "image_file_unreadable", "无法读取图片文件") from exc
        return self.request_multipart(
            "POST",
            f"{self._channel_path(room_id)}/image",
            field_name="file",
            filename=path.name,
            content=content,
        )

    def image_read(self, room_id: str, image_id: str) -> ApiResult:
        """Return the binary image endpoint; callers fetch it with the returned URL."""
        path = f"{self._channel_path(room_id)}/image/{_segment(image_id)}"
        return ApiResult({"imageId": image_id, "url": f"{self.base_url}{path}"}, None)

    def member_role_list(self) -> ApiResult:
        """List active and inactive member roles."""
        return self.request("GET", "/api/member-role")

    def member_role_create(self, name: str, prompt: str, is_active: bool = True) -> ApiResult:
        return self.request(
            "POST",
            "/api/member-role",
            body={"name": name, "prompt": prompt, "isActive": is_active},
        )

    def member_role_update(
        self, role_id: str, name: str, prompt: str, is_active: bool = True
    ) -> ApiResult:
        return self.request(
            "PATCH",
            f"/api/member-role/{_segment(role_id)}",
            body={"name": name, "prompt": prompt, "isActive": is_active},
        )

    def member_role_set_activation(self, role_id: str, is_active: bool) -> ApiResult:
        return self.request(
            "PUT",
            f"/api/member-role/{_segment(role_id)}/activation",
            body={"isActive": is_active},
        )

    def member_role_delete(self, role_id: str) -> ApiResult:
        return self.request("DELETE", f"/api/member-role/{_segment(role_id)}")

    def _channel_path(self, room_id: str) -> str:
        if not self.channel_id:
            raise ConfluaClientError(2, "channel_required", "请显式指定频道 ID")
        return f"{_room_path(room_id)}/channel/{_segment(self.channel_id)}"

    def _member_path(self, room_id: str, member_id: str) -> str:
        return f"{self._channel_path(room_id)}/member/{_segment(member_id)}"

    @staticmethod
    def _rows(result: ApiResult, field: str) -> list[dict[str, Any]]:
        if not isinstance(result.data, dict):
            raise ConfluaClientError(
                4, "invalid_response", "Conflua 返回的 JSON 结构无效", request_id=result.request_id
            )
        value = result.data.get(field)
        if not isinstance(value, list) or any(not isinstance(row, dict) for row in value):
            raise ConfluaClientError(
                4, "invalid_response", "Conflua 返回的 JSON 列表无效", request_id=result.request_id
            )
        return value


def _segment(value: str) -> str:
    return quote(value, safe="")


def _room_path(room_id: str) -> str:
    return f"/api/room/{_segment(room_id)}"


def _string(value: object) -> str | None:
    return value if isinstance(value, str) and value.strip() else None


def _header(headers: Mapping[str, str], name: str) -> str | None:
    lowered = name.casefold()
    return next((value for key, value in headers.items() if key.casefold() == lowered), None)


def _decode_json(response_body: bytes) -> object:
    if not response_body:
        return None
    return json.loads(response_body.decode("utf-8"))
