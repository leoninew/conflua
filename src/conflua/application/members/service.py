import logging
from collections.abc import Callable, Iterable, Mapping, Sequence
from copy import deepcopy
from datetime import UTC, datetime, timedelta

from conflua.application.dto.members import (
    AddMember,
    BindMember,
    ChangedMember,
    ClosedSession,
    CreatedSession,
    CreateMember,
    CreateSessionRequest,
    MemberInterruptResult,
    MemberRemovalResult,
    RemoveMemberRequest,
    SessionBinding,
    SessionCandidate,
    SessionInfo,
    SessionSnapshot,
    UpdateMember,
)
from conflua.application.dto.session_models import SessionModelCatalog, UpdateSessionModel
from conflua.application.errors.members import (
    MemberAdditionFailedError,
    MemberGroupRemovalPartialError,
    MemberRemovalPartialError,
    MemberUpdatePartialError,
    SessionBindingUnavailableError,
    SessionBoundElsewhereError,
    SessionCloseFailure,
    SessionCloseRejectedError,
    SessionCloseUnknownError,
    SessionRenameUnsupportedError,
)
from conflua.application.members.groups import MemberGroupService, validate_member_group
from conflua.application.members.presence import (
    _KNOWN_RUNTIMES,
    _RUNTIME_ACTIVITY_TEMPLATES,
    _UNVERIFIED_SESSION_ACTIVITIES,
    CODEX_SESSION_MISSING_ACTIVITY,
    MemberPresenceService,
    session_activity,
)
from conflua.application.members.sessions import (
    MemberSessionService,
    SessionDriver,
    normalize_session_name,
    read_session_metadata,
)
from conflua.application.persistence import (
    Repositories,
    attach_metadata_repository_key,
    build_metadata,
    load_room_state,
    lock_room_session_channels,
    resolve_active_channel,
    save_room_state,
)
from conflua.application.rooms.ports import RepositoryKeyResolver
from conflua.application.transactions import OperationGuard, RepositoryScope
from conflua.domain.identifiers import new_tsid
from conflua.domain.rooms.errors import RoomConflictError, RoomInputError
from conflua.domain.rooms.members import (
    OBSERVATION_CHECKPOINT,
    bind_member_session,
    editable_member,
    rename_member,
    retire_member,
    unbind_member_session,
    validate_member_bindable,
)
from conflua.domain.rooms.models import AgentRuntime, Member, RoomState, Session
from conflua.domain.rooms.names import DEFAULT_SESSION_NAME_MAX_LENGTH
from conflua.domain.rooms.rules import (
    canonical_session_id,
    normalize_workspace_identity,
    same_session_id,
    validate_member,
)

__all__ = [
    "CODEX_SESSION_MISSING_ACTIVITY",
    "MemberService",
    "_KNOWN_RUNTIMES",
    "_RUNTIME_ACTIVITY_TEMPLATES",
    "_UNVERIFIED_SESSION_ACTIVITIES",
]


