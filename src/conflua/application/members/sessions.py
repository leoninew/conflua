from __future__ import annotations

import logging
from collections.abc import Callable, Iterable, Mapping, Sequence
from datetime import UTC, datetime, timedelta
from typing import Protocol, cast

from conflua.application.dto.members import (
    ChangedMember,
    ClosedSession,
    CreatedSession,
    CreateSessionRequest,
    MemberInterruptResult,
    SessionBinding,
    SessionCandidate,
    SessionInfo,
    SessionSnapshot,
)
from conflua.application.dto.session_models import (
    SessionModelCatalog,
    SessionModelOption,
    UpdateSessionModel,
    apply_allowed_models_to_catalog,
)
from conflua.application.errors.members import (
    MemberResumeConflictError,
    MemberResumeNotFoundError,
    MemberResumeUnavailableError,
    SessionBoundElsewhereError,
    SessionCloseFailure,
    SessionCloseRejectedError,
    SessionCloseUnknownError,
    SessionCreationRejectedError,
    SessionInterruptRejectedError,
    SessionModelRejectedError,
    SessionResumeRejectedError,
    SessionUnavailableError,
)
from conflua.application.members.presence import (
    _KNOWN_RUNTIMES,
    MemberPresenceService,
    active_bindings,
    offline_session_activity,
    save_observation_and_emit,
    session_activity,
)
from conflua.application.persistence import (
    Repositories,
    attach_metadata_repository_key,
    build_metadata,
    lock_active_session_channels,
    lock_room_session_channels,
    record_session_change,
    resolve_active_channel,
    resolve_channel,
    session_joined_channels,
)
from conflua.application.rooms.ports import RepositoryKeyResolver
from conflua.application.transactions import OperationGuard, RepositoryScope
from conflua.domain.rooms.errors import RoomConflictError, RoomInputError, RoomNotFoundError
from conflua.domain.rooms.members import (
    OBSERVATION_CHECKPOINT,
    active_member,
    joined_session_members,
    observation_cutoff,
)
from conflua.domain.rooms.models import AgentRuntime
from conflua.domain.rooms.names import DEFAULT_SESSION_NAME_MAX_LENGTH
from conflua.domain.rooms.rules import (
    canonical_session_id,
    normalize_workspace_path,
    same_session_id,
)


def normalize_session_name(name: str, max_length: int) -> str:
    normalized = name.strip()
    if not normalized:
        raise RoomInputError("会话名称不能为空")
    if len(normalized) > max_length:
        raise RoomInputError(f"会话名称不能超过 {max_length} 个字符", code="session_name_too_long")
    return normalized


def read_session_metadata[T](read: Callable[[], T]) -> T:
    try:
        return read()
    except Exception as exc:
        raise SessionUnavailableError(
            "无法读取会话信息，请刷新后重试", code="session_metadata_unavailable"
        ) from exc


class SessionDriver(Protocol):
    def list_sessions(
        self, working_path: str | None = None, *, runtime: AgentRuntime | None = None
    ) -> list[SessionInfo]: ...
    def find_session(
        self, thread_id: str, *, runtime: AgentRuntime | None = None
    ) -> SessionInfo | None: ...
    def connected_sessions(self, session_ids: frozenset[str]) -> list[SessionInfo]: ...
    def create_session(
        self,
        working_path: str,
        model: str,
        *,
        runtime: AgentRuntime | None = None,
        reasoning_effort: str | None = None,
    ) -> SessionInfo: ...
    def rename_session(self, session_id: str, name: str) -> SessionInfo: ...
    def close_session(self, thread_id: str) -> ClosedSession: ...
    def inspect(self, thread_id: str, *, runtime: AgentRuntime | None = None) -> SessionInfo: ...
    def inspect_sessions(
        self,
        thread_ids: Sequence[str],
        *,
        cancelled: Callable[[], bool] | None = None,
        include_offline: bool = True,
    ) -> dict[str, SessionInfo | Exception]: ...
    def interrupt(self, thread_id: str) -> MemberInterruptResult: ...
    def resume_session(self, session_id: str, *, cwd: str | None = None) -> SessionInfo: ...
    def list_models(self, *, runtime: AgentRuntime | None = None) -> list[SessionModelOption]: ...
    def model_catalog(self, thread_id: str) -> SessionModelCatalog: ...
    def update_model(self, thread_id: str, request: UpdateSessionModel) -> SessionModelCatalog: ...


