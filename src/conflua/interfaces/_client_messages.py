from __future__ import annotations

from collections.abc import Callable, Mapping
from pathlib import Path
from typing import TYPE_CHECKING, Annotated, Any

from pydantic import Field

from conflua.domain.rooms.models import CapabilityReference, TaskStatus
from conflua.interfaces._client_rooms import _segment, _string
from conflua.interfaces.dto import ApiResult
from conflua.interfaces.errors import ConfluaClientError
from conflua.interfaces.timeouts import HttpTimeoutProfile

_DESKTOP_EXITED_PUBLISH_MESSAGE = "Conflua 已退出。请等应用重新打开后再发布，无需排查或反复重试。"


def _require_entity_selector(
    entity_id: str | None,
    entity_seq: int | None,
    *,
    error_code: str,
    error_message: str,
) -> None:
    if (entity_id is None) == (entity_seq is None):
        raise ConfluaClientError(2, error_code, error_message)


def _task_fields_body(
    *,
    title: str | None = None,
    description: str | None = None,
    status: TaskStatus | None = None,
    parent_task_id: str | None = None,
    depends_on_task_ids: list[str] | None = None,
    assignee_member_id: str | None = None,
    note: str | None = None,
    source_message_seq: int | None = None,
) -> dict[str, object]:
    fields: dict[str, object] = {
        "title": title,
        "description": description,
        "status": status,
        "parentTaskId": parent_task_id,
        "dependsOnTaskIds": depends_on_task_ids,
        "assigneeMemberId": assignee_member_id,
        "note": note,
        "sourceMessageSeq": source_message_seq,
    }
    return {key: value for key, value in fields.items() if value is not None}


class _MessagesTasksMixin:
    if TYPE_CHECKING:
        base_url: str
        session_id: str | None

        def request(
            self,
            method: str,
            path: str,
            *,
            params: Mapping[str, str | int | None] | None = None,
            body: Mapping[str, object] | None = None,
            timeout_profile: HttpTimeoutProfile = HttpTimeoutProfile.FAST,
            timeout: float | None = None,
        ) -> ApiResult: ...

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
        ) -> ApiResult: ...

        def _channel_path(self) -> str: ...
        def _member_path(self, member_id: str) -> str: ...
        def _member_id(self, member_id: str | None = None) -> str: ...

        @staticmethod
        def _rows(result: ApiResult, field: str) -> list[dict[str, Any]]: ...

    def _resolve_entity_id_by_seq(
        self,
        entity_id: str | None,
        entity_seq: int | None,
        *,
        fetch_by_seq: Callable[[int], ApiResult],
        selector_error_code: str,
        selector_error_message: str,
        missing_id_message: str,
    ) -> str:
        _require_entity_selector(
            entity_id,
            entity_seq,
            error_code=selector_error_code,
            error_message=selector_error_message,
        )
        if entity_id is not None:
            return entity_id
        assert entity_seq is not None
        result = fetch_by_seq(entity_seq)
        resolved = _string(result.data.get("id")) if isinstance(result.data, dict) else None
        if resolved is None:
            raise ConfluaClientError(
                4, "invalid_response", missing_id_message, request_id=result.request_id
            )
        return resolved

    def _message_id(self, message_id: str | None, message_seq: int | None) -> str:
        return self._resolve_entity_id_by_seq(
            message_id,
            message_seq,
            fetch_by_seq=lambda seq: self.request(
                "GET", f"{self._channel_path()}/message/by-seq/{seq}"
            ),
            selector_error_code="message_selector_invalid",
            selector_error_message="请提供 message_id 或 message_seq 中的一个",
            missing_id_message="Conflua 未返回消息编号",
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
        resolved = self._resolve_entity_id_by_seq(
            task_id,
            task_seq,
            fetch_by_seq=self.get_task_by_seq,
            selector_error_code="task_selector_invalid",
            selector_error_message="请提供 task_id 或 task_seq 中的一个",
            missing_id_message="Conflua 未返回任务编号",
        )
        return f"{self._channel_path()}/task/{_segment(resolved)}"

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
        return self.request(
            "POST",
            f"{self._channel_path()}/task",
            body=_task_fields_body(
                title=title,
                description=description,
                status=status,
                parent_task_id=parent_task_id,
                depends_on_task_ids=depends_on_task_ids,
                assignee_member_id=assignee_member_id,
                note=note,
                source_message_seq=source_message_seq,
            ),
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
        body = _task_fields_body(
            title=title,
            description=description,
            status=status,
            parent_task_id=parent_task_id,
            depends_on_task_ids=depends_on_task_ids,
            assignee_member_id=assignee_member_id,
            note=note,
            source_message_seq=source_message_seq,
        )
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
        _require_entity_selector(
            message_id,
            message_seq,
            error_code="message_selector_invalid",
            error_message="请提供 message_id 或 message_seq 中的一个",
        )
        if message_seq is not None:
            return self.request("GET", f"{self._channel_path()}/message/by-seq/{message_seq}")
        assert message_id is not None
        return self.request("GET", f"{self._channel_path()}/message/{_segment(message_id)}")

    def message_delete(
        self,
        message_id: str | None = None,
        *,
        message_seq: int | None = None,
    ) -> ApiResult:
        """Delete one message and its unfinished Conflua deliveries without recalling sessions."""
        target_id = self._message_id(message_id, message_seq)
        return self.request("DELETE", f"{self._channel_path()}/message/{_segment(target_id)}")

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