class MemberService:
    def __init__(
        self,
        scope: RepositoryScope[Repositories],
        guard: OperationGuard,
        driver: SessionDriver,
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
        self.channel_id = channel_id
        self.logger = logger or logging.getLogger(__name__)
        self.allowed_models_provider = allowed_models_provider
        self._session_name_max_length = session_name_max_length
        self._observation_checkpoint = observation_checkpoint
        self._repository_resolver = repository_resolver
        self._presence = MemberPresenceService(
            scope,
            driver,
            channel_id=channel_id,
            observation_checkpoint=observation_checkpoint,
        )
        self._sessions = MemberSessionService(
            scope,
            guard,
            driver,
            self._presence,
            channel_id=channel_id,
            logger=self.logger,
            allowed_models_provider=allowed_models_provider,
            session_name_max_length=session_name_max_length,
            observation_checkpoint=observation_checkpoint,
            repository_resolver=repository_resolver,
        )
        self._presence_lock = self._presence._presence_lock
        self.unavailable_presence_sessions = self._presence.unavailable_presence_sessions

    @staticmethod
    def activity(info: SessionInfo) -> str:
        return session_activity(info)

    def candidates(
        self, room_id: str, *, runtime: AgentRuntime = "codex"
    ) -> list[SessionCandidate]:
        return self._sessions.candidates(room_id, runtime=runtime)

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
        self._presence.record_observations(
            room_id,
            sessions,
            observed_at,
            channel_id=channel_id,
            runtime=runtime,
            missing_sessions=missing_sessions,
            inspected_ids=inspected_ids,
        )

    @staticmethod
    def _validate_session_directory(info: SessionInfo, working_path: str) -> None:
        if info.cwd is None or normalize_workspace_identity(
            info.cwd
        ) != normalize_workspace_identity(working_path):
            raise SessionBindingUnavailableError(
                "会话工作目录与频道工作目录不一致或无法核验",
                session_id=info.id,
                code="session_directory_mismatch",
            )

    def update_member(self, room_id: str, member_id: str, request: UpdateMember) -> ChangedMember:
        session_name = (
            normalize_session_name(request.session_name, self._session_name_max_length)
            if request.session_name is not None
            else None
        )
        update_group = "group_id" in request.model_fields_set
        may_migrate = request.target_channel_id is not None and (
            self.channel_id is None or request.target_channel_id != self.channel_id
        )
        is_write = request.name is not None or update_group or may_migrate
        scope = self.scope.write if is_write else self.scope.read
        with scope() as repos:
            if is_write and may_migrate:
                repos.rooms.lock(room_id)
                room = repos.rooms.room(room_id)
                source_channel_id = (
                    self.channel_id
                    if self.channel_id is not None
                    else repos.channels.default_channel_id(room_id)
                )
                repos.channels.lock_room_channels(room.id)
                state = load_room_state(repos, room.id, source_channel_id, active_only=True)
            else:
                state = load_room_state(
                    repos, room_id, self.channel_id, active_only=True, lock=is_write
                )
                source_channel_id = state.channel_id
            migrating = (
                request.target_channel_id is not None
                and request.target_channel_id != source_channel_id
            )
            if migrating:
                assert request.target_channel_id is not None
                if update_group and request.group_id is not None:
                    raise RoomInputError(
                        "迁移成员时不能指定分组，迁移后将自动移出原分组",
                        code="member_migrate_group_forbidden",
                    )
                changed, session_id = self._migrate_member(
                    repos,
                    room_id,
                    state,
                    member_id,
                    request.target_channel_id,
                    request.name,
                )
                member_updated = True
            else:
                original = deepcopy(state)
                member = (
                    editable_member(state, member_id)
                    if request.name is None
                    else rename_member(state, member_id, request.name)
                )
                if update_group:
                    validate_member_group(repos, state.room.id, state.channel_id, request.group_id)
                    member.group_id = request.group_id
                member_updated = state.members != original.members
                if member_updated:
                    save_room_state(repos, state, original)
                changed = ChangedMember(
                    **member.model_dump(),
                    channel_id=source_channel_id,
                    metadata=build_metadata(repos, room_id, source_channel_id),
                )
                session_id = member.session_id
        changed.metadata = attach_metadata_repository_key(
            changed.metadata, self._repository_resolver
        )
        if session_name is None:
            return changed
        try:
            if session_id is None:
                raise SessionRenameUnsupportedError("该成员未绑定可修改名称的会话")
            self.rename_session(session_id, session_name)
        except Exception as exc:
            if member_updated:
                raise MemberUpdatePartialError(changed, exc) from exc
            raise
        with self.scope.read() as repos:
            refreshed_metadata = build_metadata(repos, room_id, source_channel_id)
        changed.metadata = attach_metadata_repository_key(
            refreshed_metadata, self._repository_resolver
        )
        return changed

    def _migrate_member(
        self,
        repos: Repositories,
        room_id: str,
        source_state: RoomState,
        member_id: str,
        target_channel_id: str,
        requested_name: str | None,
    ) -> tuple[ChangedMember, str | None]:
        source_original = deepcopy(source_state)
        target_state = load_room_state(repos, room_id, target_channel_id, active_only=True)
        target_original = deepcopy(target_state)
        source_working_path = repos.channels.working_path(
            source_state.room.id,
            source_state.channel_id,
            workspace_path=source_state.room.workspace_path,
        )
        target_working_path = repos.channels.working_path(
            target_state.room.id,
            target_state.channel_id,
            workspace_path=target_state.room.workspace_path,
        )
        if normalize_workspace_identity(source_working_path) != normalize_workspace_identity(
            target_working_path
        ):
            raise RoomConflictError(
                "目标频道工作目录与当前频道不一致，无法迁移",
                code="channel_directory_mismatch",
            )
        source_member = editable_member(source_state, member_id)
        next_name = requested_name if requested_name is not None else source_member.name
        try:
            validate_member(target_state, next_name)
        except RoomConflictError as exc:
            raise RoomConflictError("目标频道中已有同名成员", code="member_name_conflict") from exc
        if source_member.session_id is not None and any(
            item.deleted_at is None and same_session_id(item.session_id, source_member.session_id)
            for item in target_state.members
        ):
            raise RoomConflictError(
                "目标频道中已有绑定同一会话的成员",
                code="member_session_conflict",
            )
        now = datetime.now(UTC)
        retire_member(source_state, member_id, now)
        migrated = Member(
            id=new_tsid(),
            session_id=source_member.session_id,
            group_id=None,
            name=next_name,
            initials=next_name[:2].upper(),
            kind="agent",
            presence=source_member.presence,
            activity=source_member.activity,
            activity_source=source_member.activity_source,
            observed_at=source_member.observed_at or now,
        )
        target_state.members.append(migrated)
        save_room_state(repos, source_state, source_original)
        save_room_state(repos, target_state, target_original)
        changed = ChangedMember(
            **migrated.model_dump(),
            channel_id=target_state.channel_id,
            metadata=build_metadata(repos, room_id, source_state.channel_id),
        )
        return changed, migrated.session_id

    def delete_member(
        self, room_id: str, member_id: str, *, expected_session_id: str | None = None
    ) -> ChangedMember:
        if expected_session_id is not None:
            expected_session_id = canonical_session_id(expected_session_id)
        with self.scope.write() as repos:
            room = repos.rooms.room(room_id)
            target_id = (
                self.channel_id
                if self.channel_id is not None
                else repos.channels.default_channel_id(room_id)
            )
            current = repos.members.get_member(room.id, target_id, member_id)
            pre_sessions = (current.session_id,) if current and current.session_id else ()
            lock_room_session_channels(
                repos, room.id, pre_sessions, include_channel_ids=(target_id,)
            )
            state = load_room_state(repos, room.id, target_id, active_only=True)
            original = deepcopy(state)
            member = retire_member(state, member_id, datetime.now(UTC))
            if expected_session_id is not None and not same_session_id(
                member.session_id, expected_session_id
            ):
                raise RoomConflictError(
                    "成员绑定的会话已变化，请刷新后重试", code="session_binding_changed"
                )
            save_room_state(repos, state, original)
            metadata = build_metadata(repos, room_id, state.channel_id)
        return ChangedMember(
            **member.model_dump(),
            metadata=attach_metadata_repository_key(metadata, self._repository_resolver),
        )

    def remove_member(
        self, room_id: str, member_id: str, request: RemoveMemberRequest
    ) -> MemberRemovalResult:
        changed = self.delete_member(
            room_id, member_id, expected_session_id=request.expected_session_id
        )
        session_id = changed.session_id
        if not request.close_session or session_id is None:
            return MemberRemovalResult(**changed.model_dump())
        try:
            closed = self._sessions._close_after_removal(room_id, member_id, session_id)
        except (
            SessionCloseRejectedError,
            SessionCloseUnknownError,
            SessionBoundElsewhereError,
        ) as exc:
            raise MemberRemovalPartialError(changed, exc) from exc
        return MemberRemovalResult(**changed.model_dump(), session_close=closed)

    def remove_group(
        self,
        room_id: str,
        group_id: str,
        *,
        confirm_contents: bool = False,
        close_session: bool = True,
    ) -> None:
        groups = MemberGroupService(self.scope, self.guard, channel_id=self.channel_id)
        removed_members = groups.delete(room_id, group_id, confirm_contents=confirm_contents)
        if not close_session:
            return

        session_members = {
            member.session_id: member.id
            for member in removed_members
            if member.session_id is not None
        }
        failures = self.close_unreferenced_sessions(
            room_id, session_members.keys(), member_ids=session_members
        )
        if failures:
            raise MemberGroupRemovalPartialError(group_id, failures)

    def close_unreferenced_sessions(
        self,
        room_id: str,
        session_ids: Sequence[str] | Iterable[str],
        *,
        member_ids: Mapping[str, str] | None = None,
        record_offline: bool = False,
    ) -> dict[str, SessionCloseFailure]:
        return self._sessions.close_unreferenced_sessions(
            room_id, session_ids, member_ids=member_ids, record_offline=record_offline
        )

    def interrupt(self, room_id: str, member_id: str) -> MemberInterruptResult:
        return self._sessions.interrupt(room_id, member_id)

    def resume(self, room_id: str, member_id: str) -> ChangedMember:
        return self._sessions.resume(room_id, member_id)

    def close_member_session(self, room_id: str, member_id: str) -> ChangedMember:
        return self._sessions.close_member_session(room_id, member_id)

    def model_catalog(self, room_id: str, member_id: str) -> SessionModelCatalog:
        return self._sessions.model_catalog(room_id, member_id)

    def update_model(
        self, room_id: str, member_id: str, request: UpdateSessionModel
    ) -> SessionModelCatalog:
        return self._sessions.update_model(room_id, member_id, request)

    def create_member(self, room_id: str, request: CreateMember) -> ChangedMember:
        return self._create_member(room_id, request)

    def add_member(self, room_id: str, request: AddMember) -> ChangedMember:
        if request.session.kind == "existing":
            with self.scope.read() as repos:
                resolve_active_channel(repos, room_id, self.channel_id)
            session_id = canonical_session_id(request.session.id)
            with self.guard.session(session_id):
                info = self._binding_info(session_id, runtime=request.session.runtime)
                return self._create_member(room_id, request, info)

        with self.scope.read() as repos:
            state = load_room_state(repos, room_id, self.channel_id, active_only=True)
            validate_member(state, request.name)
            validate_member_group(repos, state.room.id, state.channel_id, request.group_id)
            working_path = state.working_path
        info = self._sessions._create_session_info(
            working_path,
            request.session.model,
            runtime=request.session.runtime,
            reasoning_effort=request.session.reasoning_effort,
        )
        try:
            with self.guard.session(info.id):
                return self._create_member(room_id, request, info)
        except Exception as exc:
            raise MemberAdditionFailedError(info.id) from exc

    def _bind_session_info(
        self,
        state: RoomState,
        member_id: str,
        info: SessionInfo,
        *,
        observed_at: datetime,
    ) -> Member:
        self._validate_session_directory(info, state.working_path)
        existing_model = next(
            (item.model for item in state.sessions if item.id == info.id and item.model),
            None,
        )
        return bind_member_session(
            state,
            member_id,
            Session(
                id=info.id,
                name=info.name,
                provider=info.provider,
                runtime=info.runtime,
                model=info.model or existing_model,
                presence=info.presence,
                observed_at=observed_at,
            ),
            activity=self.activity(info),
            observed_at=observed_at,
        )

    def _create_member(
        self, room_id: str, request: CreateMember | AddMember, info: SessionInfo | None = None
    ) -> ChangedMember:
        with self.scope.write() as repos:
            if info is not None:
                room = repos.rooms.room(room_id)
                target_id = (
                    self.channel_id
                    if self.channel_id is not None
                    else repos.channels.default_channel_id(room_id)
                )
                lock_room_session_channels(
                    repos, room.id, (info.id,), include_channel_ids=(target_id,)
                )
                state = load_room_state(repos, room.id, target_id, active_only=True)
            else:
                state = load_room_state(
                    repos, room_id, self.channel_id, active_only=True, lock=True
                )
            original = deepcopy(state)
            validate_member(state, request.name)
            validate_member_group(repos, state.room.id, state.channel_id, request.group_id)
            now = datetime.now(UTC)
            member = Member(
                id=new_tsid(),
                session_id=None,
                group_id=request.group_id,
                name=request.name,
                initials=request.name[:2].upper(),
                presence="unknown",
                activity="未绑定会话",
                observed_at=now,
            )
            state.members.append(member)
            if info is not None:
                self._bind_session_info(state, member.id, info, observed_at=now)
            save_room_state(repos, state, original)
            metadata = build_metadata(repos, room_id, state.channel_id)
        return ChangedMember(
            **member.model_dump(),
            metadata=attach_metadata_repository_key(metadata, self._repository_resolver),
        )

    def bind(self, room_id: str, member_id: str, request: BindMember) -> ChangedMember:
        session_id = canonical_session_id(request.session_id)
        with self.guard.session(session_id):
            return self._bind(room_id, member_id, request)

    def _bind(self, room_id: str, member_id: str, request: BindMember) -> ChangedMember:
        with self.scope.read() as repos:
            state = load_room_state(repos, room_id, self.channel_id, active_only=True)
            validate_member_bindable(state, member_id)
            working_path = state.working_path
        info = self._binding_info(request.session_id, runtime=request.runtime)
        with self.scope.write() as repos:
            room = repos.rooms.room(room_id)
            target_id = (
                self.channel_id
                if self.channel_id is not None
                else repos.channels.default_channel_id(room_id)
            )
            lock_room_session_channels(repos, room.id, (info.id,), include_channel_ids=(target_id,))
            state = load_room_state(repos, room.id, target_id, active_only=True)
            if normalize_workspace_identity(state.working_path) != normalize_workspace_identity(
                working_path
            ):
                raise RoomConflictError("频道工作目录已变化", code="session_directory_mismatch")
            original = deepcopy(state)
            target = self._bind_session_info(state, member_id, info, observed_at=datetime.now(UTC))
            save_room_state(repos, state, original)
            metadata = build_metadata(repos, room_id, state.channel_id)
        return ChangedMember(
            **target.model_dump(),
            metadata=attach_metadata_repository_key(metadata, self._repository_resolver),
        )

    def _binding_info(self, session_id: str, *, runtime: AgentRuntime | None = None) -> SessionInfo:
        info = read_session_metadata(lambda: self.driver.inspect(session_id, runtime=runtime))
        if info.id != session_id:
            raise SessionBindingUnavailableError(
                "返回的会话身份不匹配",
                session_id=session_id,
                code="session_identity_mismatch",
            )
        if not info.usable:
            raise SessionBindingUnavailableError(
                info.unavailable_reason or "所选会话当前不可用",
                session_id=session_id,
                code=info.unavailable_reason_code or "member_session_unavailable",
            )
        return info

    def unbind(self, room_id: str, member_id: str) -> ChangedMember:
        with self.scope.write() as repos:
            room = repos.rooms.room(room_id)
            target_id = (
                self.channel_id
                if self.channel_id is not None
                else repos.channels.default_channel_id(room_id)
            )
            current = repos.members.get_member(room.id, target_id, member_id)
            pre_sessions = (current.session_id,) if current and current.session_id else ()
            lock_room_session_channels(
                repos, room.id, pre_sessions, include_channel_ids=(target_id,)
            )
            state = load_room_state(repos, room.id, target_id, active_only=True)
            original = deepcopy(state)
            target = unbind_member_session(state, member_id, at=datetime.now(UTC))
            save_room_state(repos, state, original)
            metadata = build_metadata(repos, room_id, state.channel_id)
        return ChangedMember(
            **target.model_dump(),
            metadata=attach_metadata_repository_key(metadata, self._repository_resolver),
        )

    def close_session(self, session_id: str) -> ClosedSession:
        return self._sessions.close_session(session_id)

    def rename_session(self, session_id: str, name: str) -> SessionSnapshot:
        return self._sessions.rename_session(session_id, name)

    def session_bindings(self, session_id: str) -> list[SessionBinding]:
        return self._sessions.session_bindings(session_id)

    def create_session(self, request: CreateSessionRequest) -> CreatedSession:
        return self._sessions.create_session(request)

    def session_status(
        self, session_id: str, *, runtime: AgentRuntime | None = None
    ) -> SessionSnapshot:
        return self._sessions.session_status(session_id, runtime=runtime)

    def refresh_session_presence(self, session_id: str, logger: logging.Logger) -> None:
        self._presence.refresh_session_presence(session_id, logger)

    def refresh_presence(
        self, logger: logging.Logger, cancelled: Callable[[], bool], *, full: bool = True
    ) -> None:
        self._presence.refresh_presence(logger, cancelled, full=full)
