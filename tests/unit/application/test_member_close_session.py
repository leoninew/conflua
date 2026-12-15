from datetime import UTC, datetime
from unittest.mock import MagicMock, Mock

import pytest

from conflua.application.dto.members import ClosedSession
from conflua.application.errors.members import SessionCloseRejectedError
from conflua.application.members.service import MemberService
from conflua.application.members.sessions import SessionDriver
from conflua.domain.rooms.errors import RoomConflictError, RoomNotFoundError
from conflua.domain.rooms.models import RoomState


def test_close_member_session_guards_outside_tx_and_syncs_all_active_bindings(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
) -> None:
    driver = Mock(spec=SessionDriver)
    repositories.members.session_runtime.return_value = "claude"
    repositories.channels.active_channel_ids.return_value = {
        (room_state.room.id, "channel-default"),
        (room_state.room.id, "channel-second"),
    }
    repositories.members.all_active_bindings.side_effect = None
    repositories.members.all_active_bindings.return_value = [
        (
            room_state.room.id,
            "channel-default",
            "frontend-worker",
            "frontend-worker",
            "frontend-worker-session",
        ),
        (
            room_state.room.id,
            "channel-second",
            "frontend-worker-copy",
            "frontend-worker-copy",
            "frontend-worker-session",
        ),
    ]
    repositories.members.active_bindings_in_room.side_effect = None
    bindings = repositories.members.all_active_bindings.return_value
    repositories.members.active_bindings_in_room.return_value = [
        (session_id, channel_id, member_id) for _, channel_id, member_id, _, session_id in bindings
    ]
    repositories.members.save_observation.side_effect = [(True, True), (True, False)]

    def close_session(session_id: str) -> ClosedSession:
        room_scope.read.return_value.__exit__.assert_called_once()
        room_scope.write.assert_not_called()
        operation_guard.session.assert_called_once_with("frontend-worker-session")
        assert session_id == "frontend-worker-session"
        return ClosedSession(session_id=session_id, status="closed")

    driver.close_session.side_effect = close_session

    result = MemberService(room_scope, operation_guard, driver).close_member_session(
        room_state.room.id, "frontend-worker"
    )

    assert result.id == "frontend-worker"
    assert result.metadata.room.id == room_state.room.id
    assert room_scope.write.call_count == 1
    assert repositories.members.save_observation.call_count == 2
    saved_targets = [
        (
            call.args[1],
            call.args[2],
            call.args[4],
            call.args[7],
            call.kwargs["session_model"],
            call.kwargs["activity_source"],
        )
        for call in repositories.members.save_observation.call_args_list
    ]
    assert saved_targets == [
        ("channel-default", "frontend-worker", "offline", None, None, "claude"),
        ("channel-second", "frontend-worker-copy", "offline", None, None, "claude"),
    ]


def test_close_member_session_rejects_busy_member(
    room_state: RoomState,
    room_scope: MagicMock,
    operation_guard: MagicMock,
) -> None:
    driver = Mock(spec=SessionDriver)
    room_state.members[2].presence = "busy"

    with pytest.raises(RoomConflictError) as exc_info:
        MemberService(room_scope, operation_guard, driver).close_member_session(
            room_state.room.id, "frontend-worker"
        )

    assert exc_info.value.code == "member_busy"
    driver.close_session.assert_not_called()


@pytest.mark.parametrize("target", ["absent", "deleted", "human", "unbound"])
def test_invalid_close_member_session_targets_never_reach_driver(
    room_state: RoomState,
    room_scope: MagicMock,
    operation_guard: MagicMock,
    target: str,
) -> None:
    driver = Mock(spec=SessionDriver)
    member_id = "frontend-worker"
    expected_error: type[Exception] = RoomConflictError
    if target == "absent":
        member_id = "absent"
        expected_error = RoomNotFoundError
    elif target == "deleted":
        room_state.members[2].deleted_at = datetime.now(UTC)
        expected_error = RoomNotFoundError
    elif target == "human":
        member_id = "user"
    elif target == "unbound":
        room_state.members[2].session_id = None

    with pytest.raises(expected_error):
        MemberService(room_scope, operation_guard, driver).close_member_session(
            room_state.room.id, member_id
        )

    driver.close_session.assert_not_called()


def test_close_member_session_propagates_driver_rejection_without_writing_offline(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
) -> None:
    driver = Mock(spec=SessionDriver)
    driver.close_session.side_effect = SessionCloseRejectedError(
        "Codex 会话尚未持久化且无法归档，无需关闭",
        session_id="frontend-worker-session",
        code="session_not_found",
    )

    with pytest.raises(SessionCloseRejectedError) as exc_info:
        MemberService(room_scope, operation_guard, driver).close_member_session(
            room_state.room.id, "frontend-worker"
        )

    assert exc_info.value.code == "session_not_found"
    room_scope.write.assert_not_called()
    repositories.members.save_observation.assert_not_called()
