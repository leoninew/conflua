import logging
from datetime import UTC, datetime
from pathlib import Path
from unittest.mock import MagicMock, Mock

from conflua.application.channels.ports import WorktreeDriver
from conflua.application.channels.service import ChannelService
from conflua.application.context.service import ContextService
from conflua.application.delivery.ports import DeliveryDriver
from conflua.application.delivery.service import DeliveryService
from conflua.application.desktop.service import (
    DesktopExitNotificationService,
    DesktopExitSessionService,
)
from conflua.application.dto.channels import CreateChannel, UpdateChannel
from conflua.application.dto.context import ContextQuery
from conflua.application.dto.delivery import (
    ClaimedDelivery,
    DeliveryOutcome,
    InputPage,
    ReceivedInput,
)
from conflua.application.dto.desktop import PublishedExitNotification
from conflua.application.dto.members import SessionInfo, UpdateMember
from conflua.application.dto.rooms import CreateRoom, UpdateRoom
from conflua.application.members.groups import MemberGroupService
from conflua.application.members.service import MemberService
from conflua.application.members.sessions import SessionDriver
from conflua.application.persistence import (
    lock_active_session_channels,
    lock_room_session_channels,
    resolve_channel,
)
from conflua.application.rooms.service import RoomService
from conflua.domain.rooms.models import (
    Channel,
    Delivery,
    Member,
    MemberGroup,
    Message,
    Room,
    RoomState,
)
from conflua.domain.rooms.rules import normalize_workspace_identity

NOW = datetime(2026, 12, 28, 9, 0, tzinfo=UTC)
SESSION_LOWER = "11111111-1111-4111-8111-111111111111"
SESSION_UPPER = SESSION_LOWER.upper()


def _attach_lock_recorder(repositories: Mock) -> list[tuple[str, object]]:
    events: list[tuple[str, object]] = []
    repositories.rooms.lock_workspace.side_effect = lambda identity: events.append(
        ("lock_workspace", identity)
    )
    repositories.rooms.lock.side_effect = lambda room_id: events.append(("lock_room", room_id))
    repositories.channels.lock.side_effect = lambda room_id, channel_id: events.append(
        ("lock_channel", (room_id, channel_id))
    )
    repositories.channels.lock_many.side_effect = lambda targets: events.append(
        ("lock_many", list(targets))
    )
    repositories.channels.lock_room_channels.side_effect = lambda room_id: events.append(
        ("lock_room_channels", room_id)
    )
    return events


def test_resolve_channel_locks_before_reading_mutable_channel(repositories: Mock) -> None:
    events = _attach_lock_recorder(repositories)
    original_channel = repositories.channels.channel.side_effect

    def record_channel(room_id: str, channel_id: str, *, workspace_path: str = "") -> Channel:
        events.append(("read_channel", (room_id, channel_id)))
        result: Channel = original_channel(room_id, channel_id, workspace_path=workspace_path)
        return result

    repositories.channels.channel.side_effect = record_channel

    resolve_channel(repositories, "conflua", None, lock=True)

    assert events == [
        ("lock_channel", ("conflua", "channel-default")),
        ("read_channel", ("conflua", "channel-default")),
    ]


def test_session_channel_lock_helpers_match_canonical_uuid_and_sort(repositories: Mock) -> None:
    events = _attach_lock_recorder(repositories)
    repositories.rooms.rooms.return_value = [
        Room(
            id="room-b",
            name="B",
            workspace_path="/b",
            raw_workspace_path="/b",
            description="",
        ),
        Room(
            id="room-a",
            name="A",
            workspace_path="/a",
            raw_workspace_path="/a",
            description="",
        ),
    ]
    repositories.channels.active_channel_ids.return_value = {
        ("room-a", "chan-1"),
        ("room-a", "chan-2"),
        ("room-b", "chan-1"),
    }
    repositories.members.active_bindings_in_room.side_effect = None
    repositories.members.active_bindings_in_room.return_value = [
        (SESSION_UPPER, "chan-2", "m2"),
        (SESSION_LOWER, "chan-1", "m1"),
    ]
    lock_room_session_channels(
        repositories, "room-a", (SESSION_LOWER,), include_channel_ids=("chan-2",)
    )
    assert events == [("lock_many", [("room-a", "chan-1"), ("room-a", "chan-2")])]

    events.clear()
    repositories.members.all_active_bindings.side_effect = None
    repositories.members.all_active_bindings.return_value = [
        ("room-b", "chan-1", "mb", "B", SESSION_UPPER),
        ("room-a", "chan-2", "ma2", "A2", SESSION_LOWER),
        ("room-a", "chan-1", "ma1", "A1", "22222222-2222-4222-8222-222222222222"),
    ]
    lock_active_session_channels(
        repositories, (SESSION_LOWER,), include_targets=(("room-a", "chan-0"),)
    )
    assert events == [
        ("lock_many", [("room-a", "chan-0"), ("room-a", "chan-2"), ("room-b", "chan-1")])
    ]


