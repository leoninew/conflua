from datetime import UTC, datetime
from unittest.mock import MagicMock, Mock

import pytest

from conflua.application.dto.members import MemberInterruptResult
from conflua.application.errors.members import SessionInterruptRejectedError
from conflua.application.members.service import MemberService
from conflua.application.members.sessions import SessionDriver
from conflua.domain.rooms.errors import RoomConflictError, RoomNotFoundError
from conflua.domain.rooms.models import RoomState


def test_interrupt_uses_binding_and_releases_database_before_rpc(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
) -> None:
    driver = Mock(spec=SessionDriver)
    expected = MemberInterruptResult(status="interrupted", turn_id="original-turn")

    def interrupt(thread_id: str) -> MemberInterruptResult:
        room_scope.read.return_value.__exit__.assert_called_once()
        assert thread_id == "frontend-worker-session"
        return expected

    driver.interrupt.side_effect = interrupt
    assert (
        MemberService(room_scope, operation_guard, driver).interrupt(
            room_state.room.id, "frontend-worker"
        )
        == expected
    )
    room_scope.write.assert_not_called()
    repositories.members.save_members.assert_not_called()
    repositories.members.list_sessions.assert_not_called()
    repositories.members.list_members.assert_called_once_with(room_state.room.id, "channel-default")


@pytest.mark.parametrize("target", ["absent", "deleted", "human", "unbound"])
def test_invalid_interrupt_targets_never_reach_codex(
    room_state: RoomState,
    room_scope: MagicMock,
    operation_guard: MagicMock,
    target: str,
) -> None:
    driver = Mock(spec=SessionDriver)
    member_id = "frontend-worker"
    if target == "absent":
        member_id = "absent"
    elif target == "deleted":
        room_state.members[1].deleted_at = datetime.now(UTC)
        member_id = room_state.members[1].id
    elif target == "human":
        member_id = "user"
    else:
        room_state.members[2].session_id = None
    error = RoomNotFoundError if target in {"absent", "deleted"} else RoomConflictError
    with pytest.raises(error):
        MemberService(room_scope, operation_guard, driver).interrupt(room_state.room.id, member_id)
    driver.interrupt.assert_not_called()


def test_interrupt_rejection_uses_existing_conflict_contract(
    room_scope: MagicMock, operation_guard: MagicMock
) -> None:
    driver = Mock(spec=SessionDriver)
    driver.interrupt.side_effect = SessionInterruptRejectedError(
        "当前会话不支持打断", code="session_interrupt_unsupported"
    )
    with pytest.raises(RoomConflictError) as caught:
        MemberService(room_scope, operation_guard, driver).interrupt("conflua", "frontend-worker")
    assert caught.value.code == "session_interrupt_unsupported"
