import logging
from collections import defaultdict
from collections.abc import Callable, Iterable, Mapping, Sequence
from copy import deepcopy
from datetime import UTC, datetime, timedelta
from typing import TypeVar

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
    SessionChannel,
    SessionInfo,
    SessionSnapshot,
    UpdateMember,
)
from conflua.application.dto.session_models import (
    SessionModelCatalog,
    UpdateSessionModel,
    apply_allowed_models_to_catalog,
)
from conflua.application.errors.members import (
    MemberAdditionFailedError,
    MemberGroupRemovalPartialError,
    MemberRemovalPartialError,
    MemberResumeConflictError,
    MemberResumeNotFoundError,
    MemberResumeUnavailableError,
    MemberUpdatePartialError,
    SessionBindingUnavailableError,
    SessionBoundElsewhereError,
    SessionCloseFailure,
    SessionCloseRejectedError,
    SessionCloseUnknownError,
    SessionCreationRejectedError,
    SessionInterruptRejectedError,
    SessionModelRejectedError,
    SessionNotFoundError,
    SessionRenameUnsupportedError,
    SessionResumeRejectedError,
    SessionUnavailableError,
)
from conflua.application.members.groups import MemberGroupService, validate_member_group
from conflua.application.members.sessions import SessionDriver, normalize_session_name
from conflua.application.persistence import (
    Repositories,
    build_metadata,
    load_room_state,
    record_session_change,
    resolve_active_channel,
    resolve_channel,
    save_room_state,
)
from conflua.application.transactions import OperationGuard, RepositoryScope
from conflua.domain.identifiers import new_tsid
from conflua.domain.rooms.errors import RoomConflictError, RoomInputError, RoomNotFoundError
from conflua.domain.rooms.members import (
    OBSERVATION_CHECKPOINT,
    active_member,
    active_session_bindings,
    bind_member_session,
    editable_member,
    joined_session_members,
    observation_cutoff,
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
    normalize_workspace_path,
    same_session_id,
    validate_member,
)

T = TypeVar("T")