def test_room_and_channel_services_enforce_workspace_room_channel_lock_order(
    repositories: Mock, room_scope: MagicMock, operation_guard: MagicMock
) -> None:
    events = _attach_lock_recorder(repositories)
    original_paths = list(repositories.rooms.workspace_paths.return_value)

    def read_paths(**_kwargs: object) -> list[str]:
        events.append(("read_workspace_paths", None))
        return original_paths

    repositories.rooms.workspace_paths.side_effect = read_paths
    rooms = RoomService(room_scope, operation_guard, channel_id="channel-default")

    rooms.create_room(CreateRoom(name="New", workspace_path="/tmp/new-room"))
    assert events[:2] == [
        ("lock_workspace", normalize_workspace_identity("/tmp/new-room")),
        ("read_workspace_paths", None),
    ]

    events.clear()
    rooms.update_room("conflua", UpdateRoom(name="Renamed", workspace_path="/tmp/moved-room"))
    assert events == [
        ("lock_workspace", normalize_workspace_identity("/tmp/moved-room")),
        ("lock_room", "conflua"),
        ("lock_channel", ("conflua", "channel-default")),
        ("read_workspace_paths", None),
    ]

    events.clear()
    rooms.delete_room("conflua", close_session=False)
    assert events == [
        ("lock_room", "conflua"),
        ("lock_room_channels", "conflua"),
    ]

    git = Mock(spec=WorktreeDriver)
    resolved_base = Mock(base_branch="main", base_commit="abc123")
    git.resolve_base.return_value = resolved_base
    channels = ChannelService(room_scope, operation_guard, git, Path("/tmp/root"))

    events.clear()

    def read_empty_paths(**_kwargs: object) -> list[str]:
        events.append(("read_workspace_paths", None))
        return []

    repositories.rooms.workspace_paths.side_effect = read_empty_paths
    channels.create(
        "conflua", CreateChannel(channel_id="0SNV1WT000001", name="WT", use_worktree=True)
    )
    assert events[0] == ("read_workspace_paths", None)
    assert events[1][0] == "lock_workspace"
    assert events[2:5] == [
        ("lock_room", "conflua"),
        ("lock_room_channels", "conflua"),
        ("read_workspace_paths", None),
    ]

    events.clear()
    channels.update("conflua", "channel-side", UpdateChannel(name="Updated"))
    assert events == [
        ("lock_room", "conflua"),
        ("lock_room_channels", "conflua"),
    ]


