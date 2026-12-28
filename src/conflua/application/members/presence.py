from __future__ import annotations

import logging
import threading
from collections.abc import Callable, Mapping, Sequence
from datetime import UTC, datetime, timedelta
from typing import TYPE_CHECKING

from conflua.application.dto.members import SessionInfo
from conflua.application.errors.members import SessionNotFoundError, SessionUnavailableError
from conflua.application.persistence import (
    Repositories,
    lock_active_session_channels,
    lock_room_session_channels,
    record_session_change,
)
from conflua.application.transactions import RepositoryScope
from conflua.domain.rooms.members import (
    OBSERVATION_CHECKPOINT,
    active_session_bindings,
    observation_cutoff,
)
from conflua.domain.rooms.models import AGENT_RUNTIMES, AgentRuntime
from conflua.domain.rooms.rules import same_session_id

if TYPE_CHECKING:
    from conflua.application.members.sessions import SessionDriver

CODEX_SESSION_MISSING_ACTIVITY = (
    "Codex 会话已不存在（未产生对话的会话不会持久化，重启后会自动清除且无法恢复），请解绑或添加会话"
)

_KNOWN_RUNTIMES: frozenset[AgentRuntime] = frozenset(AGENT_RUNTIMES)
_UNVERIFIED_SESSION_ACTIVITIES: Mapping[AgentRuntime, str] = {
    "codex": "未能核验原会话的当前接入状态；请使用共享 daemon 打开后刷新",
    "antigravity": "未能核验托管会话的当前状态；请检查 Antigravity CLI 配置后刷新",
    "grok": "未能核验托管会话的当前状态；请检查 Grok Build CLI 配置后刷新",
    "claude": "未能核验托管会话的当前状态；请检查 Claude Code CLI 配置后刷新",
}
_RUNTIME_ACTIVITY_TEMPLATES: Mapping[AgentRuntime, Mapping[str, str]] = {
    "codex": {
        "idle": "共享 Codex 会话空闲",
        "active": "共享 Codex 会话忙碌，消息可排队",
        "offline": "共享 Codex 会话离线",
    },
    "antigravity": {
        "idle": "Antigravity 会话空闲",
        "active": "Antigravity 会话忙碌，消息可直接投递",
        "offline": "Antigravity 会话离线，当前未建立托管连接；可恢复会话或发送消息自动接管",
    },
    "grok": {
        "idle": "Grok Build 会话空闲",
        "active": "Grok Build 会话忙碌，消息将在当前轮次结束后投递",
        "offline": "Grok Build 会话离线；可恢复会话或发送消息建立托管连接",
    },
    "claude": {
        "idle": "Claude Code 会话空闲",
        "active": "Claude Code 会话忙碌，消息将在当前轮次结束后投递",
        "offline": "Claude Code 会话离线；可恢复会话或发送消息建立托管连接",
    },
}


def active_bindings(repos: Repositories) -> list[tuple[str, str, str, str, str]]:
    active_rooms = {room.id for room in repos.rooms.rooms()}
    active_channels = repos.channels.active_channel_ids(list(active_rooms))
    return [
        row
        for row in repos.members.all_active_bindings()
        if row[0] in active_rooms and (row[0], row[1]) in active_channels
    ]


def save_observation_and_emit(
    repos: Repositories,
    *,
    room_id: str,
    channel_id: str,
    member_id: str,
    session_id: str,
    presence: str,
    activity: str,
    observed_at: datetime,
    session_name: str | None,
    session_model: str | None,
    refresh_cutoff: datetime,
    activity_source: str,
) -> None:
    member_changed, session_changed = repos.members.save_observation(
        room_id,
        channel_id,
        member_id,
        session_id,
        presence,
        activity,
        observed_at,
        session_name,
        session_model=session_model,
        refresh_cutoff=refresh_cutoff,
        activity_source=activity_source,
    )
    if member_changed:
        repos.events.append(room_id, channel_id, "member", member_id)
    if session_changed:
        record_session_change(repos, room_id, session_id)


def session_activity(info: SessionInfo) -> str:
    if info.unavailable_reason:
        return info.unavailable_reason
    runtime_key: AgentRuntime = info.runtime if info.runtime in _KNOWN_RUNTIMES else "codex"
    return _RUNTIME_ACTIVITY_TEMPLATES[runtime_key][info.status]