class MemberSessionService:
    """Manages runtime session discovery, lifecycle, control, and model operations."""

    def __init__(
        self,
        scope: RepositoryScope[Repositories],
        guard: OperationGuard,
        driver: SessionDriver,
        presence: MemberPresenceService,
        *,
        channel_id: str | None = None,
        logger: logging.Logger | None = None,
        allowed_models_provider: Callable[[AgentRuntime], Sequence[str]] | None = None,
        session_name_max_length: int = DEFAULT_SESSION_NAME_MAX_LENGTH,
        observation_checkpoint: timedelta = OBSERVATION_CHECKPOINT,
        repository_resolver: RepositoryKeyResolver | None = None,
    ) -> None:
        self.scope = scope
        self.guard = guard
        self.driver = driver
        self.presence = presence
        self.channel_id = channel_id
        self.logger = logger or logging.getLogger(__name__)
        self.allowed_models_provider = allowed_models_provider
        self._session_name_max_length = session_name_max_length
        self._observation_checkpoint = observation_checkpoint
        self._repository_resolver = repository_resolver

    @staticmethod
    def _metadata[T](read: Callable[[], T]) -> T:
        return read_session_metadata(read)

    @staticmethod
    def _active_bindings(repos: Repositories) -> list[tuple[str, str, str, str, str]]:
        return active_bindings(repos)

    @staticmethod
    def _session_snapshot(info: SessionInfo) -> SessionSnapshot:
        return SessionSnapshot(
            id=info.id,
            provider=info.provider,
            runtime=info.runtime,
            name=info.name,
            status=info.status,
            archived=info.archived,
            model=info.model,
            reasoning_effort=info.reasoning_effort,
            cwd=info.cwd,
            usable=info.usable,
            can_rename=info.can_rename,
        )

    def candidates(
        self, room_id: str, *, runtime: AgentRuntime = "codex"
    ) -> list[SessionCandidate]:
        with self.scope.read() as repos:
            room, channel = resolve_active_channel(repos, room_id, self.channel_id)
            working_path = repos.channels.working_path(
                room.id, channel.id, workspace_path=room.workspace_path
            )
        observed_at = datetime.now(UTC)
        sessions = self._metadata(lambda: self.driver.list_sessions(working_path, runtime=runtime))
        self.presence.record_observations(room_id, sessions, observed_at, runtime=runtime)
        sessions = [info for info in sessions if not info.archived]
        with self.scope.read() as repos:
            room, channel = resolve_channel(repos, room_id, self.channel_id)
            members = repos.members.list_members(room.id, channel.id)
            joined = joined_session_members(members)
            joined_channels = session_joined_channels(repos, room.id, room.workspace_path)
        result: list[SessionCandidate] = []
        for info in sessions:
            result.append(
                SessionCandidate(
                    id=info.id,
                    name=info.name,
                    provider=info.provider,
                    runtime=info.runtime,
                    model=info.model,
                    presence=info.presence,
                    archived=info.archived,
                    observed_at=observed_at,
                    member_id=joined.get(info.id),
                    joined_channels=joined_channels.get(info.id, []),
                    usable=info.usable,
                    unavailable_reason=info.unavailable_reason,
                    unavailable_reason_code=info.unavailable_reason_code,
                    can_rename=info.can_rename,
                )
            )
        return result

    def create_session(self, request: CreateSessionRequest) -> CreatedSession:
        requested_path = normalize_workspace_path(request.cwd)
        info = self._create_session_info(
            requested_path,
            request.model,
            runtime=request.runtime,
            reasoning_effort=request.reasoning_effort,
        )
        return CreatedSession(
            id=info.id,
            provider=info.provider,
            runtime=info.runtime,
            name=info.name,
            status=info.status,
            archived=info.archived,
            model=info.model,
            reasoning_effort=info.reasoning_effort,
            cwd=info.cwd,
            requested_model=request.model,
            usable=None,
            can_rename=info.can_rename,
        )

    def _create_session_info(
        self,
        working_path: str,
        model: str,
        *,
        runtime: AgentRuntime = "codex",
        reasoning_effort: str | None = None,
    ) -> SessionInfo:
        try:
            if reasoning_effort is None:
                return self.driver.create_session(working_path, model, runtime=runtime)
            return self.driver.create_session(
                working_path, model, runtime=runtime, reasoning_effort=reasoning_effort
            )
        except SessionCreationRejectedError as exc:
            raise RoomConflictError(str(exc), code=exc.code) from exc

    def _close_unreferenced_session(
        self, session_id: str, *, on_removal: bool = False
    ) -> ClosedSession:
        session_id = canonical_session_id(session_id)
        with self.guard.session(session_id):
            bindings = self.session_bindings(session_id)
            if bindings:
                raise SessionBoundElsewhereError(
                    "该会话仍有绑定，请先解绑或删除相关成员再关闭",
                    session_id=session_id,
                    bindings=bindings,
                )
            if on_removal:
                close_on_removal = getattr(self.driver, "close_session_on_removal", None)
                if callable(close_on_removal):
                    return cast(ClosedSession, close_on_removal(session_id))
            return self.driver.close_session(session_id)

    def close_session(self, session_id: str) -> ClosedSession:
        return self._close_unreferenced_session(session_id, on_removal=False)

    def close_unreferenced_sessions(
        self,
        room_id: str,
        session_ids: Sequence[str] | Iterable[str],
        *,
        member_ids: Mapping[str, str] | None = None,
        record_offline: bool = False,
    ) -> dict[str, SessionCloseFailure]:
        closed: dict[str, datetime] = {}
        failures: dict[str, SessionCloseFailure] = {}
        for session_id in dict.fromkeys(session_ids):
            member_id = member_ids.get(session_id, "") if member_ids else ""
            try:
                self._close_after_removal(room_id, member_id, session_id)
            except SessionBoundElsewhereError:
                continue
            except (SessionCloseRejectedError, SessionCloseUnknownError) as exc:
                failures[session_id] = exc
            else:
                closed[session_id] = datetime.now(UTC)
        if record_offline and closed and self.channel_id is not None:
            self._record_closed_sessions_offline(room_id, self.channel_id, closed)
        return failures

    def _record_closed_sessions_offline(
        self,
        room_id: str,
        channel_id: str,
        closed: Mapping[str, datetime],
    ) -> None:
        closed_by_canonical = {
            canonical_session_id(session_id): observed_at
            for session_id, observed_at in closed.items()
        }
        with self.scope.write() as repos:
            lock_room_session_channels(
                repos,
                room_id,
                closed_by_canonical.keys(),
                include_channel_ids=(channel_id,),
            )
            matched: list[tuple[str, str, str, datetime]] = []
            for member in repos.members.list_members(room_id, channel_id):
                if member.kind != "agent" or not member.session_id:
                    continue
                observed_at = closed_by_canonical.get(canonical_session_id(member.session_id))
                if observed_at is not None:
                    matched.append(
                        (member.id, member.session_id, member.activity_source, observed_at)
                    )
            if not matched:
                return
            runtimes = repos.members.session_runtimes(
                [session_id for _, session_id, _, _ in matched]
            )
            for member_id, session_id, fallback_runtime, observed_at in matched:
                runtime_key, activity = offline_session_activity(
                    runtimes.get(session_id) or fallback_runtime
                )
                save_observation_and_emit(
                    repos,
                    room_id=room_id,
                    channel_id=channel_id,
                    member_id=member_id,
                    session_id=session_id,
                    presence="offline",
                    activity=activity,
                    observed_at=observed_at,
                    session_name=None,
                    session_model=None,
                    refresh_cutoff=observation_cutoff(
                        observed_at, checkpoint=self._observation_checkpoint
                    ),
                    activity_source=runtime_key,
                )

    def _close_after_removal(self, room_id: str, member_id: str, session_id: str) -> ClosedSession:
        try:
            return self._close_unreferenced_session(session_id, on_removal=True)
        except SessionCloseRejectedError as exc:
            if exc.code != "session_not_found":
                raise
            self.logger.warning(
                "Session missing or expired during member removal; "
                "member removed without closing session room=%s member=%s session=%s reason=%s",
                room_id,
                member_id,
                session_id,
                exc,
            )
            return ClosedSession(session_id=session_id, status="not_found")
        except (SessionCloseUnknownError, SessionBoundElsewhereError):
            raise
        except RoomConflictError as exc:
            raise SessionCloseRejectedError(str(exc), session_id=session_id, code=exc.code) from exc
        except Exception as exc:
            raise SessionCloseUnknownError("无法确认会话关闭结果", session_id=session_id) from exc

    def rename_session(self, session_id: str, name: str) -> SessionSnapshot:
        session_id = canonical_session_id(session_id)
        normalized = normalize_session_name(name, self._session_name_max_length)
        with self.guard.session(session_id):
            info = self.driver.rename_session(session_id, normalized)
            with self.scope.write() as repos:
                lock_active_session_channels(repos, (session_id,))
                updated_rooms = set(repos.members.update_session_name(session_id, info.name))
                if updated_rooms:
                    channels = {
                        (room_id, channel_id)
                        for room_id, channel_id, _, _, bound_id in self._active_bindings(repos)
                        if room_id in updated_rooms and same_session_id(bound_id, session_id)
                    }
                    for room_id, channel_id in sorted(channels):
                        repos.events.append(room_id, channel_id, "session", session_id)
            return self._session_snapshot(info)

    def session_bindings(self, session_id: str) -> list[SessionBinding]:
        session_id = canonical_session_id(session_id)
        with self.scope.read() as repos:
            bindings = self._active_bindings(repos)
            return [
                SessionBinding(
                    room_id=room_id,
                    channel_id=channel_id,
                    member_id=member_id,
                    member_name=member_name,
                )
                for room_id, channel_id, member_id, member_name, stored_session_id in bindings
                if same_session_id(stored_session_id, session_id)
            ]

    def session_status(
        self, session_id: str, *, runtime: AgentRuntime | None = None
    ) -> SessionSnapshot:
        session_id = canonical_session_id(session_id)
        info = self._metadata(lambda: self.driver.find_session(session_id, runtime=runtime))
        if info is None:
            raise RoomNotFoundError("会话不存在或无法查询", code="session_not_found")
        return self._session_snapshot(info)

    def interrupt(self, room_id: str, member_id: str) -> MemberInterruptResult:
        with self.scope.read() as repos:
            room, channel = resolve_active_channel(repos, room_id, self.channel_id)
            member = active_member(repos.members.list_members(room.id, channel.id), member_id)
            if member.kind != "agent" or not member.session_id:
                raise RoomConflictError("该成员不支持打断", code="member_interrupt_unsupported")
            session_id = member.session_id
        try:
            return self.driver.interrupt(session_id)
        except SessionInterruptRejectedError as exc:
            raise RoomConflictError(str(exc), code=exc.code) from exc

    def resume(self, room_id: str, member_id: str) -> ChangedMember:
        with self.scope.read() as repos:
            try:
                room, channel = resolve_active_channel(repos, room_id, self.channel_id)
                member = active_member(repos.members.list_members(room.id, channel.id), member_id)
            except RoomNotFoundError as exc:
                raise MemberResumeNotFoundError(
                    str(exc),
                    code=exc.code,
                    channel_id=self.channel_id,
                    member_id=member_id,
                    phase="resolve_member",
                ) from exc
            if member.kind != "agent" or not member.session_id:
                raise MemberResumeConflictError(
                    "该成员不支持恢复会话",
                    code="member_resume_unsupported",
                    outcome="rejected",
                    phase="resolve_member",
                    channel_id=channel.id,
                    member_id=member_id,
                    runtime="user" if member.kind == "human" else "unknown",
                )
            resolved_room_id = room.id
            resolved_channel_id = channel.id
            session_id = member.session_id
            raw_runtime = repos.members.session_runtime(session_id)
            runtime: str = raw_runtime if raw_runtime in _KNOWN_RUNTIMES else "unknown"
            working_path = repos.channels.working_path(
                room.id, channel.id, workspace_path=room.workspace_path
            )
        with self.guard.session(session_id):
            try:
                info = self.driver.resume_session(session_id, cwd=working_path)
            except SessionResumeRejectedError as exc:
                raise MemberResumeConflictError(
                    str(exc),
                    code=exc.code,
                    outcome=exc.outcome,
                    phase=exc.phase or "driver_resume",
                    session_id=exc.session_id or session_id,
                    recovery=exc.recovery,
                    unarchived=exc.unarchived,
                    channel_id=resolved_channel_id,
                    member_id=member_id,
                    runtime=exc.runtime or runtime,
                ) from exc
            except SessionUnavailableError as exc:
                raise MemberResumeUnavailableError(
                    str(exc),
                    code=exc.code,
                    recovery=exc.recovery,
                    outcome=exc.outcome,
                    phase=exc.phase or "driver_resume",
                    session_id=exc.session_id or session_id,
                    unarchived=exc.unarchived,
                    channel_id=resolved_channel_id,
                    member_id=member_id,
                    runtime=exc.runtime or runtime,
                ) from exc
            except Exception as exc:
                raise MemberResumeUnavailableError(
                    "无法确认恢复会话结果，请先刷新核查状态",
                    code="session_resume_unknown",
                    recovery="refresh_session",
                    outcome="unknown",
                    phase="driver_resume",
                    session_id=session_id,
                    channel_id=resolved_channel_id,
                    member_id=member_id,
                    runtime=runtime,
                ) from exc
            observed_at = datetime.now(UTC)
            cutoff = observation_cutoff(observed_at, checkpoint=self._observation_checkpoint)
            activity = session_activity(info)
            try:
                with self.scope.write() as repos:
                    lock_active_session_channels(
                        repos,
                        (session_id,),
                        include_targets=((resolved_room_id, resolved_channel_id),),
                    )
                    members = repos.members.list_members(resolved_room_id, resolved_channel_id)
                    current = next((item for item in members if item.id == member_id), None)
                    if (
                        current is None
                        or current.deleted_at is not None
                        or current.kind != "agent"
                        or not same_session_id(current.session_id, session_id)
                    ):
                        raise MemberResumeConflictError(
                            "原会话可能已恢复，但成员会话已变化，请刷新后核查",
                            code="session_binding_changed",
                            outcome="partial",
                            phase="binding_check",
                            session_id=session_id,
                            recovery="refresh_session",
                            channel_id=resolved_channel_id,
                            member_id=member_id,
                            runtime=info.runtime,
                        )
                    for (
                        b_room_id,
                        b_channel_id,
                        b_member_id,
                        _b_name,
                        bound_session_id,
                    ) in self._active_bindings(repos):
                        if same_session_id(bound_session_id, session_id):
                            save_observation_and_emit(
                                repos,
                                room_id=b_room_id,
                                channel_id=b_channel_id,
                                member_id=b_member_id,
                                session_id=bound_session_id,
                                presence=info.presence,
                                activity=activity,
                                observed_at=observed_at,
                                session_name=info.name,
                                session_model=info.model,
                                refresh_cutoff=cutoff,
                                activity_source=info.runtime,
                            )
                    refreshed = active_member(
                        repos.members.list_members(resolved_room_id, resolved_channel_id), member_id
                    )
                    metadata = build_metadata(repos, resolved_room_id, resolved_channel_id)
            except MemberResumeConflictError:
                raise
            except Exception as exc:
                raise MemberResumeUnavailableError(
                    "原会话已恢复，但保存成员观测状态失败，请刷新同步状态",
                    code="session_resume_unknown",
                    recovery="refresh_session",
                    outcome="partial",
                    phase="observation_save",
                    session_id=session_id,
                    channel_id=resolved_channel_id,
                    member_id=member_id,
                    runtime=info.runtime,
                ) from exc
            return ChangedMember(
                **refreshed.model_dump(),
                metadata=attach_metadata_repository_key(metadata, self._repository_resolver),
            )

    def close_member_session(self, room_id: str, member_id: str) -> ChangedMember:
        with self.scope.read() as repos:
            room, channel = resolve_active_channel(repos, room_id, self.channel_id)
            member = active_member(repos.members.list_members(room.id, channel.id), member_id)
            if member.kind != "agent" or not member.session_id:
                raise RoomConflictError(
                    "该成员不支持关闭会话", code="member_close_session_unsupported"
                )
            if member.presence == "busy":
                raise RoomConflictError("该成员正在忙碌，请先打断再关闭会话", code="member_busy")
            resolved_room_id = room.id
            resolved_channel_id = channel.id
            session_id = member.session_id
            raw_runtime = repos.members.session_runtime(session_id)
        with self.guard.session(session_id):
            self.driver.close_session(session_id)
            observed_at = datetime.now(UTC)
            cutoff = observation_cutoff(observed_at, checkpoint=self._observation_checkpoint)
            runtime_key, activity = offline_session_activity(raw_runtime)
            with self.scope.write() as repos:
                lock_active_session_channels(
                    repos,
                    (session_id,),
                    include_targets=((resolved_room_id, resolved_channel_id),),
                )
                for (
                    b_room_id,
                    b_channel_id,
                    b_member_id,
                    _b_name,
                    bound_session_id,
                ) in self._active_bindings(repos):
                    if same_session_id(bound_session_id, session_id):
                        save_observation_and_emit(
                            repos,
                            room_id=b_room_id,
                            channel_id=b_channel_id,
                            member_id=b_member_id,
                            session_id=bound_session_id,
                            presence="offline",
                            activity=activity,
                            observed_at=observed_at,
                            session_name=None,
                            session_model=None,
                            refresh_cutoff=cutoff,
                            activity_source=runtime_key,
                        )
                members = repos.members.list_members(resolved_room_id, resolved_channel_id)
                refreshed = next((item for item in members if item.id == member_id), member)
                metadata = build_metadata(repos, resolved_room_id, resolved_channel_id)
            return ChangedMember(
                **refreshed.model_dump(),
                metadata=attach_metadata_repository_key(metadata, self._repository_resolver),
            )

    def _model_target(
        self, room_id: str, member_id: str, *, active_only: bool = False
    ) -> tuple[str, str, AgentRuntime]:
        with self.scope.read() as repos:
            room, channel = (
                resolve_active_channel(repos, room_id, self.channel_id)
                if active_only
                else resolve_channel(repos, room_id, self.channel_id)
            )
            member = active_member(repos.members.list_members(room.id, channel.id), member_id)
            if member.kind != "agent" or not member.session_id:
                raise RoomConflictError("该成员不支持模型切换", code="member_model_unsupported")
            runtime = repos.members.session_runtime(member.session_id) or "codex"
            return room.id, member.session_id, runtime

    def _allowed_models(self, runtime: AgentRuntime) -> Sequence[str]:
        provider = self.allowed_models_provider
        return provider(runtime) if provider is not None else ()

    def _sync_session_model(self, room_id: str, session_id: str, model: str | None) -> None:
        normalized = model.strip() if isinstance(model, str) else ""
        if not normalized:
            return
        with self.scope.write() as repos:
            include_ids = (self.channel_id,) if self.channel_id is not None else ()
            lock_room_session_channels(
                repos, room_id, (session_id,), include_channel_ids=include_ids
            )
            if self.channel_id is not None:
                _room, channel = resolve_channel(repos, room_id, self.channel_id)
                if channel.status != "active":
                    return
            if not repos.members.update_session_model(room_id, session_id, normalized):
                return
            record_session_change(repos, room_id, session_id)

    def _run_model_operation(
        self,
        room_id: str,
        member_id: str,
        operation: Callable[[str], SessionModelCatalog],
        *,
        expected_session_id: str | None = None,
    ) -> SessionModelCatalog:
        resolved_room_id, session_id, runtime = self._model_target(
            room_id, member_id, active_only=True
        )
        if expected_session_id is not None and not (
            same_session_id(session_id, expected_session_id)
            or same_session_id(expected_session_id, session_id)
        ):
            raise RoomConflictError("成员会话已变化，请重新选择", code="session_binding_changed")
        allowed = self._allowed_models(runtime)
        try:
            catalog = operation(session_id)
        except SessionModelRejectedError as exc:
            raise RoomConflictError(str(exc), code=exc.code) from exc
        if catalog.current_model:
            self._sync_session_model(resolved_room_id, session_id, catalog.current_model)
        return apply_allowed_models_to_catalog(catalog, allowed)

    def model_catalog(self, room_id: str, member_id: str) -> SessionModelCatalog:
        return self._run_model_operation(room_id, member_id, self.driver.model_catalog)

    def update_model(
        self, room_id: str, member_id: str, request: UpdateSessionModel
    ) -> SessionModelCatalog:
        return self._run_model_operation(
            room_id,
            member_id,
            lambda session_id: self.driver.update_model(session_id, request),
            expected_session_id=request.session_id,
        )