def test_member_update_and_group_delete_respect_lock_scope_and_order(
    repositories: Mock, room_scope: MagicMock, operation_guard: MagicMock, room_state: RoomState
) -> None:
    events = _attach_lock_recorder(repositories)
    driver = Mock(spec=SessionDriver)
    driver.rename_session.return_value = SessionInfo(
        id=SESSION_LOWER,
        provider="codex",
        name="New Name",
        status="idle",
        cwd="d:/project",
    )
    members = MemberService(room_scope, operation_guard, driver, channel_id="channel-default")

    # Pure session_name change stays on read scope with no locks.
    room_state.members.append(
        Member(
            id="uuid-member",
            session_id=SESSION_LOWER,
            name="UuidLead",
            initials="UL",
            presence="available",
            activity="",
        )
    )
    repositories.members.update_session_name.return_value = ["conflua"]
    members.update_member("conflua", "uuid-member", UpdateMember(session_name="New Name"))
    assert room_scope.write.call_count == 1  # rename_session updates sessions with lock
    assert events == [("lock_many", [("conflua", "channel-default")])]

    # Same-channel rename locks only that channel.
    events.clear()
    members.update_member("conflua", "coordinator", UpdateMember(name="Lead"))
    assert events == [("lock_channel", ("conflua", "channel-default"))]

    # Migration locks room then room channels.
    events.clear()
    room_state.members.append(
        Member(
            id="migrated",
            session_id=None,
            name="Solo",
            initials="SO",
            presence="unknown",
            activity="",
        )
    )
    repositories.channels.channel.side_effect = lambda room_id, channel_id, *, workspace_path="": (
        Channel(
            id=channel_id,
            room_id=room_id,
            name=channel_id,
            description="",
            working_path="d:/project",
            is_default=channel_id == "channel-default",
            workspace_kind="existing",
        )
    )
    original_list_members = repositories.members.list_members.side_effect
    repositories.members.list_members.side_effect = (
        lambda room_id, channel_id, *, include_deleted=False: (
            []
            if channel_id == "channel-z"
            else original_list_members(room_id, channel_id, include_deleted=include_deleted)
        )
    )
    members.update_member("conflua", "migrated", UpdateMember(target_channel_id="channel-z"))
    assert events == [
        ("lock_room", "conflua"),
        ("lock_room_channels", "conflua"),
    ]

    # Group delete with bound member locks both target channel and sibling channel in sorted order.
    events.clear()
    group = MemberGroup(id="grp-1", room_id="conflua", channel_id="channel-default", name="Team")
    bound_member = Member(
        id="bound",
        session_id=SESSION_LOWER,
        group_id="grp-1",
        name="Bound",
        initials="BO",
        presence="available",
        activity="",
    )
    room_state.members.append(bound_member)
    repositories.groups.list_groups.return_value = [group]
    repositories.channels.active_channel_ids.return_value = {
        ("conflua", "channel-a"),
        ("conflua", "channel-default"),
    }
    repositories.members.active_bindings_in_room.side_effect = None
    repositories.members.active_bindings_in_room.return_value = [
        (SESSION_LOWER, "channel-default", "bound"),
        (SESSION_UPPER, "channel-a", "bound-a"),
    ]
    groups = MemberGroupService(room_scope, operation_guard, channel_id="channel-default")
    groups.delete("conflua", "grp-1", confirm_contents=True)
    assert events == [("lock_many", [("conflua", "channel-a"), ("conflua", "channel-default")])]


def test_desktop_exit_services_lock_affected_channels_sorted(
    repositories: Mock, room_scope: MagicMock, operation_guard: MagicMock
) -> None:
    events = _attach_lock_recorder(repositories)
    repositories.channels.active_channel_ids.return_value = {
        ("room-a", "chan-2"),
        ("room-b", "chan-1"),
    }
    repositories.rooms.rooms.return_value = [
        Room(id="room-b", name="B", workspace_path="/b", raw_workspace_path="/b", description=""),
        Room(id="room-a", name="A", workspace_path="/a", raw_workspace_path="/a", description=""),
    ]
    repositories.members.all_active_bindings.side_effect = None
    repositories.members.all_active_bindings.return_value = [
        ("room-b", "chan-1", "mb", "B", SESSION_UPPER),
        ("room-a", "chan-2", "ma", "A", SESSION_LOWER),
    ]
    exit_sessions = DesktopExitSessionService(
        Mock(), room_scope, operation_guard, Mock(spec=SessionDriver), logging.getLogger("test")
    )
    exit_sessions._mark_closed_sessions_offline({SESSION_LOWER: NOW})
    assert events == [("lock_many", [("room-a", "chan-2"), ("room-b", "chan-1")])]

    events.clear()
    repositories.deliveries.soft_delete_pending_messages.return_value = []
    msg = Message(
        id="m1",
        seq=1,
        sender_id="user",
        sender_name="用户",
        content="bye",
        mentioned_member_ids=[],
        recipient_ids=[],
        created_at=NOW,
        deliveries=[],
    )
    notifications = DesktopExitNotificationService(
        Mock(), Mock(scope=room_scope), logging.getLogger("test")
    )
    notifications.discard_pending(
        [
            PublishedExitNotification("room-b", "chan-1", msg),
            PublishedExitNotification("room-a", "chan-2", msg),
        ]
    )
    assert events == [("lock_many", [("room-a", "chan-2"), ("room-b", "chan-1")])]


