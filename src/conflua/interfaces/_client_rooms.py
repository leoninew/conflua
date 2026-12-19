from __future__ import annotations

from collections.abc import Mapping
from typing import TYPE_CHECKING, Annotated
from urllib.parse import quote, urlencode

from pydantic import Field

from conflua.application.dto.preferences import (
    AntigravityPermission,
    ClaudePermission,
    CodexPermission,
    GrokPermission,
    LanguagePreference,
    ThemePreference,
)
from conflua.domain.rooms.models import AgentRuntime, ChannelListStatus
from conflua.interfaces.dto import ApiResult
from conflua.interfaces.errors import ConfluaClientError
from conflua.interfaces.timeouts import HttpTimeoutProfile


def _segment(value: str) -> str:
    return quote(value, safe="")


def _room_path(room_id: str) -> str:
    return f"/api/room/{_segment(room_id)}"


def _string(value: object) -> str | None:
    return value if isinstance(value, str) and value.strip() else None


def _agent_preferences_patch(
    *,
    path: str | None,
    permission: str | None,
    models: list[str] | None,
    https_proxy: str | None,
) -> dict[str, object]:
    return {
        key: value
        for key, value in (
            ("path", path),
            ("permission", permission),
            ("models", models),
            ("HTTPS_PROXY", https_proxy),
        )
        if value is not None
    }


class _RoomsChannelsPreferencesMixin:
    if TYPE_CHECKING:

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
        agent_patches = {
            "codex": _agent_preferences_patch(
                path=codex_path,
                permission=codex_permission,
                models=codex_models,
                https_proxy=codex_https_proxy,
            ),
            "antigravity": _agent_preferences_patch(
                path=antigravity_path,
                permission=antigravity_permission,
                models=antigravity_models,
                https_proxy=antigravity_https_proxy,
            ),
            "grok": _agent_preferences_patch(
                path=grok_path,
                permission=grok_permission,
                models=grok_models,
                https_proxy=grok_https_proxy,
            ),
            "claude": _agent_preferences_patch(
                path=claude_path,
                permission=claude_permission,
                models=claude_models,
                https_proxy=claude_https_proxy,
            ),
        }
        agents = {name: patch for name, patch in agent_patches.items() if patch}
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
        runtimes: list[AgentRuntime] | None = None,
    ) -> ApiResult:
        """List available skills for the target channel and runtime(s)."""
        selected: list[AgentRuntime] = []
        if runtimes is not None:
            for item in runtimes:
                if item not in selected:
                    selected.append(item)
        if runtime is not None and runtime not in selected:
            selected.append(runtime)
        path = f"{self._channel_path()}/skills"
        if len(selected) <= 1:
            params: dict[str, str | int | None] = {}
            if force_reload:
                params["force_reload"] = "true"
            if selected:
                params["runtime"] = selected[0]
            return self.request(
                "GET",
                path,
                params=params or None,
                timeout_profile=HttpTimeoutProfile.RUNTIME,
            )
        query_items: list[tuple[str, str]] = []
        if force_reload:
            query_items.append(("force_reload", "true"))
        for item in selected:
            query_items.append(("runtime", item))
        return self.request(
            "GET",
            f"{path}?{urlencode(query_items)}",
            timeout_profile=HttpTimeoutProfile.RUNTIME,
        )

    def room_list(self) -> ApiResult:
        """List the available chatrooms."""
        return self.request("GET", "/api/room")

    def room_worktree_context(self, room_id: str) -> ApiResult:
        """Inspect Git repository status, current branch, and candidate base branches for a room."""
        return self.request(
            "GET",
            f"{_room_path(room_id)}/worktree-context",
            timeout_profile=HttpTimeoutProfile.RUNTIME,
        )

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

    def channel_worktree_removal_preview(self, channel_id: str) -> ApiResult:
        """Inspect worktree directory state, checked-out branch, and merge state before delete."""
        return self.request(
            "GET",
            f"/api/channel/{_segment(channel_id)}/worktree-removal-preview",
            timeout_profile=HttpTimeoutProfile.RUNTIME,
        )

    def channel_create(
        self,
        room_id: str,
        name: str,
        use_worktree: bool = False,
        description: str = "",
        channel_id: str | None = None,
        worktree_name: str | None = None,
        base_branch: str | None = None,
    ) -> ApiResult:
        """Create a channel, optionally with a sibling worktree from a base branch or HEAD.

        Automatically issues a channel ID when omitted; if the outcome is unknown, look up the
        returned error.channelId with channel_get instead of creating again. Worktree channels use
        a sibling directory (<parent>/<repo>-<slug>, branch conflua/<slug>) with optional English
        worktree_name and optional base_branch (defaults to the room repo's current HEAD; missing
        refs fail with worktree_base_branch_not_found instead of falling back): add members with
        member_add(kind="new") instead of existing sessions from another directory.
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
        if base_branch is not None:
            body["baseBranch"] = base_branch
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

    def channel_delete(
        self,
        channel_id: str,
        close_session: bool = True,
        remove_worktree: bool = False,
        delete_branch: bool = False,
        force_delete_branch: bool = False,
    ) -> ApiResult:
        """Delete a non-default channel and close unreferenced sessions by default.

        Set close_session=false to preserve bound sessions. For worktree channels, pass
        remove_worktree=true to remove a clean linked worktree directory (dirty worktrees are
        rejected), delete_branch=true to delete a merged/unchanged branch, and
        force_delete_branch=true only with explicit confirmation for unmerged branches.
        On channel_delete_partial, the channel was deleted. Do not delete again: inspect
        sessionCloseFailures (check unknown outcomes with session_get) and worktreeCleanupFailure
        (stage, code, path, branch) to recover manually.
        """
        params: dict[str, str] = {}
        if not close_session:
            params["close_session"] = "false"
        if remove_worktree:
            params["remove_worktree"] = "true"
        if delete_branch:
            params["delete_branch"] = "true"
        if force_delete_branch:
            params["force_delete_branch"] = "true"
        return self.request(
            "DELETE",
            f"/api/channel/{_segment(channel_id)}",
            params=params or None,
            timeout_profile=HttpTimeoutProfile.BATCH_RUNTIME
            if (close_session or remove_worktree)
            else HttpTimeoutProfile.FAST,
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
