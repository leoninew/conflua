from dataclasses import replace
from unittest.mock import MagicMock, Mock, call

import pytest

from conflua.application.dto.members import ClosedSession, SessionInfo
from conflua.application.dto.rooms import CreateRoom, UpdateRoom
from conflua.application.errors.members import SessionUnavailableError
from conflua.application.members.sessions import SessionDriver
from conflua.application.rooms.service import RoomService
from conflua.domain.identifiers import is_tsid
from conflua.domain.rooms.errors import RoomConflictError, RoomInputError, RoomNotFoundError
from conflua.domain.rooms.models import RoomState


def test_room_creation_persists_business_initialization_without_database_defaults(
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
) -> None:
    room = RoomService(room_scope, operation_guard).create_room(
        CreateRoom(name="Another", workspace_path="D:/another")
    )
    (persisted_room,) = repositories.rooms.insert.call_args.args
    (persisted_channel,) = repositories.channels.insert.call_args.args
    save_room_id, save_channel_id, saved_members, original_members = (
        repositories.members.save_members.call_args.args
    )
    assert persisted_room == room and room.workspace_path == "D:/another"
    assert room.raw_workspace_path == "D:/another"
    assert is_tsid(room.id) and is_tsid(persisted_channel.id)
    assert save_room_id == room.id and save_channel_id == persisted_channel.id
    assert saved_members[0].kind == "human" and is_tsid(saved_members[0].id)
    assert original_members == []
    repositories.rooms.insert.assert_called_once_with(room)
    room_scope.write.return_value.__exit__.assert_called_once_with(None, None, None)


@pytest.mark.parametrize(
    ("raw_path", "normalized_path"),
    [
        ("  D:\\Work\\temp\\..\\Project\\  ", "D:/Work/Project"),
        (" /Work/./temp/../Project/ ", "/Work/Project"),
    ],
)
def test_room_creation_preserves_input_and_uses_normalized_working_path(
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    raw_path: str,
    normalized_path: str,
) -> None:
    room = RoomService(room_scope, operation_guard).create_room(
        CreateRoom(name="Project", workspace_path=raw_path)
    )
    (persisted_room,) = repositories.rooms.insert.call_args.args
    (persisted_channel,) = repositories.channels.insert.call_args.args
    assert room.raw_workspace_path == raw_path
    assert room.workspace_path == persisted_channel.working_path == normalized_path
    assert persisted_room == room
    repositories.rooms.workspace_paths.assert_called_once_with()
    repositories.channels.worktree_paths.assert_called_once_with()


def test_room_edit_updates_both_paths_and_excludes_its_own_identity(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
) -> None:
    raw_path = "  D:\\Other\\temp\\..\\Project\\  "
    result = RoomService(room_scope, operation_guard).update_room(
        room_state.room.id, UpdateRoom(name="Updated", workspace_path=raw_path)
    )
    (updated,) = repositories.rooms.update.call_args.args
    assert result.raw_workspace_path == raw_path
    assert result.workspace_path == "D:/Other/Project"
    assert updated == result
    repositories.rooms.workspace_paths.assert_called_once_with(exclude_room_id=room_state.room.id)


def test_room_name_only_edit_preserves_both_paths(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
) -> None:
    original = room_state.room.model_copy(deep=True)
    result = RoomService(room_scope, operation_guard).update_room(
        room_state.room.id, UpdateRoom(name="Updated")
    )
    assert result.raw_workspace_path == original.raw_workspace_path
    assert result.workspace_path == original.workspace_path
    repositories.rooms.workspace_paths.assert_not_called()


@pytest.mark.parametrize("path", ["relative", "D:relative", "   "])
def test_invalid_room_path_edit_does_not_mutate_resources(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    path: str,
) -> None:
    original = room_state.room.model_copy(deep=True)
    with pytest.raises(RoomInputError):
        RoomService(room_scope, operation_guard).update_room(
            room_state.room.id, UpdateRoom(name="Changed", workspace_path=path)
        )
    assert room_state.room == original
    repositories.rooms.update.assert_not_called()


def test_conflicting_room_path_edit_does_not_mutate_resources(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
) -> None:
    original = room_state.room.model_copy(deep=True)
    repositories.rooms.workspace_paths.return_value = ["D:/other"]
    with pytest.raises(RoomConflictError):
        RoomService(room_scope, operation_guard).update_room(
            room_state.room.id, UpdateRoom(name="Changed", workspace_path="D:/other")
        )
    assert room_state.room == original
    repositories.rooms.update.assert_not_called()


