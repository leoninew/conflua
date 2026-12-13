from datetime import UTC, datetime
from unittest.mock import MagicMock, Mock

import pytest

from conflua.application.dto.members import SessionInfo
from conflua.application.dto.session_models import SessionModelCatalog, UpdateSessionModel
from conflua.application.errors.members import (
    MemberResumeConflictError,
    MemberResumeUnavailableError,
    SessionResumeRejectedError,
)
from conflua.application.members.service import MemberService
from conflua.application.members.sessions import SessionDriver
from conflua.domain.rooms.errors import RoomConflictError, RoomNotFoundError
from conflua.domain.rooms.models import RoomState


def test_resume_uses_session_guard_outside_tx_and_syncs_all_active_channel_bindings(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
) -> None:
    driver = Mock(spec=SessionDriver)
    resumed_info = SessionInfo(
        id="frontend-worker-session",
        provider="antigravity",
        runtime="antigravity",
        name="Frontend Session",
        status="idle",
        model="gemini-4-neon",
        cwd=room_state.working_path,
    )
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

    def resume_session(session_id: str, *, cwd: str | None = None) -> SessionInfo:
        room_scope.read.return_value.__exit__.assert_called_once()
        room_scope.write.assert_not_called()
        operation_guard.session.assert_called_once_with("frontend-worker-session")
        assert session_id == "frontend-worker-session"
        assert cwd == room_state.working_path
        return resumed_info

    driver.resume_session.side_effect = resume_session

    result = MemberService(room_scope, operation_guard, driver).resume(
        room_state.room.id, "frontend-worker"
    )

    assert result.id == "frontend-worker"
    assert result.metadata.room.id == room_state.room.id
    assert room_scope.write.call_count == 1
    assert repositories.members.save_observation.call_count == 2
    saved_targets = [
        (call.args[1], call.args[2], call.args[4], call.kwargs["session_model"])
        for call in repositories.members.save_observation.call_args_list
    ]
    assert saved_targets == [
        ("channel-default", "frontend-worker", "available", "gemini-4-neon"),
        ("channel-second", "frontend-worker-copy", "available", "gemini-4-neon"),
    ]
    assert repositories.events.append.call_count == 4
    for channel_id in ("channel-default", "channel-second"):
        repositories.events.append.assert_any_call(
            room_state.room.id, channel_id, "session", "frontend-worker-session"
        )


@pytest.mark.parametrize("target", ["absent", "deleted", "human", "unbound"])
def test_invalid_resume_targets_never_reach_driver(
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
        room_state.members[2].deleted_at = datetime.now(UTC)
    elif target == "human":
        member_id = "user"
    else:
        room_state.members[2].session_id = None
    error = RoomNotFoundError if target in {"absent", "deleted"} else RoomConflictError
    with pytest.raises(error):
        MemberService(room_scope, operation_guard, driver).resume(room_state.room.id, member_id)
    driver.resume_session.assert_not_called()


def test_resume_maps_rejection_and_detects_changed_binding(
    room_state: RoomState,
    room_scope: MagicMock,
    operation_guard: MagicMock,
) -> None:
    driver = Mock(spec=SessionDriver)
    driver.resume_session.side_effect = SessionResumeRejectedError(
        "会话不存在", code="session_not_found"
    )
    with pytest.raises(RoomConflictError) as caught:
        MemberService(room_scope, operation_guard, driver).resume(
            room_state.room.id, "frontend-worker"
        )
    assert caught.value.code == "session_not_found"

    def rebind_during_rpc(session_id: str, *, cwd: str | None = None) -> SessionInfo:
        del session_id, cwd
        room_state.members[2].session_id = "other-session"
        return SessionInfo(
            id="frontend-worker-session",
            provider="codex",
            name="Frontend",
            status="idle",
            cwd=room_state.working_path,
        )

    driver.resume_session.side_effect = rebind_during_rpc
    with pytest.raises(RoomConflictError) as changed:
        MemberService(room_scope, operation_guard, driver).resume(
            room_state.room.id, "frontend-worker"
        )
    assert changed.value.code == "session_binding_changed"


def test_claude_resume_failure_reports_claude_runtime(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
) -> None:
    driver = Mock(spec=SessionDriver)
    repositories.members.session_runtime.return_value = "claude"
    driver.resume_session.side_effect = SessionResumeRejectedError(
        "Claude 会话不存在", code="session_not_found"
    )
    service = MemberService(room_scope, operation_guard, driver)

    with pytest.raises(MemberResumeConflictError) as rejected:
        service.resume(room_state.room.id, "frontend-worker")
    assert rejected.value.runtime == "claude"
    assert rejected.value.code == "session_not_found"

    driver.resume_session.side_effect = RuntimeError("unexpected claude cli crash")
    with pytest.raises(MemberResumeUnavailableError) as unavailable:
        service.resume(room_state.room.id, "frontend-worker")
    assert unavailable.value.runtime == "claude"
    assert unavailable.value.code == "session_resume_unknown"


def test_session_id_comparisons_normalize_uuid_casing(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
) -> None:
    import logging

    canonical_id = "11111111-1111-4111-8111-111111111111"
    upper_id = canonical_id.upper()
    room_state.members[2].session_id = canonical_id
    driver = Mock(spec=SessionDriver)
    expected = SessionModelCatalog(
        session_id=canonical_id, provider="claude", current_model="sonnet", models=[]
    )
    driver.update_model.return_value = expected
    repositories.members.update_session_model.return_value = True

    service = MemberService(room_scope, operation_guard, driver)
    result = service.update_model(
        room_state.room.id,
        "frontend-worker",
        UpdateSessionModel(session_id=upper_id, model="sonnet"),
    )
    assert result == expected
    driver.update_model.assert_called_once()

    # refresh_session_presence matches uppercase stored binding against canonical session_id
    repositories.channels.active_channel_ids.return_value = {
        (room_state.room.id, "channel-default")
    }
    repositories.members.all_active_bindings.side_effect = None
    repositories.members.all_active_bindings.return_value = [
        (room_state.room.id, "channel-default", "frontend-worker", "frontend-worker", upper_id)
    ]
    repositories.members.save_observation.return_value = (True, False)
    driver.inspect.return_value = SessionInfo(
        id=canonical_id,
        provider="claude",
        runtime="claude",
        name="Claude Session",
        status="idle",
        cwd=room_state.working_path,
    )
    service.refresh_session_presence(canonical_id, logging.getLogger("test"))
    repositories.members.save_observation.assert_called_once()
    assert repositories.members.save_observation.call_args.args[3] == upper_id
