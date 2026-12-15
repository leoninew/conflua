from datetime import UTC, datetime
from typing import Literal

import pytest

from conflua.domain.rooms.channels import (
    archive_channel,
    ensure_channel_name_available,
    new_channel,
    rename_channel,
    require_active_channel,
    unarchive_channel,
    validate_channel_deletable,
    validate_channel_editable,
)
from conflua.domain.rooms.delivery import can_dispatch_delivery
from conflua.domain.rooms.errors import RoomConflictError, RoomNotFoundError
from conflua.domain.rooms.members import (
    active_member,
    active_session_bindings,
    bind_member_session,
    joined_session_members,
    publisher_member,
    session_member,
    unbind_member_session,
)
from conflua.domain.rooms.models import Channel, Delivery, Member, Room, RoomState, Session

NOW = datetime(2026, 11, 26, tzinfo=UTC)


def _room() -> Room:
    return Room(
        id="room-1",
        name="Room",
        workspace_path="d:/project",
        raw_workspace_path="d:/project",
        description="",
    )


def _channel(
    *, is_default: bool = False, status: Literal["active", "archived"] = "active"
) -> Channel:
    return Channel(
        id="ch-default" if is_default else "ch-api",
        room_id="room-1",
        name="默认" if is_default else "API",
        description="",
        working_path="d:/project",
        is_default=is_default,
        status=status,
        workspace_kind="existing",
        archived_at=NOW if status == "archived" else None,
    )


def test_channel_lifecycle_domain_invariants() -> None:
    default = _channel(is_default=True)
    with pytest.raises(RoomConflictError, match="默认频道不能编辑"):
        validate_channel_editable(default)
    with pytest.raises(RoomConflictError, match="默认频道不能归档"):
        archive_channel(default, at=NOW)
    with pytest.raises(RoomConflictError, match="默认频道不能单独删除"):
        validate_channel_deletable(default)

    with pytest.raises(RoomConflictError, match="频道名称已存在"):
        ensure_channel_name_available("API", ["默认", "API"])

    active = _channel()
    renamed = rename_channel(active, "Backend", "API services")
    assert renamed.name == "Backend" and renamed.description == "API services"
    assert active.name == "API"

    with pytest.raises(RoomConflictError, match="频道名称已存在"):
        archive_channel(active, name="Web", at=NOW, existing_names=["Web"])

    archived = archive_channel(active, name="Finished API", at=NOW, existing_names=["Web"])
    assert archived.status == "archived" and archived.name == "Finished API"
    assert archive_channel(archived, name="Finished API", at=NOW) == archived
    with pytest.raises(RoomConflictError, match="频道已归档"):
        archive_channel(archived, name="Renamed Again", at=NOW)

    created = new_channel(
        _room(),
        channel_id="ch-wt",
        name="Worktree",
        description="",
        working_path="d:/worktrees/ch-wt",
        use_worktree=True,
        branch="conflua/room-1/ch-wt",
        base_branch="develop",
        base_commit="abc123",
        created_at=NOW,
    )
    assert created.workspace_kind == "worktree" and created.branch == "conflua/room-1/ch-wt"
    assert created.base_branch == "develop"
    assert created.model_dump(mode="json", by_alias=True)["baseBranch"] == "develop"

    plain = new_channel(
        _room(),
        channel_id="ch-plain",
        name="Plain",
        description="",
        working_path="d:/project",
        use_worktree=False,
        branch=None,
        base_commit=None,
        created_at=NOW,
    )
    assert plain.base_branch is None
    assert plain.model_dump(mode="json", by_alias=True)["baseBranch"] is None