def offline_session_activity(runtime: str | None) -> tuple[AgentRuntime, str]:
    runtime_key: AgentRuntime = runtime if runtime in _KNOWN_RUNTIMES else "codex"
    return runtime_key, _RUNTIME_ACTIVITY_TEMPLATES[runtime_key]["offline"]


class MemberPresenceService:
    """Tracks and persists member session presence observations and refresh scans."""

    def __init__(
        self,
        scope: RepositoryScope[Repositories],
        driver: SessionDriver,
        *,
        channel_id: str | None = None,
        observation_checkpoint: timedelta = OBSERVATION_CHECKPOINT,
    ) -> None:
        self.scope = scope
        self.driver = driver
        self.channel_id = channel_id
        self._observation_checkpoint = observation_checkpoint
        self._presence_lock = threading.Lock()
        self.unavailable_presence_sessions: set[str] = set()

    @staticmethod
    def activity(info: SessionInfo) -> str:
        return session_activity(info)

    def record_observations(
        self,
        room_id: str,
        sessions: list[SessionInfo],
        observed_at: datetime,
        *,
        channel_id: str | None = None,
        runtime: AgentRuntime | None = None,
        missing_sessions: frozenset[str] = frozenset(),
        inspected_ids: frozenset[str] | None = None,
    ) -> None:
        """Refresh session metadata without changing member names or bindings."""
        by_id = {info.id: info for info in sessions}
        cutoff = observation_cutoff(observed_at, checkpoint=self._observation_checkpoint)
        target_channel_id = self.channel_id if channel_id is None else channel_id
        with self.scope.write() as repos:
            room = repos.rooms.room(room_id)
            resolved_channel_id = (
                target_channel_id
                if target_channel_id is not None
                else repos.channels.default_channel_id(room_id)
            )
            pre_members = repos.members.list_members(room.id, resolved_channel_id)
            pre_session_map = active_session_bindings(pre_members)
            candidate_session_ids = [
                sid
                for sid in pre_session_map.values()
                if inspected_ids is None or sid in inspected_ids
            ]
            lock_room_session_channels(
                repos,
                room.id,
                candidate_session_ids,
                include_channel_ids=(resolved_channel_id,),
            )
            channel = repos.channels.channel(
                room.id, resolved_channel_id, workspace_path=room.workspace_path
            )
            if channel.status != "active":
                return
            members = repos.members.list_members(room.id, channel.id)
            active_session_map = active_session_bindings(members)
            stored_runtimes = (
                repos.members.session_runtimes(list(active_session_map.values()))
                if active_session_map
                else {}
            )
            for member_id, session_id in active_session_map.items():
                if inspected_ids is not None and session_id not in inspected_ids:
                    continue
                info = by_id.get(session_id)
                session_runtime = stored_runtimes.get(session_id)
                if runtime is not None and info is None and session_runtime != runtime:
                    continue
                presence = info.presence if info is not None else "unknown"
                if info is not None:
                    activity = self.activity(info)
                    activity_source: str = info.runtime
                else:
                    effective_runtime = session_runtime or runtime
                    if session_id in missing_sessions and (effective_runtime or "codex") == "codex":
                        activity = CODEX_SESSION_MISSING_ACTIVITY
                    elif effective_runtime in _KNOWN_RUNTIMES:
                        activity = _UNVERIFIED_SESSION_ACTIVITIES[effective_runtime]
                    else:
                        activity = _UNVERIFIED_SESSION_ACTIVITIES["codex"]
                    activity_source = effective_runtime or "unknown"
                save_observation_and_emit(
                    repos,
                    room_id=room.id,
                    channel_id=channel.id,
                    member_id=member_id,
                    session_id=session_id,
                    presence=presence,
                    activity=activity,
                    observed_at=observed_at,
                    session_name=info.name if info is not None else None,
                    session_model=info.model if info is not None else None,
                    refresh_cutoff=cutoff,
                    activity_source=activity_source,
                )

    def _record_presence_result(
        self,
        session_id: str,
        outcome: SessionInfo | Exception,
        logger: logging.Logger,
    ) -> SessionInfo | None:
        if isinstance(outcome, SessionInfo) and outcome.id != session_id:
            outcome = SessionUnavailableError(
                "运行时返回的会话身份不匹配", code="session_identity_mismatch"
            )
        if isinstance(outcome, Exception):
            should_log = False
            with self._presence_lock:
                if session_id not in self.unavailable_presence_sessions:
                    self.unavailable_presence_sessions.add(session_id)
                    should_log = True
            if should_log:
                logger.warning(
                    "Member presence unavailable session=%s reason=%s",
                    session_id,
                    outcome,
                )
            return None
        with self._presence_lock:
            self.unavailable_presence_sessions.discard(session_id)
        return outcome

    def _inspect_presence(
        self, session_id: str, logger: logging.Logger
    ) -> tuple[SessionInfo | None, bool]:
        try:
            outcome: SessionInfo | Exception = self.driver.inspect(session_id)
        except Exception as exc:
            outcome = exc
        info = self._record_presence_result(session_id, outcome, logger)
        return info, isinstance(outcome, SessionNotFoundError)

    def _inspect_sessions_presence(
        self,
        session_ids: Sequence[str],
        cancelled: Callable[[], bool],
        *,
        include_offline: bool,
    ) -> dict[str, SessionInfo | Exception]:
        try:
            outcomes = self.driver.inspect_sessions(
                session_ids, cancelled=cancelled, include_offline=include_offline
            )
        except Exception as exc:
            return dict.fromkeys(session_ids, exc)
        if include_offline:
            for session_id in session_ids:
                if session_id not in outcomes:
                    outcomes[session_id] = SessionUnavailableError(
                        "运行时未返回会话状态", code="session_metadata_unavailable"
                    )
        return outcomes

    def refresh_session_presence(self, session_id: str, logger: logging.Logger) -> None:
        observed_at = datetime.now(UTC)
        info, is_missing = self._inspect_presence(session_id, logger)
        if info is None and not is_missing:
            return
        cutoff = observation_cutoff(observed_at, checkpoint=self._observation_checkpoint)
        with self.scope.write() as repos:
            session_runtime = repos.members.session_runtime(session_id) if info is None else None
            if info is not None:
                presence = info.presence
                activity = self.activity(info)
                session_name: str | None = info.name
                session_model = info.model
                activity_source: str = info.runtime
            else:
                if (session_runtime or "codex") != "codex":
                    return
                presence = "unknown"
                activity = CODEX_SESSION_MISSING_ACTIVITY
                session_name = None
                session_model = None
                activity_source = "codex"
            lock_active_session_channels(repos, (session_id,))
            for room_id, channel_id, member_id, _name, bound_session_id in active_bindings(repos):
                if same_session_id(bound_session_id, session_id) or same_session_id(
                    session_id, bound_session_id
                ):
                    save_observation_and_emit(
                        repos,
                        room_id=room_id,
                        channel_id=channel_id,
                        member_id=member_id,
                        session_id=bound_session_id,
                        presence=presence,
                        activity=activity,
                        observed_at=observed_at,
                        session_name=session_name,
                        session_model=session_model,
                        refresh_cutoff=cutoff,
                        activity_source=activity_source,
                    )

    def refresh_presence(
        self, logger: logging.Logger, cancelled: Callable[[], bool], *, full: bool = True
    ) -> None:
        with self.scope.read() as repos:
            bindings = [
                (room_id, channel_id, session_id)
                for room_id, channel_id, _member_id, _name, session_id in active_bindings(repos)
            ]
            presences = repos.members.active_binding_presences() if bindings and not full else {}
        if not bindings or cancelled():
            return
        session_ids = list(dict.fromkeys(session_id for _, _, session_id in bindings))
        outcomes = self._inspect_sessions_presence(session_ids, cancelled, include_offline=full)
        if not full and not cancelled():
            stale_ids = [
                sid
                for sid in session_ids
                if sid not in outcomes and presences.get(sid, set()) - {"offline"}
            ]
            if stale_ids:
                outcomes.update(
                    self._inspect_sessions_presence(stale_ids, cancelled, include_offline=True)
                )
        if cancelled() or not outcomes:
            return
        sessions: list[SessionInfo] = []
        missing: set[str] = set()
        for session_id, outcome in outcomes.items():
            info = self._record_presence_result(session_id, outcome, logger)
            if info is not None:
                sessions.append(info)
            elif isinstance(outcome, SessionNotFoundError):
                missing.add(session_id)
        inspected_ids = frozenset(outcomes)
        missing_sessions = frozenset(missing)
        observed_at = datetime.now(UTC)
        for room_id, channel_id in dict.fromkeys(
            (room_id, channel_id) for room_id, channel_id, sid in bindings if sid in inspected_ids
        ):
            if cancelled():
                return
            self.record_observations(
                room_id,
                sessions,
                observed_at,
                channel_id=channel_id,
                missing_sessions=missing_sessions,
                inspected_ids=inspected_ids,
            )