def test_workspace_path_conflict_uses_normalized_identity_without_writing(
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
) -> None:
    repositories.rooms.workspace_paths.return_value = ["D:/PROJECT"]
    with pytest.raises(RoomConflictError, match="该路径已有聊天室"):
        RoomService(room_scope, operation_guard).create_room(
            CreateRoom(name="Duplicate", workspace_path="D:\\PROJECT\\")
        )
    repositories.rooms.workspace_paths.assert_called_once_with()
    repositories.rooms.insert.assert_not_called()
    repositories.members.save_members.assert_not_called()


def test_room_delete_closes_only_unreferenced_active_channel_sessions_after_commit(
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
) -> None:
    room_id = "conflua"
    exclusive = "00000000-0000-4000-8000-000000000001"
    shared = "00000000-0000-4000-8000-000000000002"
    archived = "00000000-0000-4000-8000-000000000003"
    other_exclusive = "00000000-0000-4000-8000-000000000004"
    other_room = repositories.rooms.room.return_value.model_copy(update={"id": "other-room"})
    repositories.rooms.rooms.return_value.append(other_room)
    repositories.channels.active_channel_ids.return_value = {
        (room_id, "channel-default"),
        (room_id, "channel-active"),
        (other_room.id, "channel-other"),
    }
    repositories.members.active_bindings_in_room.side_effect = None
    repositories.members.active_bindings_in_room.return_value = [
        (exclusive, "channel-default", "first"),
        (shared, "channel-default", "second"),
        (exclusive, "channel-active", "third"),
        (archived, "channel-archived", "fourth"),
        (other_exclusive, "channel-active", "fifth"),
    ]
    repositories.members.all_active_bindings.side_effect = None
    repositories.members.all_active_bindings.return_value = [
        (other_room.id, "channel-other", "sixth", "Shared", shared),
        (other_room.id, "channel-archived", "seventh", "Archived", exclusive),
    ]
    driver = Mock(spec=SessionDriver)

    def close_session(session_id: str) -> ClosedSession:
        room_scope.write.return_value.__exit__.assert_called_once_with(None, None, None)
        operation_guard.room.return_value.__exit__.assert_called_once_with(None, None, None)
        return ClosedSession(session_id=session_id, status="closed")

    driver.close_session.side_effect = close_session

    RoomService(room_scope, operation_guard).delete_room(room_id, driver=driver)

    assert driver.close_session.call_args_list == [call(exclusive), call(other_exclusive)]
    repositories.members.active_bindings_in_room.assert_called_once_with(room_id)
    (_, deleted_at) = repositories.rooms.mark_deleted.call_args.args
    repositories.channels.mark_room_deleted.assert_called_once_with(room_id, deleted_at)
    repositories.members.mark_agents_deleted.assert_called_once_with(room_id, deleted_at=deleted_at)
    repositories.deliveries.soft_delete_pending.assert_called_once_with(
        room_id, channel_id=None, deleted_at=deleted_at
    )


@pytest.mark.parametrize("close_session", [False, True])
def test_room_delete_skips_session_discovery_when_closure_is_disabled_or_has_no_driver(
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    close_session: bool,
) -> None:
    driver = Mock(spec=SessionDriver)
    RoomService(room_scope, operation_guard).delete_room(
        "conflua", close_session=close_session, driver=None if close_session else driver
    )

    repositories.rooms.mark_deleted.assert_called_once()
    repositories.members.active_bindings_in_room.assert_not_called()
    assert driver.mock_calls == []


def test_room_delete_rejects_in_progress_delivery_before_mutating_or_closing_sessions(
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
) -> None:
    driver = Mock(spec=SessionDriver)
    repositories.deliveries.has_submitting.return_value = True
    with pytest.raises(RoomConflictError) as caught:
        RoomService(room_scope, operation_guard).delete_room("conflua", driver=driver)

    assert caught.value.code == "channel_operation_busy"
    repositories.rooms.mark_deleted.assert_not_called()
    assert driver.mock_calls == []