def test_delivery_idle_polling_skips_write_transactions(
    repositories: Mock, room_scope: MagicMock
) -> None:
    driver = Mock(spec=DeliveryDriver)
    driver.external_queue.return_value = object()
    driver.read_input_page.return_value = InputPage((), None)
    driver.read_queue_page.return_value = Mock(inputs=(), next_cursor=None)
    repositories.deliveries.pending_candidates.return_value = []
    repositories.deliveries.queued_activation_candidates.return_value = []
    repositories.deliveries.recovery_channels.return_value = []
    repositories.deliveries.channels_by_client_messages.return_value = []

    service = DeliveryService(room_scope, driver, logging.getLogger("test"))
    assert service.claim_delivery() is None
    assert service.claim_activation_work(frozenset()) is None
    service.recover()
    service._write_note("session-1", "client-1", "note")

    driver.read_input_page.return_value = InputPage(
        (ReceivedInput("client-1", "item-1", "turn-1"),), None
    )
    service.observe("session-1", {"client-1"})
    room_scope.write.assert_not_called()


def test_delivery_claim_rechecks_busy_session_after_lock_and_complete_locks_channel(
    repositories: Mock, room_scope: MagicMock, room_state: RoomState
) -> None:
    events = _attach_lock_recorder(repositories)
    driver = Mock(spec=DeliveryDriver)
    delivery_busy = Delivery(
        id="del-1",
        target_member_id="coordinator",
        target_session_id="coordinator-session",
        client_message_id="cid-1",
        status="pending",
        updated_at=NOW,
    )
    delivery_ok = Delivery(
        id="del-2",
        target_member_id="frontend-worker",
        target_session_id="frontend-worker-session",
        client_message_id="cid-2",
        status="pending",
        updated_at=NOW,
    )
    repositories.deliveries.pending_candidates.return_value = [
        (room_state.room.id, "chan-1", delivery_busy, True),
        (room_state.room.id, "chan-2", delivery_ok, True),
    ]
    repositories.deliveries.has_submitting_for_session.side_effect = [True, False]
    repositories.deliveries.claim_pending.return_value = (
        delivery_ok.model_copy(update={"status": "submitting"}),
        1,
        "msg-2",
    )
    msg_ok = Message(
        id="msg-2",
        seq=2,
        sender_id="user",
        sender_name="用户",
        content="hi",
        mentioned_member_ids=["frontend-worker"],
        recipient_ids=["frontend-worker"],
        created_at=NOW,
        deliveries=[],
    )
    repositories.messages.message.return_value = msg_ok
    repositories.deliveries.finish_delivery.return_value = [
        (room_state.room.id, "chan-2", "del-2", "msg-2")
    ]

    service = DeliveryService(room_scope, driver, logging.getLogger("test"))
    claimed = service.claim_delivery()
    assert claimed is not None and claimed.delivery.id == "del-2"
    assert events == [
        ("lock_channel", (room_state.room.id, "chan-1")),
        ("lock_channel", (room_state.room.id, "chan-2")),
    ]

    events.clear()
    service.complete(
        DeliveryOutcome(
            ClaimedDelivery(
                room_state.room.id,
                room_state.room,
                msg_ok,
                delivery_ok.model_copy(update={"status": "submitting"}),
                "chan-2",
                room_state.working_path,
                "frontend-worker",
            ),
            delivery_ok.model_copy(update={"status": "rejected", "error": "err"}),
        )
    )
    assert events == [("lock_channel", (room_state.room.id, "chan-2"))]


def test_context_service_does_not_take_channel_write_lock(
    repositories: Mock, room_scope: MagicMock
) -> None:
    events = _attach_lock_recorder(repositories)
    service = ContextService(room_scope, "channel-default")
    service.provide("conflua", "coordinator", ContextQuery(limit=10))
    assert events == []
