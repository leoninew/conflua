from datetime import UTC, datetime
from unittest.mock import MagicMock, Mock

import pytest

from conflua.application.dto.session_models import SessionModelCatalog, UpdateSessionModel
from conflua.application.errors.members import SessionModelRejectedError
from conflua.application.members.service import MemberService
from conflua.application.members.sessions import SessionDriver
from conflua.domain.rooms.errors import RoomConflictError, RoomNotFoundError
from conflua.domain.rooms.models import RoomState


def test_model_calls_use_bound_session_outside_database_scope(
    repositories: Mock, room_scope: MagicMock, operation_guard: MagicMock
) -> None:
    driver = Mock(spec=SessionDriver)
    expected = SessionModelCatalog(
        session_id="frontend-worker-session", provider="provider", current_model="old", models=[]
    )
    updated = SessionModelCatalog(
        session_id="frontend-worker-session", provider="provider", current_model="new", models=[]
    )
    repositories.members.update_session_model.return_value = True

    def read(session_id: str) -> SessionModelCatalog:
        room_scope.read.return_value.__exit__.assert_called_once()
        room_scope.write.assert_not_called()
        assert session_id == "frontend-worker-session"
        return expected

    def update(session_id: str, request: UpdateSessionModel) -> SessionModelCatalog:
        assert room_scope.read.return_value.__exit__.call_count == 2
        assert room_scope.write.call_count == 1
        assert session_id == "frontend-worker-session"
        assert request == UpdateSessionModel(session_id="frontend-worker-session", model="new")
        return updated

    driver.model_catalog.side_effect = read
    service = MemberService(room_scope, operation_guard, driver)
    assert service.model_catalog("conflua", "frontend-worker") == expected
    assert room_scope.write.call_count == 1
    repositories.members.update_session_model.assert_called_once_with(
        "conflua", "frontend-worker-session", "old"
    )
    repositories.events.append.assert_called_once_with(
        "conflua", "channel-default", "session", "frontend-worker-session"
    )

    driver.update_model.side_effect = update
    request = UpdateSessionModel(session_id="frontend-worker-session", model="new")
    assert service.update_model("conflua", "frontend-worker", request) == updated
    driver.update_model.assert_called_once_with("frontend-worker-session", request)
    assert room_scope.write.call_count == 2
    assert repositories.members.update_session_model.call_args_list[-1].args == (
        "conflua",
        "frontend-worker-session",
        "new",
    )
    assert repositories.events.append.call_count == 2


@pytest.mark.parametrize("target", ["missing", "deleted", "human", "unbound", "rebound"])
def test_invalid_model_targets_never_write(
    room_state: RoomState,
    room_scope: MagicMock,
    operation_guard: MagicMock,
    target: str,
) -> None:
    driver = Mock(spec=SessionDriver)
    member_id = "frontend-worker"
    member = next(member for member in room_state.members if member.id == member_id)
    if target == "missing":
        member_id = "absent"
    elif target == "deleted":
        member.deleted_at = datetime.now(UTC)
    elif target == "human":
        member_id = "user"
    elif target == "unbound":
        member.session_id = None
    else:
        member.session_id = "rebound"
    error = RoomNotFoundError if target in {"missing", "deleted"} else RoomConflictError
    with pytest.raises(error):
        MemberService(room_scope, operation_guard, driver).update_model(
            "conflua",
            member_id,
            UpdateSessionModel(session_id="frontend-worker-session", model="new"),
        )
    driver.update_model.assert_not_called()


def test_rejection_maps_to_conflict(room_scope: MagicMock, operation_guard: MagicMock) -> None:
    driver = Mock(spec=SessionDriver)
    driver.model_catalog.side_effect = SessionModelRejectedError(
        "safe", code="session_model_target_unavailable"
    )
    with pytest.raises(RoomConflictError) as caught:
        MemberService(room_scope, operation_guard, driver).model_catalog(
            "conflua", "frontend-worker"
        )
    assert caught.value.code == "session_model_target_unavailable"