@pytest.mark.parametrize("status", ["unavailable", "error", "archived", "missing"])
def test_room_clear_soft_deletes_only_unreachable_members_after_fresh_discovery(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    status: str,
) -> None:
    driver = Mock(spec=SessionDriver)
    target = room_state.members[1]
    room_state.members[2].presence = "unknown"
    room_state.members[3].presence = "busy"
    repositories.messages.mark_deleted_by_channel.return_value = 5

    def discover() -> list[SessionInfo]:
        room_scope.read.return_value.__exit__.assert_called_once()
        room_scope.write.assert_not_called()
        sessions = [
            SessionInfo(
                id=member.session_id,
                provider="codex",
                name=member.name,
                status="active",
            )
            for member in room_state.members
            if member.session_id is not None
        ]
        if status == "missing":
            return sessions[1:]
        if status in {"unavailable", "error"}:
            sessions[0] = replace(
                sessions[0], status="error" if status == "error" else "unavailable"
            )
        elif status == "archived":
            sessions[0] = replace(sessions[0], archived=True)
        return sessions

    driver.connected_sessions.side_effect = lambda session_ids: discover()

    result = RoomService(room_scope, operation_guard).clear_room(room_state.room.id, driver)

    driver.connected_sessions.assert_called_once_with(
        frozenset(member.session_id for member in room_state.members if member.session_id)
    )
    driver.list_sessions.assert_not_called()

    assert result.removed_messages == 5 and result.removed_members == 1
    assert target.deleted_at is not None
    assert all(member.deleted_at is None for member in room_state.members if member.id != target.id)
    assert room_state.members[0].kind == "human"
    _, _, saved_members, original_members = repositories.members.save_members.call_args.args
    assert [member.id for member in saved_members] == [member.id for member in room_state.members]
    assert target in saved_members and original_members[1].deleted_at is None
    repositories.messages.mark_deleted_by_channel.assert_called_once_with(
        room_state.room.id, room_state.channel_id, target.deleted_at
    )
    repositories.rooms.mark_deleted.assert_not_called()


def test_room_clear_does_not_write_when_session_discovery_fails(
    room_scope: MagicMock, repositories: Mock, operation_guard: MagicMock
) -> None:
    driver = Mock(spec=SessionDriver)
    driver.connected_sessions.side_effect = TimeoutError("private diagnostic")

    with pytest.raises(SessionUnavailableError, match="无法核验成员连接状态"):
        RoomService(room_scope, operation_guard).clear_room("conflua", driver)

    room_scope.write.assert_not_called()
    repositories.messages.mark_deleted_by_channel.assert_not_called()
    repositories.members.save_members.assert_not_called()


def test_room_clear_does_not_need_codex_when_only_the_fixed_user_remains(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
) -> None:
    room_state.members = room_state.members[:1]
    driver = Mock(spec=SessionDriver)
    repositories.messages.mark_deleted_by_channel.return_value = 0

    result = RoomService(room_scope, operation_guard).clear_room(room_state.room.id, driver)

    assert result.removed_messages == result.removed_members == 0
    driver.list_sessions.assert_not_called()
    assert room_state.members[0].deleted_at is None


def test_room_clear_checks_room_existence_before_contacting_codex(
    room_scope: MagicMock, repositories: Mock, operation_guard: MagicMock
) -> None:
    repositories.rooms.room.side_effect = RoomNotFoundError("聊天室不存在")
    driver = Mock(spec=SessionDriver)

    with pytest.raises(RoomNotFoundError):
        RoomService(room_scope, operation_guard).clear_room("missing", driver)

    driver.list_sessions.assert_not_called()
    room_scope.write.assert_not_called()


def test_room_service_create_and_update_inject_repository_key(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
) -> None:
    resolver = Mock()
    resolver.resolve.side_effect = lambda path: (
        "github.com/preflite/conflua" if path == "D:/Work/conflua" else "github.com/preflite/other"
    )
    service = RoomService(room_scope, operation_guard, repository_resolver=resolver)

    created = service.create_room(CreateRoom(name="Conflua", workspace_path="D:/Work/conflua"))
    assert created.repository_key == "github.com/preflite/conflua"
    assert created.created_at is not None
    dumped_created = created.model_dump(by_alias=True)
    assert dumped_created["repositoryKey"] == "github.com/preflite/conflua"
    assert dumped_created["createdAt"] == created.created_at

    updated = service.update_room(
        room_state.room.id,
        UpdateRoom(name="Other", workspace_path="D:/Work/other"),
    )
    assert updated.repository_key == "github.com/preflite/other"
    assert updated.model_dump(by_alias=True)["repositoryKey"] == "github.com/preflite/other"
