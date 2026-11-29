from unittest.mock import MagicMock, Mock

import pytest
from pydantic import ValidationError

from conflua.application.dto.members import BindMember, CreateMember, SessionInfo, UpdateMember
from conflua.application.errors.members import (
    MemberUpdatePartialError,
    SessionRenameRejectedError,
    SessionRenameUnsupportedError,
)
from conflua.application.members.service import MemberService
from conflua.application.members.sessions import SessionDriver
from conflua.domain.rooms.errors import RoomInputError
from conflua.domain.rooms.models import RoomState

SESSION_ID = "00000000-0000-4000-8000-000000000001"


@pytest.mark.parametrize("request_type", [CreateMember, UpdateMember])
@pytest.mark.parametrize("name", ["a b", "a\nb", "a\u3000b", " ", "长" * 81])
def test_member_requests_reject_internal_whitespace_and_invalid_length(
    request_type: type[CreateMember] | type[UpdateMember], name: str
) -> None:
    with pytest.raises(ValidationError):
        request_type(name=name)


def test_member_requests_trim_outer_whitespace_before_counting_unicode() -> None:
    name = "🧪" * 80
    assert CreateMember(name=f"  {name}\t").name == name
    assert UpdateMember(name="\t成员 ").name == "成员"


@pytest.fixture
def bound_member(
    room_state: RoomState, room_scope: MagicMock, operation_guard: MagicMock
) -> tuple[MemberService, Mock, str]:
    driver = Mock(spec=SessionDriver)
    driver.inspect.return_value = SessionInfo(
        SESSION_ID, "codex", "原名", "idle", cwd=room_state.working_path
    )
    service = MemberService(room_scope, operation_guard, driver, session_name_max_length=6)
    member = service.create_member(room_state.room.id, CreateMember(name="Worker"))
    service.bind(room_state.room.id, member.id, BindMember(session_id=SESSION_ID))
    room_scope.reset_mock()
    return service, driver, member.id


def test_combined_update_commits_member_before_rpc_and_refreshes_session_metadata(
    bound_member: tuple[MemberService, Mock, str],
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
) -> None:
    service, driver, member_id = bound_member

    def rename(session_id: str, name: str) -> SessionInfo:
        room_scope.write.return_value.__exit__.assert_called_once()
        member = next(member for member in room_state.members if member.id == member_id)
        assert member.name == "新成员"
        return SessionInfo(session_id, "codex", name, "idle")

    def update_cache(session_id: str, name: str) -> list[str]:
        next(session for session in room_state.sessions if session.id == session_id).name = name
        return [room_state.room.id]

    driver.rename_session.side_effect = rename
    repositories.members.update_session_name.side_effect = update_cache

    changed = service.update_member(
        room_state.room.id, member_id, UpdateMember(name="新成员", session_name=" 新名称 ")
    )

    assert changed.name == "新成员"
    cached = next(session for session in changed.metadata.sessions if session.id == SESSION_ID)
    assert cached.name == "新名称" and cached.can_rename and cached.presence == "available"
    driver.rename_session.assert_called_once_with(SESSION_ID, "新名称")
    repositories.members.update_session_name.assert_called_once_with(SESSION_ID, "新名称")
    repositories.events.append.assert_any_call(
        room_state.room.id, room_state.channel_id, "session", SESSION_ID
    )
    operation_guard.session.assert_called_with(SESSION_ID)


@pytest.mark.parametrize("changes_member", [True, False])
def test_rename_error_is_partial_only_when_member_change_committed(
    bound_member: tuple[MemberService, Mock, str],
    room_state: RoomState,
    repositories: Mock,
    changes_member: bool,
) -> None:
    service, driver, member_id = bound_member
    error = SessionRenameRejectedError("会话已归档")
    driver.rename_session.side_effect = error
    request = UpdateMember(name="NewWorker" if changes_member else "Worker", session_name="新名称")

    if changes_member:
        with pytest.raises(MemberUpdatePartialError) as caught:
            service.update_member(room_state.room.id, member_id, request)
        assert caught.value.member.name == "NewWorker"
        assert caught.value.cause is error
        assert caught.value.code == "member_update_partial" and caught.value.outcome == "partial"
    else:
        with pytest.raises(SessionRenameRejectedError) as rejected:
            service.update_member(room_state.room.id, member_id, request)
        assert rejected.value is error
    repositories.members.update_session_name.assert_not_called()


@pytest.mark.parametrize("name", ["  ", "长" * 7])
def test_invalid_session_name_is_rejected_before_opening_member_write_scope(
    bound_member: tuple[MemberService, Mock, str], room_scope: MagicMock, name: str
) -> None:
    service, driver, member_id = bound_member
    with pytest.raises(RoomInputError) as caught:
        service.update_member(
            "conflua", member_id, UpdateMember(name="NewWorker", session_name=name)
        )
    if name.strip():
        assert caught.value.code == "session_name_too_long"
    room_scope.write.assert_not_called()
    driver.rename_session.assert_not_called()


def test_rename_only_for_unbound_member_is_unsupported(
    room_scope: MagicMock, operation_guard: MagicMock
) -> None:
    driver = Mock(spec=SessionDriver)
    service = MemberService(room_scope, operation_guard, driver)
    member = service.create_member("conflua", CreateMember(name="Worker"))
    room_scope.reset_mock()
    with pytest.raises(SessionRenameUnsupportedError):
        service.update_member("conflua", member.id, UpdateMember(session_name="新名称"))
    room_scope.write.assert_not_called()
    driver.rename_session.assert_not_called()
