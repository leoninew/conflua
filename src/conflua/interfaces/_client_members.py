from __future__ import annotations

from collections.abc import Mapping
from typing import TYPE_CHECKING, Annotated, Any

from pydantic import Field

from conflua.application.dto.members import ExistingMemberSession, NewMemberSession
from conflua.domain.rooms.models import AgentRuntime
from conflua.interfaces._client_rooms import _segment
from conflua.interfaces.dto import ApiResult
from conflua.interfaces.errors import ConfluaClientError
from conflua.interfaces.timeouts import HttpTimeoutProfile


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


class _MembersSessionsMixin:
    if TYPE_CHECKING:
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

        def _channel_path(self) -> str: ...
        def _member_path(self, member_id: str) -> str: ...
        def channel_metadata(self) -> ApiResult: ...

        @staticmethod
        def _rows(result: ApiResult, field: str) -> list[dict[str, Any]]: ...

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

    def member_mcp(self, member_id: str) -> ApiResult:
        """List MCP servers exposed to the bound agent member."""
        return self.request(
            "GET", f"{self._member_path(member_id)}/mcp", timeout_profile=HttpTimeoutProfile.RUNTIME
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
                or result.data.get("status") not in {"closed", "not_found"}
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

    def member_close_session(self, member_id: str) -> ApiResult:
        """Close an idle bound member's running session while keeping the member and binding."""
        return self.request(
            "POST",
            f"{self._member_path(member_id)}/close-session",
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
