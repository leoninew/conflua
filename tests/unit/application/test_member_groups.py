from copy import deepcopy
from unittest.mock import MagicMock, Mock

import pytest

from conflua.application.dto.members import AddMember, ClosedSession, NewMemberSession
from conflua.application.errors.members import (
    MemberGroupRemovalPartialError,
    SessionCloseUnknownError,
)
from conflua.application.members.groups import MemberGroupService
from conflua.application.members.ports import GroupRepository
from conflua.application.members.service import MemberService
from conflua.application.members.sessions import SessionDriver
from conflua.domain.rooms.errors import RoomConflictError, RoomNotFoundError
from conflua.domain.rooms.models import MemberGroup, RoomState

SESSION_ID = "00000000-0000-4000-8000-000000000001"
OTHER_SESSION_ID = "00000000-0000-4000-8000-000000000002"


@pytest.fixture
def groups(room_state: RoomState, repositories: Mock) -> list[MemberGroup]:
    group_list = [
        MemberGroup(
            id=group_id,
            room_id=room_state.room.id,
            channel_id=room_state.channel_id,
            name=group_id,
            parent_group_id=parent_id,
        )
        for group_id, parent_id in [
            ("parent", None),
            ("target", "parent"),
            ("child", "target"),
            ("grandchild", "child"),
            ("sibling", "parent"),
        ]
    ]
    repositories.groups = Mock(spec=GroupRepository)
    repositories.groups.list_groups.return_value = group_list
    return group_list


def test_delete_empty_group_without_contents_confirmation(
    groups: list[MemberGroup],
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
) -> None:
    target = groups[-1]
    MemberGroupService(room_scope, operation_guard).delete(target.room_id, target.id)

    repositories.groups.save_group.assert_called_once()
    saved = repositories.groups.save_group.call_args.args[0]
    assert saved.id == target.id and saved.deleted_at is not None
    repositories.members.save_members.assert_not_called()
    operation_guard.room.assert_not_called()


def test_delete_nonempty_group_requires_contents_confirmation(
    groups: list[MemberGroup],
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
) -> None:
    with pytest.raises(RoomConflictError) as caught:
        MemberGroupService(room_scope, operation_guard).delete(groups[1].room_id, "target")

    assert caught.value.code == "member_group_not_empty"
    repositories.groups.save_group.assert_not_called()
    repositories.members.save_members.assert_not_called()
    repositories.events.append.assert_not_called()


def test_delete_retires_members_and_deletes_only_the_target_branch(
    groups: list[MemberGroup],
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
) -> None:
    member_groups = {
        "coordinator": "target",
        "frontend-worker": "grandchild",
        "test-worker": "sibling",
    }
    for member in room_state.members:
        member.group_id = member_groups.get(member.id)
    sessions = deepcopy(room_state.sessions)

    MemberGroupService(room_scope, operation_guard).delete(
        groups[1].room_id, "target", confirm_contents=True
    )

    assert {member.id for member in room_state.members if member.deleted_at is not None} == {
        "coordinator",
        "frontend-worker",
    }
    saved = [call.args[0] for call in repositories.groups.save_group.call_args_list]
    assert [group.id for group in saved] == ["grandchild", "child", "target"]
    assert all(group.deleted_at is not None for group in saved)
    assert room_state.sessions == sessions


def test_delete_cannot_delete_the_virtual_root(
    groups: list[MemberGroup],
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
) -> None:
    with pytest.raises(RoomNotFoundError) as caught:
        MemberGroupService(room_scope, operation_guard).delete(
            groups[0].room_id, "all", confirm_contents=True
        )

    assert caught.value.code == "member_group_not_found"
    repositories.groups.save_group.assert_not_called()
    repositories.members.save_members.assert_not_called()


@pytest.mark.parametrize("keep_session", [False, True])
def test_remove_group_closes_sessions_after_the_write_unless_opted_out(
    groups: list[MemberGroup],
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    keep_session: bool,
) -> None:
    member = next(member for member in room_state.members if member.id == "frontend-worker")
    member.group_id = "grandchild"
    member.session_id = SESSION_ID
    driver = Mock(spec=SessionDriver)

    def close(session_id: str) -> ClosedSession:
        room_scope.write.return_value.__exit__.assert_called_once()
        return ClosedSession(session_id=session_id, status="closed")

    driver.close_session.side_effect = close
    service = MemberService(room_scope, operation_guard, driver)
    if keep_session:
        service.remove_group(
            groups[1].room_id, "target", confirm_contents=True, close_session=False
        )
        driver.close_session.assert_not_called()
    else:
        service.remove_group(groups[1].room_id, "target", confirm_contents=True)
        driver.close_session.assert_called_once_with(SESSION_ID)
    repositories.groups.save_group.assert_called()
    assert member.deleted_at is not None


def test_remove_group_keeps_shared_sessions_and_continues_other_closures(
    groups: list[MemberGroup],
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
) -> None:
    coordinator, worker = room_state.members[1:3]
    coordinator.group_id = "target"
    coordinator.session_id = SESSION_ID
    worker.group_id = "grandchild"
    worker.session_id = OTHER_SESSION_ID
    room_id = groups[1].room_id
    repositories.channels.active_channel_ids.return_value = {(room_id, "other-channel")}
    repositories.members.all_active_bindings.side_effect = None
    repositories.members.all_active_bindings.return_value = [
        (room_id, "other-channel", "other-member", "Other member", SESSION_ID)
    ]
    driver = Mock(spec=SessionDriver)
    driver.close_session.return_value = ClosedSession(session_id=OTHER_SESSION_ID, status="closed")

    MemberService(room_scope, operation_guard, driver).remove_group(
        room_id, "target", confirm_contents=True
    )

    driver.close_session.assert_called_once_with(OTHER_SESSION_ID)
    assert coordinator.deleted_at is not None and worker.deleted_at is not None
    repositories.groups.save_group.assert_called()


def test_remove_group_reports_unconfirmed_session_closure_after_deletion(
    groups: list[MemberGroup],
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
) -> None:
    member = next(member for member in room_state.members if member.id == "frontend-worker")
    member.group_id = "grandchild"
    member.session_id = SESSION_ID
    failure = SessionCloseUnknownError("unknown", session_id=SESSION_ID)
    driver = Mock(spec=SessionDriver)
    driver.close_session.side_effect = failure

    with pytest.raises(MemberGroupRemovalPartialError) as caught:
        MemberService(room_scope, operation_guard, driver).remove_group(
            groups[1].room_id, "target", confirm_contents=True
        )

    assert caught.value.group_id == "target"
    assert caught.value.failures == {SESSION_ID: failure}
    assert member.deleted_at is not None
    repositories.groups.save_group.assert_called()


def test_add_member_validates_group_before_creating_session(
    groups: list[MemberGroup],
    room_scope: MagicMock,
    operation_guard: MagicMock,
) -> None:
    driver = Mock(spec=SessionDriver)
    service = MemberService(room_scope, operation_guard, driver)

    with pytest.raises(RoomNotFoundError) as caught:
        service.add_member(
            groups[0].room_id,
            AddMember(
                name="FreshWorker",
                group_id="nonexistent-group",
                session=NewMemberSession(kind="new", model="gpt-5"),
            ),
        )

    assert caught.value.code == "member_group_not_found"
    driver.create_session.assert_not_called()
