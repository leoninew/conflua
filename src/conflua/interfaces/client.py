from __future__ import annotations

import errno
import json
import math
import mimetypes
import sys
from collections.abc import Callable, Mapping
from http.client import HTTPException
from pathlib import Path
from typing import Annotated, Any, NoReturn, cast
from urllib.error import HTTPError, URLError
from urllib.parse import quote, urlencode, urlsplit
from urllib.request import HTTPSHandler, Request, build_opener

from pydantic import Field

from conflua.application.dto.members import ExistingMemberSession, NewMemberSession
from conflua.application.dto.preferences import (
    AntigravityPermission,
    ClaudePermission,
    CodexPermission,
    GrokPermission,
    LanguagePreference,
    ThemePreference,
)
from conflua.domain.rooms.models import (
    AgentRuntime,
    CapabilityReference,
    ChannelListStatus,
    TaskStatus,
)
from conflua.interfaces.dto import ApiResult
from conflua.interfaces.errors import ConfluaClientError
from conflua.interfaces.timeouts import HttpTimeoutProfile, resolve_http_timeout
from conflua.interfaces.transport import HttpResponse, NoRedirectHandler, RequestOpener


def _validate_base_url(base_url: str) -> str:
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
    return base_url.rstrip("/")


_MODEL_RECOVERY_MESSAGES = {
    "check_codex_cli": "无法启动 Codex CLI。请检查 Conflua 服务进程的 PATH，"
    "或在智能体设置中指定可执行文件的完整路径，并确认有执行权限。",
    "check_antigravity_cli": "无法启动 Antigravity CLI。请检查 Conflua 服务进程的 PATH，"
    "或在智能体设置中指定可执行文件的完整路径，并确认有执行权限。",
    "check_grok_cli": "无法启动 Grok Build CLI。请检查 Conflua 服务进程的 PATH，"
    "或在智能体设置中指定可执行文件的完整路径，并确认有执行权限。",
    "check_grok_login": "Grok Build 认证失败，请检查 CLI 登录状态",
    "check_claude_cli": "无法启动 Claude Code CLI。请检查 Conflua 服务进程的 PATH，"
    "或在智能体设置中指定可执行文件的完整路径，并确认有执行权限。",
    "check_claude_login": "Claude Code 认证失败，请检查 CLI 登录状态",
}
_DESKTOP_EXITED_PUBLISH_MESSAGE = "Conflua 已退出。请等应用重新打开后再发布，无需排查或反复重试。"
_DESKTOP_EXITED_MESSAGE = "Conflua 已退出。请等应用重新打开后再试，无需排查或反复重试。"


def _is_loopback_url(base_url: str) -> bool:
    try:
        hostname = urlsplit(base_url).hostname
    except ValueError:
        return False
    return hostname in {"127.0.0.1", "localhost", "::1"}


def _is_connection_refused(exc: BaseException) -> bool:
    current: BaseException | None = exc
    seen: set[int] = set()
    while current is not None and id(current) not in seen:
        seen.add(id(current))
        if isinstance(current, ConnectionRefusedError):
            return True
        if isinstance(current, OSError) and (
            current.errno == errno.ECONNREFUSED
            or (sys.platform == "win32" and getattr(current, "winerror", None) == 10061)
        ):
            return True
        reason = getattr(current, "reason", None)
        if isinstance(reason, BaseException):
            current = reason
            continue
        current = current.__cause__ or current.__context__
    return False


def _desktop_exited_message(method: str, path: str) -> str:
    if method.upper() == "POST" and path.rstrip("/").endswith("/message"):
        return _DESKTOP_EXITED_PUBLISH_MESSAGE
    return _DESKTOP_EXITED_MESSAGE


def _default_desktop_exited() -> bool:
    from conflua.bootstrap.desktop_runtime import is_desktop_exited
    from conflua.bootstrap.paths import user_data_root

    return is_desktop_exited(user_data_root())


def _build_default_opener(base_url: str) -> RequestOpener:
    if urlsplit(base_url).scheme == "https":
        from conflua.infrastructure.tls import create_client_ssl_context

        return cast(
            RequestOpener,
            build_opener(
                HTTPSHandler(context=create_client_ssl_context()),
                NoRedirectHandler(),
            ).open,
        )
    return cast(RequestOpener, build_opener(NoRedirectHandler()).open)


