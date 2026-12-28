from copy import deepcopy
from datetime import UTC, datetime

from conflua.application.dto.rooms import (
    ClearedRoom,
    CreateRoom,
    UpdateRoom,
)
from conflua.application.errors.members import (
    RoomDeletionPartialError,
    SessionUnavailableError,
)
from conflua.application.members.service import MemberService
from conflua.application.members.sessions import SessionDriver
from conflua.application.persistence import (
    Repositories,
    attach_metadata_repository_key,
    attach_repository_key,
    build_metadata,
    load_room_state,
    lock_room_session_channels,
    resolve_active_channel,
    save_room_state,
)
from conflua.application.rooms.ports import RepositoryKeyResolver
from conflua.application.transactions import OperationGuard, RepositoryScope
from conflua.domain.identifiers import new_tsid
from conflua.domain.rooms.errors import RoomConflictError
from conflua.domain.rooms.members import active_session_bindings, retire_member
from conflua.domain.rooms.models import Channel, Room, RoomState
from conflua.domain.rooms.resources import new_room_state
from conflua.domain.rooms.rules import (
    ensure_workspace_available,
    normalize_workspace_identity,
    normalize_workspace_path,
)


class RoomService:
    def __init__(
        self,
        scope: RepositoryScope[Repositories],
        guard: OperationGuard,
        *,
        channel_id: str | None = None,
        repository_resolver: RepositoryKeyResolver | None = None,
    ) -> None:
        self.scope = scope
        self.guard = guard
        self.channel_id = channel_id
        self._repository_resolver = repository_resolver

    def create_room(self, request: CreateRoom) -> Room:
        workspace_path = normalize_workspace_path(request.workspace_path)
        repository_key = (
            self._repository_resolver.resolve(workspace_path)
            if self._repository_resolver is not None
            else None
        )
        with self.scope.write() as repos:
            repos.rooms.lock_workspace(normalize_workspace_identity(workspace_path))
            existing_paths = [
                *repos.rooms.workspace_paths(),
                *repos.channels.worktree_paths(),
            ]
            ensure_workspace_available(workspace_path, existing_paths)
            room = Room(
                id=new_tsid(),
                name=request.name,
                workspace_path=workspace_path,
                raw_workspace_path=request.workspace_path,
                description="",
                created_at=datetime.now(UTC),
                repository_key=repository_key,
            )
            state = new_room_state(
                room,
                channel_id=new_tsid(),
                working_path=room.workspace_path,
            )
            default_channel = Channel(
                id=state.channel_id,
                room_id=room.id,
                name="默认",
                description="",
                working_path=room.workspace_path,
                is_default=True,
                workspace_kind="existing",
            )
            repos.rooms.insert(room)
            repos.channels.insert(default_channel)
            repos.events.append(room.id, state.channel_id, "room", room.id)
            empty = RoomState(
                room=room,
                channel_id=state.channel_id,
                working_path=state.working_path,
                members=[],
            )
            save_room_state(repos, state, empty)
            return room.model_copy(deep=True)

    def delete_room(
        self,
        room_id: str,
        *,
        close_session: bool = True,
        driver: SessionDriver | None = None,
    ) -> None:
        session_ids: list[str] = []
        with self.guard.room(room_id), self.scope.write() as repos:
            repos.rooms.lock(room_id)
            repos.rooms.room(room_id)
            repos.channels.lock_room_channels(room_id)
            if repos.deliveries.has_submitting(room_id):
                raise RoomConflictError("聊天室操作正在进行", code="channel_operation_busy")
            if close_session and driver is not None:
                active_channels = repos.channels.active_channel_ids([room_id])
                session_ids = list(
                    dict.fromkeys(
                        session_id
                        for session_id, channel_id, _ in repos.members.active_bindings_in_room(
                            room_id
                        )
                        if (room_id, channel_id) in active_channels
                    )
                )
            now = datetime.now(UTC)
            repos.rooms.mark_deleted(room_id, now)
            repos.channels.mark_room_deleted(room_id, now)
            repos.members.mark_agents_deleted(room_id, deleted_at=now)
            repos.deliveries.soft_delete_pending(room_id, channel_id=None, deleted_at=now)
        if session_ids and driver is not None:
            failures = MemberService(self.scope, self.guard, driver).close_unreferenced_sessions(
                room_id, session_ids
            )
            if failures:
                raise RoomDeletionPartialError(room_id, failures)

    def clear_room(self, room_id: str, driver: SessionDriver) -> ClearedRoom:
        with self.scope.read() as repos:
            room, channel = resolve_active_channel(repos, room_id, self.channel_id)
            members = repos.members.list_members(room.id, channel.id)
            bindings = active_session_bindings(members)
        unavailable: set[str] = set()
        if bindings:
            try:
                sessions = driver.connected_sessions(
                    frozenset(session_id for session_id in bindings.values() if session_id)
                )
            except Exception as exc:
                raise SessionUnavailableError(
                    "无法核验成员连接状态，请刷新后重试", code="session_metadata_unavailable"
                ) from exc
            reachable = {info.id for info in sessions if info.usable}
            unavailable = {
                member_id
                for member_id, session_id in bindings.items()
                if session_id not in reachable
            }
        affected_session_ids = [
            bindings[member_id] for member_id in unavailable if bindings.get(member_id) is not None
        ]
        with self.scope.write() as repos:
            room = repos.rooms.room(room_id)
            target_id = (
                self.channel_id
                if self.channel_id is not None
                else repos.channels.default_channel_id(room_id)
            )
            lock_room_session_channels(
                repos, room.id, affected_session_ids, include_channel_ids=(target_id,)
            )
            state = load_room_state(repos, room.id, target_id, active_only=True)
            original = deepcopy(state)
            now = datetime.now(UTC)
            removed_members = 0
            for member in state.members:
                if member.id in unavailable and member.deleted_at is None:
                    retire_member(state, member.id, now)
                    removed_members += 1
            save_room_state(repos, state, original)
            removed_messages = repos.messages.mark_deleted_by_channel(
                room_id, state.channel_id, now
            )
            repos.deliveries.soft_delete_by_channel(room_id, state.channel_id, now)
            repos.events.append(room_id, state.channel_id, "clear", room_id)
            metadata = build_metadata(repos, room_id, state.channel_id)
        return ClearedRoom(
            removed_messages=removed_messages,
            removed_members=removed_members,
            metadata=attach_metadata_repository_key(metadata, self._repository_resolver),
        )

    def update_room(self, room_id: str, request: UpdateRoom) -> Room:
        with self.guard.room(room_id), self.scope.write() as repos:
            workspace_path: str | None = None
            if request.workspace_path is not None:
                workspace_path = normalize_workspace_path(request.workspace_path)
                repos.rooms.lock_workspace(normalize_workspace_identity(workspace_path))
            repos.rooms.lock(room_id)
            state = load_room_state(repos, room_id, self.channel_id, lock=True)
            original = deepcopy(state)
            if workspace_path is not None and request.workspace_path is not None:
                existing_paths = [
                    *repos.rooms.workspace_paths(exclude_room_id=room_id),
                    *repos.channels.worktree_paths(),
                ]
                ensure_workspace_available(workspace_path, existing_paths)
                state.room.raw_workspace_path = request.workspace_path
                state.room.workspace_path = workspace_path
            state.room.name = request.name
            save_room_state(repos, state, original)
            updated = state.room.model_copy(deep=True)
        return attach_repository_key(updated, self._repository_resolver)