CODEX_SESSION_MISSING_ACTIVITY = (
    "Codex 会话已不存在（未产生对话的会话不会持久化，重启后会自动清除且无法恢复），请解绑或添加会话"
)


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
    ) -> None:
        self.scope = scope
        self.guard = guard
        self.driver = driver
        self.channel_id = channel_id
        self.logger = logger or logging.getLogger(__name__)
        self.allowed_models_provider = allowed_models_provider
        self._session_name_max_length = session_name_max_length
        self._observation_checkpoint = observation_checkpoint
        self.unavailable_presence_sessions: set[str] = set()

    @staticmethod
    def _metadata(read: Callable[[], T]) -> T:
        try:
            return read()
        except Exception as exc:
            raise SessionUnavailableError(
                "无法读取 Codex 会话，请刷新后重试", code="session_metadata_unavailable"
            ) from exc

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
        self.record_observations(room_id, sessions, observed_at, runtime=runtime)
        sessions = [info for info in sessions if not info.archived]
        with self.scope.read() as repos:
            room, channel = resolve_channel(repos, room_id, self.channel_id)
            members = repos.members.list_members(room.id, channel.id)
            joined = joined_session_members(members)
            channels_by_id = {
                ch.id: ch
                for ch in repos.channels.list_active(room.id, workspace_path=room.workspace_path)
            }
            joined_channels: dict[str, list[SessionChannel]] = defaultdict(list)
            bindings = [
                (session_id, ch_id, member_id)
                for session_id, ch_id, member_id in repos.members.active_bindings_in_room(room.id)
                if ch_id in channels_by_id
            ]
            bindings.sort(
                key=lambda item: (
                    0 if channels_by_id[item[1]].is_default else 1,
                    channels_by_id[item[1]].created_at or datetime.min.replace(tzinfo=UTC),
                    item[1],
                )
            )
            for session_id, ch_id, _member_id in bindings:
                joined_channels[session_id].append(
                    SessionChannel(id=ch_id, name=channels_by_id[ch_id].name)
                )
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

    def record_observations(
        self,
        room_id: str,
        sessions: list[SessionInfo],
        observed_at: datetime,
        *,
        runtime: AgentRuntime | None = None,
        missing_sessions: frozenset[str] = frozenset(),
        inspected_ids: frozenset[str] | None = None,
    ) -> None:
        """Refresh session metadata without changing member names or bindings."""
        by_id = {info.id: info for info in sessions}
        cutoff = observation_cutoff(observed_at, checkpoint=self._observation_checkpoint)
        with self.scope.write() as repos:
            room, channel = resolve_channel(repos, room_id, self.channel_id)
            if channel.status != "active":
                return
            members = repos.members.list_members(room.id, channel.id)
            active_bindings = active_session_bindings(members)
            stored_runtimes = (
                repos.members.session_runtimes(list(active_bindings.values()))
                if active_bindings
                else {}
            )
            for member_id, session_id in active_bindings.items():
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
                    else:
                        activity = {
                            "antigravity": (
                                "未能核验托管会话的当前状态；请检查 Antigravity CLI 配置后刷新"
                            ),
                            "grok": "未能核验托管会话的当前状态；请检查 Grok Build CLI 配置后刷新",
                            "claude": (
                                "未能核验托管会话的当前状态；请检查 Claude Code CLI 配置后刷新"
                            ),
                        }.get(
                            effective_runtime or "codex",
                            "未能核验原会话的当前接入状态；请使用共享 daemon 打开后刷新",
                        )
                    activity_source = effective_runtime or "unknown"
                member_changed, session_changed = repos.members.save_observation(
                    room.id,
                    channel.id,
                    member_id,
                    session_id,
                    presence,
                    activity,
                    observed_at,
                    info.name if info is not None else None,
                    session_model=info.model if info is not None else None,
                    refresh_cutoff=cutoff,
                    activity_source=activity_source,
                )
                if member_changed:
                    repos.events.append(room.id, channel.id, "member", member_id)
                if session_changed:
                    record_session_change(repos, room.id, session_id)

    @staticmethod
    def activity(info: SessionInfo) -> str:
        if info.unavailable_reason:
            return info.unavailable_reason
        if info.runtime == "antigravity":
            return {
                "idle": "Antigravity 会话空闲",
                "active": "Antigravity 会话忙碌，消息可直接投递",
                "offline": "Antigravity 会话离线，当前未建立托管连接；可恢复会话或发送消息自动接管",
            }[info.status]
        if info.runtime in {"grok", "claude"}:
            label = "Claude Code" if info.runtime == "claude" else "Grok Build"
            return {
                "idle": f"{label} 会话空闲",
                "active": f"{label} 会话忙碌，消息将在当前轮次结束后投递",
                "offline": f"{label} 会话离线；可恢复会话或发送消息建立托管连接",
            }[info.status]
        return {
            "idle": "共享 Codex 会话空闲",
            "active": "共享 Codex 会话忙碌，消息可排队",
            "offline": "共享 Codex 会话离线",
        }[info.status]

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
        if (
            request.target_channel_id is not None
            and self.channel_id is not None
            and request.target_channel_id != self.channel_id
            and update_group
            and request.group_id is not None
        ):
            raise RoomInputError(
                "迁移成员时不能指定分组，迁移后将自动移出原分组",
                code="member_migrate_group_forbidden",
            )
        scope = (
            self.scope.write
            if request.name is not None or update_group or may_migrate
            else self.scope.read
        )
        with scope() as repos:
            state = load_room_state(repos, room_id, self.channel_id, active_only=True)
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
            changed.metadata = build_metadata(repos, room_id, source_channel_id)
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
            state = load_room_state(repos, room_id, self.channel_id, active_only=True)
            original = deepcopy(state)
            member = retire_member(state, member_id, datetime.now(UTC))
            if expected_session_id is not None and not same_session_id(
                member.session_id, expected_session_id
            ):
                raise RoomConflictError(
                    "成员绑定的会话已变化，请刷新后重试", code="session_binding_changed"
                )
            save_room_state(repos, state, original)
            return ChangedMember(
                **member.model_dump(), metadata=build_metadata(repos, room_id, state.channel_id)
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
            closed = self._close_after_removal(room_id, member_id, session_id)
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
    ) -> dict[str, SessionCloseFailure]:
        failures: dict[str, SessionCloseFailure] = {}
        for session_id in dict.fromkeys(session_ids):
            member_id = member_ids.get(session_id, "") if member_ids else ""
            try:
                self._close_after_removal(room_id, member_id, session_id)
            except SessionBoundElsewhereError:
                continue
            except (SessionCloseRejectedError, SessionCloseUnknownError) as exc:
                failures[session_id] = exc
        return failures

    def _close_after_removal(self, room_id: str, member_id: str, session_id: str) -> ClosedSession:
        try:
            return self.close_session(session_id)
        except SessionCloseRejectedError as exc:
            if exc.code != "session_not_found":
                raise
            self.logger.warning(
                "Codex session missing or expired during member removal; "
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
            runtime: str = (
                raw_runtime if raw_runtime in {"codex", "antigravity", "grok"} else "unknown"
            )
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
            activity = self.activity(info)
            try:
                with self.scope.write() as repos:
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
                            member_changed, session_changed = repos.members.save_observation(
                                b_room_id,
                                b_channel_id,
                                b_member_id,
                                bound_session_id,
                                info.presence,
                                activity,
                                observed_at,
                                info.name,
                                session_model=info.model,
                                refresh_cutoff=cutoff,
                                activity_source=info.runtime,
                            )
                            if member_changed:
                                repos.events.append(b_room_id, b_channel_id, "member", b_member_id)
                            if session_changed:
                                record_session_change(repos, b_room_id, bound_session_id)
                    refreshed = active_member(
                        repos.members.list_members(resolved_room_id, resolved_channel_id), member_id
                    )
                    return ChangedMember(
                        **refreshed.model_dump(),
                        metadata=build_metadata(repos, resolved_room_id, resolved_channel_id),
                    )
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
            if self.channel_id is not None:
                _room, channel = resolve_channel(repos, room_id, self.channel_id)
                if channel.status != "active":
                    return
            if not repos.members.update_session_model(room_id, session_id, normalized):
                return
            record_session_change(repos, room_id, session_id)

    def model_catalog(self, room_id: str, member_id: str) -> SessionModelCatalog:
        resolved_room_id, session_id, runtime = self._model_target(
            room_id, member_id, active_only=True
        )
        try:
            catalog = self.driver.model_catalog(session_id)
        except SessionModelRejectedError as exc:
            raise RoomConflictError(str(exc), code=exc.code) from exc
        if catalog.current_model:
            self._sync_session_model(resolved_room_id, session_id, catalog.current_model)
        return apply_allowed_models_to_catalog(catalog, self._allowed_models(runtime))

    def update_model(
        self, room_id: str, member_id: str, request: UpdateSessionModel
    ) -> SessionModelCatalog:
        resolved_room_id, session_id, runtime = self._model_target(
            room_id, member_id, active_only=True
        )
        if session_id != request.session_id:
            raise RoomConflictError("成员会话已变化，请重新选择", code="session_binding_changed")
        allowed = self._allowed_models(runtime)
        try:
            catalog = self.driver.update_model(session_id, request)
        except SessionModelRejectedError as exc:
            raise RoomConflictError(str(exc), code=exc.code) from exc
        if catalog.current_model:
            self._sync_session_model(resolved_room_id, session_id, catalog.current_model)
        return apply_allowed_models_to_catalog(catalog, allowed)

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
            working_path = state.working_path
        info = self._create_session_info(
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

    def _create_member(
        self, room_id: str, request: CreateMember | AddMember, info: SessionInfo | None = None
    ) -> ChangedMember:
        with self.scope.write() as repos:
            state = load_room_state(repos, room_id, self.channel_id, active_only=True)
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
                activity="未绑定 Codex 会话",
                observed_at=now,
            )
            state.members.append(member)
            if info is not None:
                self._validate_session_directory(info, state.working_path)
                existing_model = next(
                    (item.model for item in state.sessions if item.id == info.id and item.model),
                    None,
                )
                bind_member_session(
                    state,
                    member.id,
                    Session(
                        id=info.id,
                        name=info.name,
                        provider=info.provider,
                        runtime=info.runtime,
                        model=info.model or existing_model,
                        presence=info.presence,
                        observed_at=now,
                    ),
                    activity=self.activity(info),
                    observed_at=now,
                )
            save_room_state(repos, state, original)
            return ChangedMember(
                **member.model_dump(), metadata=build_metadata(repos, room_id, state.channel_id)
            )

    def bind(self, room_id: str, member_id: str, request: BindMember) -> ChangedMember:
        session_id = canonical_session_id(request.session_id)
        with self.guard.session(session_id):
            return self._bind(room_id, member_id, request)

    def _bind(self, room_id: str, member_id: str, request: BindMember) -> ChangedMember:
        with self.scope.read() as repos:
            state = load_room_state(repos, room_id, self.channel_id, active_only=True)
            validate_member_bindable(state, member_id)
            working_path = repos.channels.working_path(
                state.room.id, state.channel_id, workspace_path=state.room.workspace_path
            )
        info = self._binding_info(request.session_id, runtime=request.runtime)
        with self.scope.write() as repos:
            state = load_room_state(repos, room_id, self.channel_id, active_only=True)
            if normalize_workspace_identity(state.working_path) != normalize_workspace_identity(
                working_path
            ):
                raise RoomConflictError("频道工作目录已变化", code="session_directory_mismatch")
            original = deepcopy(state)
            self._validate_session_directory(info, state.working_path)
            now = datetime.now(UTC)
            existing_model = next(
                (item.model for item in state.sessions if item.id == info.id and item.model),
                None,
            )
            target = bind_member_session(
                state,
                member_id,
                Session(
                    id=info.id,
                    name=info.name,
                    provider=info.provider,
                    runtime=info.runtime,
                    model=info.model or existing_model,
                    presence=info.presence,
                    observed_at=now,
                ),
                activity=self.activity(info),
                observed_at=now,
            )
            save_room_state(repos, state, original)
            return ChangedMember(
                **target.model_dump(), metadata=build_metadata(repos, room_id, state.channel_id)
            )

    def _binding_info(self, session_id: str, *, runtime: AgentRuntime | None = None) -> SessionInfo:
        info = self._metadata(lambda: self.driver.inspect(session_id, runtime=runtime))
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
            state = load_room_state(repos, room_id, self.channel_id, active_only=True)
            original = deepcopy(state)
            target = unbind_member_session(state, member_id, at=datetime.now(UTC))
            save_room_state(repos, state, original)
            return ChangedMember(
                **target.model_dump(), metadata=build_metadata(repos, room_id, state.channel_id)
            )

    def close_session(self, session_id: str) -> ClosedSession:
        session_id = canonical_session_id(session_id)
        with self.guard.session(session_id):
            bindings = self.session_bindings(session_id)
            if bindings:
                raise SessionBoundElsewhereError(
                    "该会话仍有绑定，请先解绑或删除相关成员再关闭",
                    session_id=session_id,
                    bindings=bindings,
                )
            return self.driver.close_session(session_id)

    def rename_session(self, session_id: str, name: str) -> SessionSnapshot:
        session_id = canonical_session_id(session_id)
        normalized = normalize_session_name(name, self._session_name_max_length)
        with self.guard.session(session_id):
            info = self.driver.rename_session(session_id, normalized)
            with self.scope.write() as repos:
                updated_rooms = set(repos.members.update_session_name(session_id, info.name))
                if updated_rooms:
                    channels = {
                        (room_id, channel_id)
                        for room_id, channel_id, _, _, bound_id in self._active_bindings(repos)
                        if room_id in updated_rooms and bound_id == session_id
                    }
                    for room_id, channel_id in sorted(channels):
                        repos.events.append(room_id, channel_id, "session", session_id)
            return self._session_snapshot(info)

    @staticmethod
    def _active_bindings(repos: Repositories) -> list[tuple[str, str, str, str, str]]:
        active_rooms = {room.id for room in repos.rooms.rooms()}
        active_channels = repos.channels.active_channel_ids(list(active_rooms))
        return [
            row
            for row in repos.members.all_active_bindings()
            if row[0] in active_rooms and (row[0], row[1]) in active_channels
        ]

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

    def session_status(
        self, session_id: str, *, runtime: AgentRuntime | None = None
    ) -> SessionSnapshot:
        session_id = canonical_session_id(session_id)
        info = self._metadata(lambda: self.driver.find_session(session_id, runtime=runtime))
        if info is None:
            raise RoomNotFoundError("会话不存在或无法查询", code="session_not_found")
        return self._session_snapshot(info)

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

    def _record_presence_result(
        self,
        session_id: str,
        outcome: SessionInfo | Exception,
        logger: logging.Logger,
    ) -> SessionInfo | None:
        if isinstance(outcome, SessionInfo) and outcome.id != session_id:
            outcome = SessionUnavailableError(
                "Codex 返回的会话身份不匹配", code="session_identity_mismatch"
            )
        if isinstance(outcome, Exception):
            if session_id not in self.unavailable_presence_sessions:
                logger.warning(
                    "Member presence unavailable session=%s reason=%s",
                    session_id,
                    outcome,
                )
                self.unavailable_presence_sessions.add(session_id)
            return None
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
            for room_id, channel_id, member_id, _name, bound_session_id in self._active_bindings(
                repos
            ):
                if bound_session_id == session_id:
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
                        refresh_cutoff=cutoff,
                        activity_source=activity_source,
                    )
                    if member_changed:
                        repos.events.append(room_id, channel_id, "member", member_id)
                    if session_changed:
                        record_session_change(repos, room_id, session_id)

    def refresh_presence(
        self, logger: logging.Logger, cancelled: Callable[[], bool], *, full: bool = True
    ) -> None:
        with self.scope.read() as repos:
            bindings = [
                (room_id, channel_id, session_id)
                for room_id, channel_id, _member_id, _name, session_id in self._active_bindings(
                    repos
                )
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
            service = MemberService(
                self.scope,
                self.guard,
                self.driver,
                channel_id=channel_id,
                observation_checkpoint=self._observation_checkpoint,
            )
            service.record_observations(
                room_id,
                sessions,
                observed_at,
                missing_sessions=missing_sessions,
                inspected_ids=inspected_ids,
            )