class ConfluaClient:
    def __init__(
        self,
        base_url: str,
        timeout: float | None = None,
        *,
        opener: RequestOpener | None = None,
        session_id: str | None = None,
        channel_id: str | None = None,
        validate_url: bool = True,
        desktop_exited: Callable[[], bool] | None = None,
    ) -> None:
        if timeout is not None and (not math.isfinite(timeout) or timeout <= 0):
            raise ConfluaClientError(2, "invalid_timeout", "HTTP 超时必须为大于 0 的有限数值")
        self.base_url = _validate_base_url(base_url) if validate_url else base_url.rstrip("/")
        self.timeout = timeout
        self.session_id = session_id
        self.channel_id = channel_id
        self.opener = opener or _build_default_opener(self.base_url)
        if desktop_exited is not None:
            self._desktop_exited = desktop_exited
        elif opener is None:
            self._desktop_exited = _default_desktop_exited
        else:
            self._desktop_exited = lambda: False

    def for_session(self, session_id: str) -> ConfluaClient:
        return ConfluaClient(
            self.base_url,
            self.timeout,
            opener=self.opener,
            session_id=session_id,
            channel_id=self.channel_id,
            validate_url=False,
            desktop_exited=self._desktop_exited,
        )

    def for_channel(self, channel_id: str) -> ConfluaClient:
        return ConfluaClient(
            self.base_url,
            self.timeout,
            opener=self.opener,
            session_id=self.session_id,
            channel_id=channel_id,
            validate_url=False,
            desktop_exited=self._desktop_exited,
        )

    def _message_id(self, message_id: str | None, message_seq: int | None) -> str:
        if (message_id is None) == (message_seq is None):
            raise ConfluaClientError(
                2, "message_selector_invalid", "请提供 message_id 或 message_seq 中的一个"
            )
        if message_id is not None:
            return message_id
        assert message_seq is not None
        result = self.request("GET", f"{self._channel_path()}/message/by-seq/{message_seq}")
        resolved = _string(result.data.get("id")) if isinstance(result.data, dict) else None
        if resolved is None:
            raise ConfluaClientError(
                4, "invalid_response", "Conflua 未返回消息编号", request_id=result.request_id
            )
        return resolved

    def _member_id(self, member_id: str | None = None) -> str:
        if member_id is not None:
            return member_id
        if not self.session_id:
            raise ConfluaClientError(2, "session_required", "当前调用没有会话上下文")
        result = self.request(
            "GET", f"{self._channel_path()}/session/{_segment(self.session_id)}/member"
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
        timeout_profile: HttpTimeoutProfile = HttpTimeoutProfile.FAST,
        timeout: float | None = None,
    ) -> ApiResult:
        encoded_body = (
            json.dumps(body, ensure_ascii=False).encode("utf-8") if body is not None else None
        )
        return self._request_encoded(
            method,
            path,
            params,
            encoded_body,
            "application/json",
            timeout_profile=timeout_profile,
            timeout=timeout,
        )

    def _request_encoded(
        self,
        method: str,
        path: str,
        params: Mapping[str, str | int | None] | None,
        body: bytes | None,
        content_type: str | None,
        *,
        timeout_profile: HttpTimeoutProfile,
        timeout: float | None = None,
    ) -> ApiResult:
        query = urlencode(
            [(key, value) for key, value in (params or {}).items() if value is not None]
        )
        base_url = _validate_base_url(self.base_url)
        url = f"{base_url}/{path.lstrip('/')}"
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
        effective_timeout = resolve_http_timeout(
            timeout_profile, self.timeout if timeout is None else timeout
        )

        try:
            try:
                response = self.opener(request, timeout=effective_timeout)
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
            if (
                _is_connection_refused(exc)
                and _is_loopback_url(base_url)
                and self._desktop_exited()
            ):
                raise ConfluaClientError(
                    5,
                    "conflua_exited",
                    _desktop_exited_message(method, path),
                    request_id=request_id,
                    outcome="rejected" if is_write else None,
                ) from exc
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
        timeout_profile: HttpTimeoutProfile = HttpTimeoutProfile.RUNTIME,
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
            timeout_profile=timeout_profile,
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
        recovery = _string(error.get("recovery"))
        if api_code == "session_model_unavailable" and recovery in _MODEL_RECOVERY_MESSAGES:
            message = _MODEL_RECOVERY_MESSAGES[recovery]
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
        for key in ("sessionId", "recovery", "roomId", "channelId", "groupId"):
            value = _string(error.get(key))
            if value is not None:
                failure.error[key] = value
        for key in ("bindings", "sessionCloseFailures"):
            value = error.get(key)
            if isinstance(value, list):
                failure.error[key] = value
        for key in ("member", "sessionClose", "channel"):
            value = error.get(key)
            if isinstance(value, dict):
                failure.error[key] = value
        details = error.get("details")
        if api_code == "member_update_partial" and isinstance(details, dict):
            failure.error["details"] = details
        raise failure

    def preferences_get(self) -> ApiResult:
        """Read global preferences, including agent paths, permissions, models and HTTPS_PROXY."""
        return self.request("GET", "/api/preferences")

    def preferences_update(
        self,
        language: LanguagePreference | None = None,
        theme: ThemePreference | None = None,
        codex_path: str | None = None,
        codex_permission: CodexPermission | None = None,
        antigravity_path: str | None = None,
        antigravity_permission: AntigravityPermission | None = None,
        codex_models: list[str] | None = None,
        antigravity_models: list[str] | None = None,
        codex_https_proxy: str | None = None,
        antigravity_https_proxy: str | None = None,
        grok_path: str | None = None,
        grok_permission: GrokPermission | None = None,
        grok_models: list[str] | None = None,
        grok_https_proxy: str | None = None,
        claude_path: str | None = None,
        claude_permission: ClaudePermission | None = None,
        claude_models: list[str] | None = None,
        claude_https_proxy: str | None = None,
        user_name: str | None = None,
    ) -> ApiResult:
        """Update global preferences or agent settings.

        Pass [] for models to allow all models, '' to clear user_name or inherit HTTPS_PROXY.
        """
        body: dict[str, object] = {}
        if language is not None:
            body["language"] = language
        if theme is not None:
            body["theme"] = theme
        if user_name is not None:
            body["userName"] = user_name
        agents: dict[str, object] = {}
        codex: dict[str, object] = {}
        if codex_path is not None:
            codex["path"] = codex_path
        if codex_permission is not None:
            codex["permission"] = codex_permission
        if codex_models is not None:
            codex["models"] = codex_models
        if codex_https_proxy is not None:
            codex["HTTPS_PROXY"] = codex_https_proxy
        if codex:
            agents["codex"] = codex
        antigravity: dict[str, object] = {}
        if antigravity_path is not None:
            antigravity["path"] = antigravity_path
        if antigravity_permission is not None:
            antigravity["permission"] = antigravity_permission
        if antigravity_models is not None:
            antigravity["models"] = antigravity_models
        if antigravity_https_proxy is not None:
            antigravity["HTTPS_PROXY"] = antigravity_https_proxy
        if antigravity:
            agents["antigravity"] = antigravity
        grok = {
            key: value
            for key, value in (
                ("path", grok_path),
                ("permission", grok_permission),
                ("models", grok_models),
                ("HTTPS_PROXY", grok_https_proxy),
            )
            if value is not None
        }
        if grok:
            agents["grok"] = grok
        claude = {
            key: value
            for key, value in (
                ("path", claude_path),
                ("permission", claude_permission),
                ("models", claude_models),
                ("HTTPS_PROXY", claude_https_proxy),
            )
            if value is not None
        }
        if claude:
            agents["claude"] = claude
        if agents:
            body["agents"] = agents
        if not body:
            raise ConfluaClientError(2, "update_fields_required", "请指定要更新的偏好设置")
        return self.request("PATCH", "/api/preferences", body=body)

    def preferences_apply_codex_proxy(self, confirmed: bool = False) -> ApiResult:
        """Restart the default shared Codex daemon to apply the saved HTTPS_PROXY.

        Only call with confirmed=True when explicitly authorized, as active Codex
        sessions may be interrupted.
        """
        if not confirmed:
            raise ConfluaClientError(
                2,
                "confirmation_required",
                "重启共享 Codex daemon 可能中断运行中会话，请先向用户确认后再执行",
            )
        return self.request(
            "POST",
            "/api/preferences/codex-proxy/apply",
            body={"confirmed": True},
            timeout_profile=HttpTimeoutProfile.RUNTIME,
        )

    def channel_skills(
        self,
        force_reload: bool = False,
        runtime: AgentRuntime | None = None,
    ) -> ApiResult:
        """List available skills for the target channel and runtime."""
        params: dict[str, str | int | None] = {}
        if force_reload:
            params["force_reload"] = "true"
        if runtime is not None:
            params["runtime"] = runtime
        return self.request(
            "GET",
            f"{self._channel_path()}/skills",
            params=params or None,
            timeout_profile=HttpTimeoutProfile.RUNTIME,
        )

    def member_mcp(self, member_id: str) -> ApiResult:
        """List MCP servers exposed to the bound agent member."""
        return self.request(
            "GET", f"{self._member_path(member_id)}/mcp", timeout_profile=HttpTimeoutProfile.RUNTIME
        )

    def room_list(self) -> ApiResult:
        """List the available chatrooms."""
        return self.request("GET", "/api/room")

    def channel_list(
        self,
        room_id: str,
        status: ChannelListStatus = "active",
        keyword: str | None = None,
        limit: int | None = None,
        offset: int | None = None,
    ) -> ApiResult:
        """List channels in a room by status, optional name keyword, limit, and offset."""
        params: dict[str, str | int | None] = {}
        if status != "active":
            params["status"] = status
        if keyword is not None:
            params["keyword"] = keyword
        if limit is not None:
            params["limit"] = limit
        if offset is not None:
            params["offset"] = offset
        return self.request(
            "GET",
            f"{_room_path(room_id)}/channel",
            params=params or None,
        )

    def channel_get(self, channel_id: str) -> ApiResult:
        """Look up a channel without sending another create request."""
        return self.request("GET", f"/api/channel/{_segment(channel_id)}")

    def channel_create(
        self,
        room_id: str,
        name: str,
        use_worktree: bool = False,
        description: str = "",
        channel_id: str | None = None,
        worktree_name: str | None = None,
    ) -> ApiResult:
        """Create a channel, optionally with a sibling worktree from current HEAD.

        Automatically issues a channel ID when omitted; if the outcome is unknown, look up the
        returned error.channelId with channel_get instead of creating again. Worktree channels use
        a sibling directory (<parent>/<repo>-<slug>, branch conflua/<slug>) with optional English
        worktree_name: add members with member_add(kind="new") instead of existing sessions
        from another directory.
        """
        path = f"{_room_path(room_id)}/channel"
        resolved_id = channel_id
        if resolved_id is None:
            issued = self.request("POST", f"{path}/issue-id")
            resolved_id = (
                _string(issued.data.get("channelId")) if isinstance(issued.data, dict) else None
            )
            if resolved_id is None:
                raise ConfluaClientError(
                    4, "invalid_response", "Conflua 未返回频道编号", request_id=issued.request_id
                )
        body: dict[str, object] = {
            "name": name,
            "description": description,
            "useWorktree": use_worktree,
            "channelId": resolved_id,
        }
        if worktree_name is not None:
            body["worktreeName"] = worktree_name
        try:
            return self.request(
                "POST",
                path,
                body=body,
                timeout_profile=HttpTimeoutProfile.RUNTIME
                if use_worktree
                else HttpTimeoutProfile.FAST,
            )
        except ConfluaClientError as exc:
            exc.error["channelId"] = resolved_id
            raise

    def channel_archive(self, channel_id: str, close_session: bool = True) -> ApiResult:
        """Archive a non-default channel and close unreferenced sessions by default.

        Set close_session=false to preserve bound sessions.
        """
        return self.request(
            "POST",
            f"/api/channel/{_segment(channel_id)}/archive",
            body={"closeSession": False} if not close_session else None,
            timeout_profile=HttpTimeoutProfile.BATCH_RUNTIME
            if close_session
            else HttpTimeoutProfile.FAST,
        )

    def channel_unarchive(self, channel_id: str, name: str | None = None) -> ApiResult:
        """Restore an archived non-default channel to active status, optionally renaming it.

        Refuses to restore worktree channels whose working directory no longer exists.
        Does not automatically restart or resume previously bound agent sessions.
        """
        return self.request(
            "POST",
            f"/api/channel/{_segment(channel_id)}/unarchive",
            body={"name": name} if name is not None else None,
        )

    def channel_update(self, channel_id: str, name: str, description: str = "") -> ApiResult:
        """Update channel display metadata without changing its working directory."""
        return self.request(
            "PATCH",
            f"/api/channel/{_segment(channel_id)}",
            body={"name": name, "description": description},
        )

    def channel_delete(self, channel_id: str) -> ApiResult:
        """Delete a non-default channel and its active membership."""
        return self.request("DELETE", f"/api/channel/{_segment(channel_id)}")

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

    def room_delete(self, room_id: str, close_session: bool = True) -> ApiResult:
        """Soft-delete a chatroom and close sessions with no other active room binding by default.

        Set close_session=false to preserve bound sessions.
        On room_delete_partial, the room was deleted. Use sessionCloseFailures to recover
        each session separately, and check unknown outcomes with session_get.
        """
        return self.request(
            "DELETE",
            f"{_room_path(room_id)}",
            params={"close_session": "false"} if not close_session else None,
            timeout_profile=HttpTimeoutProfile.BATCH_RUNTIME
            if close_session
            else HttpTimeoutProfile.FAST,
        )

    def channel_clear(self) -> ApiResult:
        """Clear the selected channel's messages and unavailable members."""
        return self.request(
            "POST", f"{self._channel_path()}/clear", timeout_profile=HttpTimeoutProfile.RUNTIME
        )

    def channel_snapshot(
        self,
        member_id: str | None = None,
        before_seq: Annotated[int | None, Field(ge=1)] = None,
        limit: Annotated[int, Field(ge=1, le=200)] = 50,
        keyword: Annotated[str | None, Field(max_length=200)] = None,
    ) -> ApiResult:
        """Read the selected channel snapshot and messages; member_id matches sender or recipients.

        keyword is a literal content substring;
        before_seq is exclusive and limit is 1..200.
        """
        return self.request(
            "GET",
            f"{self._channel_path()}/snapshot",
            params={
                "member_id": member_id,
                "keyword": keyword,
                "before_seq": before_seq,
                "limit": limit,
            },
        )

    def channel_metadata(self) -> ApiResult:
        """Read channel resources, delivery counts and the event cursor."""
        return self.request("GET", f"{self._channel_path()}/metadata")

    def channel_activity(self) -> ApiResult:
        """Read lightweight activity, summary and event cursor for a channel."""
        return self.request("GET", f"{self._channel_path()}/activity")

    def channel_events(self, after_event_id: int = 0, limit: int = 200) -> ApiResult:
        """Read one bounded page of persisted channel events after the supplied cursor."""
        return self.request(
            "GET",
            f"{self._channel_path()}/event",
            params={"after_event_id": after_event_id, "limit": limit},
        )

    def member_list(self) -> ApiResult:
        """List members, including records marked deleted_at."""
        result = self.channel_metadata()
        return ApiResult(self._rows(result, "members"), result.request_id)

    def member_sessions(self, runtime: AgentRuntime = "codex") -> ApiResult:
        """Refresh session candidates for the channel's directory and their usability."""
        return self.request(
            "GET",
            f"{self._channel_path()}/session",
            params={"runtime": runtime} if runtime != "codex" else None,
            timeout_profile=HttpTimeoutProfile.RUNTIME,
        )

    def member_tree(self) -> ApiResult:
        """Read the channel groups and their member assignments."""
        return self.request("GET", f"{self._channel_path()}/member/tree")

    def member_group_create(self, name: str, parent_group_id: str | None = None) -> ApiResult:
        """Create a group; omit parent_group_id for a top-level group."""
        return self.request(
            "POST",
            f"{self._channel_path()}/member/group",
            body={"name": name, "parentGroupId": parent_group_id},
        )

    def member_group_update(
        self,
        group_id: str,
        name: str | None = None,
        parent_group_id: str | None = None,
        move_to_root: bool = False,
    ) -> ApiResult:
        """Rename or move a group. Set move_to_root to clear its parent."""
        return self.request(
            "PATCH",
            f"{self._channel_path()}/member/group/{_segment(group_id)}",
            body=_group_patch(name, "parentGroupId", parent_group_id, move_to_root),
        )

    def member_group_delete(
        self,
        group_id: str,
        *,
        confirm_contents: bool = True,
        close_session: bool = True,
    ) -> ApiResult:
        """Delete a group and its contents; set close_session=false to preserve bound sessions."""
        params: dict[str, str | int | None] = {}
        if confirm_contents:
            params["confirm_contents"] = "true"
        if not close_session:
            params["close_session"] = "false"
        return self.request(
            "DELETE",
            f"{self._channel_path()}/member/group/{_segment(group_id)}",
            params=params or None,
            timeout_profile=HttpTimeoutProfile.BATCH_RUNTIME
            if close_session
            else HttpTimeoutProfile.FAST,
        )

    def session_create(
        self,
        cwd: str,
        model: str,
        runtime: AgentRuntime = "codex",
        reasoning_effort: str | None = None,
    ) -> ApiResult:
        """Create a Codex or Antigravity session with model and optional reasoning effort."""
        body: dict[str, object] = {"cwd": cwd, "model": model}
        if runtime != "codex":
            body["runtime"] = runtime
        if reasoning_effort is not None:
            body["reasoningEffort"] = reasoning_effort
        try:
            return self.request(
                "POST", "/api/session", body=body, timeout_profile=HttpTimeoutProfile.RUNTIME
            )
        except ConfluaClientError as exc:
            if exc.error.get("outcome") == "unknown":
                exc.error.setdefault("recovery", "list_sessions")
            raise

    def session_get(self, session_id: str, runtime: AgentRuntime | None = None) -> ApiResult:
        """Query one session's status, runtime, model and reasoningEffort without modifying it."""
        return self.request(
            "GET",
            f"/api/session/{_segment(session_id)}",
            params={"runtime": runtime} if runtime is not None else None,
            timeout_profile=HttpTimeoutProfile.RUNTIME,
        )

    def session_models(
        self, runtime: AgentRuntime = "codex", *, include_all: bool = False
    ) -> ApiResult:
        """List allowed models and their reasoning efforts. Set include_all for the full list."""
        params: dict[str, str] = {}
        if runtime != "codex":
            params["runtime"] = runtime
        if include_all:
            params["all"] = "true"
        return self.request(
            "GET",
            "/api/session/models",
            params=params or None,
            timeout_profile=HttpTimeoutProfile.RUNTIME,
        )

    def session_rename(self, session_id: str, name: str) -> ApiResult:
        """Rename a session through its runtime and return the confirmed session snapshot."""
        return self.request(
            "PATCH",
            f"/api/session/{_segment(session_id)}",
            body={"name": name},
            timeout_profile=HttpTimeoutProfile.RUNTIME,
        )

    def session_close(self, session_id: str) -> ApiResult:
        """Close one unbound agent session (Codex or Antigravity). Do not retry unknown."""
        try:
            result = self.request(
                "POST",
                f"/api/session/{_segment(session_id)}/close",
                timeout_profile=HttpTimeoutProfile.RUNTIME,
            )
            if (
                not isinstance(result.data, dict)
                or result.data.get("sessionId") != session_id
                or result.data.get("status") != "closed"
            ):
                raise ConfluaClientError(
                    4,
                    "invalid_response",
                    "未收到有效的关闭回执；请先查询原会话",
                    request_id=result.request_id,
                    outcome="unknown",
                )
            return result
        except ConfluaClientError as exc:
            exc.error.setdefault("sessionId", session_id)
            if exc.error.get("outcome") == "unknown":
                exc.error.setdefault("recovery", "query_session")
            raise

    def session_bindings(self, session_id: str) -> ApiResult:
        """List all live member bindings across active channels."""
        return self.request("GET", f"/api/session/{_segment(session_id)}/bindings")

    def member_create(self, name: str, group_id: str | None = None) -> ApiResult:
        """Create an unbound agent member without creating or changing an agent session."""
        body: dict[str, object] = {"name": name}
        if group_id is not None:
            body["groupId"] = group_id
        return self.request("POST", f"{self._channel_path()}/member", body=body)

    def member_add(
        self,
        name: str,
        session: Annotated[ExistingMemberSession | NewMemberSession, Field(discriminator="kind")]
        | None = None,
        group_id: str | None = None,
    ) -> ApiResult:
        """Add an agent member (Codex/Antigravity/Grok/Claude) or an unbound member.

        Choose session={kind: new, model, runtime?, reasoningEffort?} or
        {kind: existing, id, runtime?}. runtime defaults to codex. New sessions start in
        the target channel workingPath; existing sessions must have cwd == target workingPath
        and do not accept model or reasoningEffort. Works cross-channel without joining first.
        """
        if session is None:
            return self.member_create(name, group_id=group_id)
        body: dict[str, object] = {
            "name": name,
            "session": session.model_dump(by_alias=True, exclude_none=True),
        }
        if group_id is not None:
            body["groupId"] = group_id
        return self.request(
            "POST",
            f"{self._channel_path()}/member/add",
            body=body,
            timeout_profile=HttpTimeoutProfile.RUNTIME,
        )

    def member_bind(
        self,
        member_id: str,
        session_id: str,
        runtime: AgentRuntime = "codex",
    ) -> ApiResult:
        """Bind an unbound member to an existing usable session."""
        body: dict[str, object] = {"sessionId": session_id}
        if runtime != "codex":
            body["runtime"] = runtime
        return self.request(
            "POST",
            f"{self._member_path(member_id)}/bind",
            body=body,
            timeout_profile=HttpTimeoutProfile.RUNTIME,
        )

    def member_unbind(self, member_id: str) -> ApiResult:
        """Remove a member's session binding without deleting the member or session."""
        return self.request("POST", f"{self._member_path(member_id)}/unbind")

    def member_update(
        self,
        member_id: str,
        name: str | None = None,
        group_id: str | None = None,
        clear_group: bool = False,
        session_name: str | None = None,
        target_channel_id: str | None = None,
    ) -> ApiResult:
        """Update a member's name or group, migrate it to another active same-directory channel,
        and optionally rename its bound Codex session.

        Member names cannot contain whitespace. clear_group removes the group. target_channel_id
        migrates the member to another active channel in the same room and working directory
        (clearing its group; cannot be combined with a non-empty group_id). Omit session_name to
        keep the current session name. Antigravity session names are read-only. On
        member_update_partial, member changes were saved. Check details.sessionRenameError to
        handle the session rename separately.
        """
        extra: dict[str, object] = {}
        if target_channel_id is not None:
            normalized_target = target_channel_id.strip()
            if not normalized_target:
                raise ConfluaClientError(2, "target_channel_invalid", "目标频道 ID 不能为空")
            if group_id is not None:
                raise ConfluaClientError(
                    2,
                    "member_migrate_group_forbidden",
                    "迁移成员时不能指定分组，迁移后将自动移出原分组",
                )
            extra["targetChannelId"] = normalized_target
        if session_name is not None:
            extra["sessionName"] = session_name
        body = _group_patch(
            name,
            "groupId",
            group_id,
            clear_group,
            extra=extra or None,
        )
        return self.request(
            "PATCH",
            self._member_path(member_id),
            body=body,
            timeout_profile=HttpTimeoutProfile.RUNTIME
            if session_name is not None
            else HttpTimeoutProfile.FAST,
        )

    def member_delete(self, member_id: str) -> ApiResult:
        """Remove a member from new routing without modifying its original agent session."""
        return self.request("DELETE", self._member_path(member_id))

    def member_remove(
        self,
        member_id: str,
        close_session: bool = True,
        expected_session_id: str | None = None,
    ) -> ApiResult:
        """Remove a member and close its bound session by default; false preserves the session.

        expected_session_id checks the binding without choosing a different close target.
        A partial error includes the removed member, metadata and sessionClose outcome;
        recover session closure separately instead of repeating member removal.
        """
        body: dict[str, object] = {"closeSession": close_session}
        if expected_session_id is not None:
            body["expectedSessionId"] = expected_session_id
        return self.request(
            "POST",
            f"{self._member_path(member_id)}/remove",
            body=body,
            timeout_profile=HttpTimeoutProfile.RUNTIME
            if close_session
            else HttpTimeoutProfile.FAST,
        )

    def member_interrupt(self, member_id: str) -> ApiResult:
        """Interrupt a running member turn; the server reports when it was not running."""
        return self.request(
            "POST",
            f"{self._member_path(member_id)}/interrupt",
            timeout_profile=HttpTimeoutProfile.RUNTIME,
        )

    def member_resume(self, member_id: str) -> ApiResult:
        """Resume a bound agent member's existing session without creating a new session."""
        return self.request(
            "POST",
            f"{self._member_path(member_id)}/resume",
            timeout_profile=HttpTimeoutProfile.RUNTIME,
        )

    def member_model(self, member_id: str) -> ApiResult:
        """Read the bound session's model catalog, current model and reasoning effort options."""
        return self.request(
            "GET",
            f"{self._member_path(member_id)}/model",
            timeout_profile=HttpTimeoutProfile.RUNTIME,
        )

    def member_model_update(
        self,
        member_id: str,
        session_id: str,
        model: str,
        reasoning_effort: str | None = None,
    ) -> ApiResult:
        """Set the model and optional reasoning effort for subsequent turns."""
        body: dict[str, object] = {"sessionId": session_id, "model": model}
        if reasoning_effort is not None:
            body["reasoningEffort"] = reasoning_effort
        return self.request(
            "PATCH",
            f"{self._member_path(member_id)}/model",
            body=body,
            timeout_profile=HttpTimeoutProfile.RUNTIME,
        )

    def member_catalog(self, member_id: str | None = None) -> ApiResult:
        """Read room/project context, and active member IDs."""
        return self.request("GET", f"{self._member_path(self._member_id(member_id))}/catalog")

    def member_context(
        self,
        member_id: str | None = None,
        message_id: str | None = None,
        keyword: str | None = None,
        before_seq: int | None = None,
        after_seq: int | None = None,
        limit: int = 50,
        *,
        message_seq: int | None = None,
    ) -> ApiResult:
        """Read sent and received messages, optionally filtering by keyword, message ID or seq.
        A message ID or seq excludes other filters. Choose one cursor direction; limit is 1..200.
        Records returned are persisted as provided, not read receipts.
        """
        values = {
            "messageId": message_id,
            "messageSeq": message_seq,
            "keyword": keyword,
            "beforeSeq": before_seq,
            "afterSeq": after_seq,
            "limit": limit,
        }
        return self.request(
            "POST",
            f"{self._member_path(self._member_id(member_id))}/context",
            body={key: value for key, value in values.items() if value is not None},
        )

    def list_tasks(
        self,
        *,
        status: TaskStatus | None = None,
        assignee_member_id: str | None = None,
        parent_task_id: str | None = None,
        include_closed: bool = True,
    ) -> ApiResult:
        """List channel tasks by seq, including closed tasks by default."""
        return self.request(
            "GET",
            f"{self._channel_path()}/task",
            params={
                "status": status,
                "assignee_member_id": assignee_member_id,
                "parent_task_id": parent_task_id,
                "include_closed": str(include_closed).lower(),
            },
        )

    def get_task_by_seq(self, seq: int) -> ApiResult:
        return self.request("GET", f"{self._channel_path()}/task/by-seq/{seq}")

    def get_task(self, task_id: str | None = None, *, task_seq: int | None = None) -> ApiResult:
        """Read one task using exactly one of task_id and channel-local task_seq."""
        if task_id is None and task_seq is not None:
            return self.get_task_by_seq(task_seq)
        return self.request("GET", self._task_path(task_id, task_seq))

    def _task_path(self, task_id: str | None, task_seq: int | None) -> str:
        if (task_id is None) == (task_seq is None):
            raise ConfluaClientError(
                2, "task_selector_invalid", "请提供 task_id 或 task_seq 中的一个"
            )
        if task_seq is not None:
            result = self.get_task_by_seq(task_seq)
            task_id = _string(result.data.get("id")) if isinstance(result.data, dict) else None
            if task_id is None:
                raise ConfluaClientError(
                    4, "invalid_response", "Conflua 未返回任务编号", request_id=result.request_id
                )
        assert task_id is not None
        return f"{self._channel_path()}/task/{_segment(task_id)}"

    def create_task(
        self,
        title: str,
        *,
        description: str | None = None,
        status: TaskStatus | None = None,
        parent_task_id: str | None = None,
        depends_on_task_ids: list[str] | None = None,
        assignee_member_id: str | None = None,
        note: str | None = None,
        source_message_seq: int | None = None,
    ) -> ApiResult:
        """Create a channel task with optional parent, ordered prerequisites and assignee."""
        fields = {
            "title": title,
            "description": description,
            "status": status,
            "parentTaskId": parent_task_id,
            "dependsOnTaskIds": depends_on_task_ids,
            "assigneeMemberId": assignee_member_id,
            "note": note,
            "sourceMessageSeq": source_message_seq,
        }
        return self.request(
            "POST",
            f"{self._channel_path()}/task",
            body={key: value for key, value in fields.items() if value is not None},
        )

    def update_task(
        self,
        task_id: str | None = None,
        *,
        task_seq: int | None = None,
        title: str | None = None,
        description: str | None = None,
        status: TaskStatus | None = None,
        parent_task_id: str | None = None,
        depends_on_task_ids: list[str] | None = None,
        assignee_member_id: str | None = None,
        note: str | None = None,
        source_message_seq: int | None = None,
        clear_parent: bool = False,
        clear_assignee: bool = False,
        clear_description: bool = False,
        clear_note: bool = False,
        clear_source_message_seq: bool = False,
    ) -> ApiResult:
        """Patch a task by ID or seq. Use clear_* to unset fields and [] to clear dependencies."""
        fields = {
            "title": title,
            "description": description,
            "status": status,
            "parentTaskId": parent_task_id,
            "dependsOnTaskIds": depends_on_task_ids,
            "assigneeMemberId": assignee_member_id,
            "note": note,
            "sourceMessageSeq": source_message_seq,
        }
        body: dict[str, object] = {key: value for key, value in fields.items() if value is not None}
        for key, clear in (
            ("parentTaskId", clear_parent),
            ("assigneeMemberId", clear_assignee),
            ("description", clear_description),
            ("note", clear_note),
            ("sourceMessageSeq", clear_source_message_seq),
        ):
            if clear:
                if key in body:
                    raise ConfluaClientError(
                        2, "conflicting_task_options", f"不能同时设置和清空 {key}"
                    )
                body[key] = None
        if not body:
            raise ConfluaClientError(2, "update_fields_required", "请指定要更新的任务字段")
        return self.request("PATCH", self._task_path(task_id, task_seq), body=body)

    def delete_task(self, task_id: str | None = None, *, task_seq: int | None = None) -> ApiResult:
        """Delete one task by ID or seq. Its children move to the surviving parent."""
        return self.request("DELETE", self._task_path(task_id, task_seq))

    def clear_tasks(self, statuses: list[TaskStatus] | None = None) -> ApiResult:
        body = {} if statuses is None else {"statuses": statuses}
        return self.request("POST", f"{self._channel_path()}/task/clear", body=body)

    def message_list(
        self,
        member_id: str | None = None,
        before_seq: Annotated[int | None, Field(ge=1)] = None,
        limit: Annotated[int, Field(ge=1, le=200)] = 50,
        keyword: Annotated[str | None, Field(max_length=200)] = None,
    ) -> ApiResult:
        """Read messages; member_id matches sender or actual recipients.

        keyword is a literal content substring;
        before_seq is exclusive and limit is 1..200.
        """
        return self.request(
            "GET",
            f"{self._channel_path()}/message",
            params={
                "member_id": member_id,
                "keyword": keyword,
                "before_seq": before_seq,
                "limit": limit,
            },
        )

    def queue_list(
        self,
        member_id: str | None = None,
        before_seq: Annotated[int | None, Field(ge=1)] = None,
        limit: Annotated[int, Field(ge=1, le=200)] = 50,
    ) -> ApiResult:
        """Read current active queue messages, newest first, paging toward older seq values.

        A message is active when it has an undeleted pending, submitting or queued delivery.
        member_id matches sender or saved recipient.
        """
        return self.request(
            "GET",
            f"{self._channel_path()}/queue",
            params={
                "member_id": member_id,
                "before_seq": before_seq,
                "limit": limit,
            },
        )

    def queue_clear(
        self,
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
            f"{self._channel_path()}/queue",
            params={
                "member_id": member_id,
                "clear_codex": "true" if clear_codex else None,
            },
            timeout_profile=HttpTimeoutProfile.RUNTIME if clear_codex else HttpTimeoutProfile.FAST,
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

    def queue_delete(
        self,
        message_id: str | None = None,
        *,
        message_seq: int | None = None,
    ) -> ApiResult:
        """Remove unfinished deliveries for one message while preserving its history."""
        target_id = self._message_id(message_id, message_seq)
        return self.request("DELETE", f"{self._channel_path()}/queue/{_segment(target_id)}")

    def message_updates(
        self,
        message_ids: list[str],
        retained_ids: list[str] | None = None,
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
            f"{self._channel_path()}/message/updates",
            body={
                "messageIds": message_ids,
                "retainedIds": retained_ids or [],
                "memberId": member_id,
                "keyword": keyword,
            },
        )

    def message_get(
        self,
        message_id: str | None = None,
        *,
        message_seq: int | None = None,
    ) -> ApiResult:
        """Read one saved message and its persisted per-member delivery history."""
        if (message_id is None) == (message_seq is None):
            raise ConfluaClientError(
                2, "message_selector_invalid", "请提供 message_id 或 message_seq 中的一个"
            )
        if message_seq is not None:
            return self.request("GET", f"{self._channel_path()}/message/by-seq/{message_seq}")
        assert message_id is not None
        return self.request("GET", f"{self._channel_path()}/message/{_segment(message_id)}")

    def message_publish(
        self,
        publication_id: str,
        content: str,
        mentioned_member_ids: list[str] | None = None,
        reply_to_message_id: str | None = None,
        as_member: str | None = None,
        *,
        mentioned_group_ids: list[str] | None = None,
        reply_to_message_seq: int | None = None,
        capabilities: list[CapabilityReference] | None = None,
    ) -> ApiResult:
        """Publish to explicit members or groups, including each group's descendants.
        as_member selects an active member publisher (excluded from recipients); otherwise
        publish as the room user. Optional capabilities attach skill or MCP server references.
        Retain publication_id for lookup if the outcome is unknown.
        References do not inherit targets. A saved message does not confirm queue reception.
        """
        if not mentioned_member_ids and not mentioned_group_ids:
            raise ConfluaClientError(
                2,
                "message_targets_required",
                "消息至少需要直接提及一个成员或分组",
            )
        if reply_to_message_id is not None and reply_to_message_seq is not None:
            raise ConfluaClientError(
                2,
                "message_reply_selector_invalid",
                "reply_to_message_id 与 reply_to_message_seq 不能同时指定",
            )
        try:
            publisher = self._member_id(as_member) if self.session_id else as_member
        except ConfluaClientError as exc:
            if exc.error.get("code") == "conflua_exited":
                raise ConfluaClientError(
                    exc.exit_code,
                    "conflua_exited",
                    _DESKTOP_EXITED_PUBLISH_MESSAGE,
                    request_id=exc.request_id,
                    outcome="rejected",
                ) from exc
            raise
        path = self._member_path(publisher) if publisher is not None else self._channel_path()
        body: dict[str, object] = {
            "publicationId": publication_id,
            "content": content,
            "mentionedMemberIds": mentioned_member_ids or [],
            "replyToMessageId": reply_to_message_id,
        }
        if reply_to_message_seq is not None:
            body.pop("replyToMessageId")
            body["replyToMessageSeq"] = reply_to_message_seq
        if mentioned_group_ids:
            body["mentionedGroupIds"] = mentioned_group_ids
        if capabilities:
            body["capabilities"] = [
                capability.model_dump(by_alias=True, exclude_none=True)
                for capability in capabilities
            ]
        return self.request("POST", f"{path}/message", body=body)

    def message_publication_get(
        self, publication_id: str, as_member: str | None = None
    ) -> ApiResult:
        """Find the original saved publication without sending again; use the same as_member."""
        publisher = self._member_id(as_member) if self.session_id else as_member
        path = self._member_path(publisher) if publisher is not None else self._channel_path()
        return self.request("GET", f"{path}/publication/{_segment(publication_id)}")

    def delivery_list(
        self,
        message_id: str | None = None,
        status: str | None = None,
        member_id: str | None = None,
        *,
        message_seq: int | None = None,
    ) -> ApiResult:
        """Read persisted delivery history, optionally filtering status and recipient.

        Original status and deleted_at are preserved; use queue_list for the active queue.
        """
        result = self.message_get(message_id, message_seq=message_seq)
        resolved_id = (
            result.data.get("id")
            if isinstance(result.data, dict) and isinstance(result.data.get("id"), str)
            else message_id
        )
        deliveries = [
            row
            for row in self._rows(result, "deliveries")
            if (status is None or row.get("status") == status)
            and (member_id is None or row.get("targetMemberId") == member_id)
        ]
        return ApiResult({"messageId": resolved_id, "deliveries": deliveries}, result.request_id)

    def delivery_get(
        self,
        message_id: str | None = None,
        delivery_id: str | None = None,
        *,
        message_seq: int | None = None,
    ) -> ApiResult:
        """Read one delivery's persisted queue/reception evidence."""
        if not delivery_id:
            raise ConfluaClientError(2, "delivery_required", "请提供投递 ID")
        result = self.message_get(message_id, message_seq=message_seq)
        for delivery in self._rows(result, "deliveries"):
            if delivery.get("id") == delivery_id:
                return ApiResult(delivery, result.request_id)
        raise ConfluaClientError(
            3, "delivery_not_found", "消息中不存在该投递记录", request_id=result.request_id
        )

    def image_upload(self, file_path: str) -> ApiResult:
        """Upload one local image and return its service URL and Markdown snippet."""
        path = Path(file_path)
        try:
            content = path.read_bytes()
        except OSError as exc:
            raise ConfluaClientError(2, "image_file_unreadable", "无法读取图片文件") from exc
        return self.request_multipart(
            "POST",
            f"{self._channel_path()}/image",
            field_name="file",
            filename=path.name,
            content=content,
            timeout_profile=HttpTimeoutProfile.RUNTIME,
        )

    def image_read(self, image_id: str) -> ApiResult:
        """Return the binary image endpoint; callers fetch it with the returned URL."""
        path = f"{self._channel_path()}/image/{_segment(image_id)}"
        return ApiResult({"imageId": image_id, "url": f"{self.base_url}{path}"}, None)

    def _channel_path(self) -> str:
        if not self.channel_id:
            raise ConfluaClientError(2, "channel_required", "请显式指定频道 ID")
        return f"/api/channel/{_segment(self.channel_id)}"

    def _member_path(self, member_id: str) -> str:
        return f"{self._channel_path()}/member/{_segment(member_id)}"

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


def _group_patch(
    name: str | None,
    field: str,
    group_id: str | None,
    clear: bool,
    *,
    extra: dict[str, object] | None = None,
) -> dict[str, object]:
    if group_id is not None and clear:
        raise ConfluaClientError(2, "conflicting_group_options", "不能同时选择分组和清空分组")
    body = dict(extra or {})
    if name is not None:
        body["name"] = name
    if group_id is not None or clear:
        body[field] = group_id
    if not body:
        raise ConfluaClientError(2, "update_fields_required", "请指定要更新的字段")
    return body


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