def test_unarchive_channel_and_active_guard_domain_invariants() -> None:
    active = _channel()
    require_active_channel(active)
    assert unarchive_channel(active) == active

    archived = _channel(status="archived")
    validate_channel_editable(archived)
    edited_archived = rename_channel(archived, "Archived API", "Updated archived notes")
    assert edited_archived.name == "Archived API"
    assert edited_archived.description == "Updated archived notes"
    assert edited_archived.status == "archived"
    assert edited_archived.archived_at == NOW

    with pytest.raises(RoomConflictError, match="频道已归档"):
        require_active_channel(archived)

    restored = unarchive_channel(archived, existing_names=["默认", "Other"])
    assert restored.status == "active"
    assert restored.archived_at is None
    assert restored.name == archived.name
    require_active_channel(restored)

    renamed = unarchive_channel(archived, name="Restored API", existing_names=["默认", "API"])
    assert renamed.status == "active"
    assert renamed.archived_at is None
    assert renamed.name == "Restored API"


def test_member_lookup_and_session_binding_invariants() -> None:
    human = Member(
        id="user",
        kind="human",
        session_id=None,
        name="用户",
        initials="用户",
        presence="available",
        activity="",
    )
    agent = Member(
        id="worker-1",
        session_id=None,
        name="Worker",
        initials="WO",
        presence="unknown",
        activity="未绑定 Codex 会话",
    )
    retired = Member(
        id="retired",
        session_id="sess-old",
        name="Retired",
        initials="RE",
        presence="unknown",
        activity="",
        deleted_at=NOW,
    )
    state = RoomState(
        room=_room(),
        channel_id="ch-default",
        working_path="d:/project",
        members=[human, agent, retired],
    )

    assert publisher_member(state.members, None) == human
    assert publisher_member(state.members, "worker-1") == agent
    with pytest.raises(RoomNotFoundError):
        active_member(state.members, "retired")

    session = Session(
        id="sess-1", name="Worker", provider="claude", runtime="claude", presence="available"
    )
    bound = bind_member_session(state, "worker-1", session, activity="空闲", observed_at=NOW)
    assert bound.session_id == "sess-1"
    assert bound.activity_source == "claude"
    assert active_session_bindings(state.members) == {"worker-1": "sess-1"}
    assert joined_session_members(state.members) == {"sess-1": "worker-1"}
    assert session_member(state.members, "sess-1").id == "worker-1"

    other_unbound = Member(
        id="worker-2",
        session_id=None,
        name="Worker 2",
        initials="W2",
        presence="unknown",
        activity="",
    )
    state.members.append(other_unbound)
    with pytest.raises(RoomConflictError, match="已加入本频道"):
        bind_member_session(state, "worker-2", session, activity="空闲", observed_at=NOW)

    unbound = unbind_member_session(state, "worker-1", at=NOW)
    assert unbound.session_id is None and unbound.presence == "unknown"
    with pytest.raises(RoomConflictError, match="未绑定会话"):
        unbind_member_session(state, "worker-1", at=NOW)


def test_can_dispatch_delivery_enforces_room_channel_member_and_binding_match() -> None:
    room = _room()
    channel = _channel()
    member = Member(
        id="worker-1",
        session_id="sess-1",
        name="Worker",
        initials="WO",
        presence="available",
        activity="",
    )
    delivery = Delivery(
        id="del-1",
        target_member_id="worker-1",
        target_session_id="sess-1",
        client_message_id="client-1",
        status="pending",
        updated_at=NOW,
    )

    assert can_dispatch_delivery(delivery, room=room, channel=channel, member=member) is True
    assert (
        can_dispatch_delivery(
            delivery,
            room=room.model_copy(update={"archived_at": NOW}),
            channel=channel,
            member=member,
        )
        is False
    )
    assert (
        can_dispatch_delivery(
            delivery,
            room=room,
            channel=channel.model_copy(update={"status": "archived"}),
            member=member,
        )
        is False
    )
    assert (
        can_dispatch_delivery(
            delivery,
            room=room,
            channel=channel,
            member=member.model_copy(update={"session_id": "other-session"}),
        )
        is False
    )
    assert (
        can_dispatch_delivery(
            delivery,
            room=room,
            channel=channel,
            member=member.model_copy(update={"deleted_at": NOW}),
        )
        is False
    )
