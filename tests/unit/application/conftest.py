from collections.abc import Sequence
from unittest.mock import MagicMock, Mock

import pytest

from conflua.application.channels.ports import ChannelRepository
from conflua.application.context.ports import ContextRepository
from conflua.application.delivery.ports import DeliveryRepository
from conflua.application.dto.rooms import RoomEventPage
from conflua.application.members.ports import GroupRepository, MemberRepository
from conflua.application.messages.ports import MessageRepository
from conflua.application.persistence import Repositories
from conflua.application.rooms.ports import EventRepository, RoomRepository
from conflua.application.transactions import OperationGuard, RepositoryScope
from conflua.domain.rooms.models import Channel, Member, Room, RoomState, Session


@pytest.fixture
def room_state() -> RoomState:
    members = [
        Member(
            id="user",
            kind="human",
            session_id=None,
            name="用户",
            initials="用户",
            presence="available",
            activity="",
        ),
        *[
            Member(
                id=member_id,
                session_id=f"{member_id}-session",
                name=member_id,
                initials=member_id[:2],
                presence="available",
                activity="",
            )
            for member_id in [
                "coordinator",
                "frontend-worker",
                "backend-worker",
                "test-worker",
            ]
        ],
    ]
    return RoomState(
        room=Room(
            id="conflua",
            name="Room",
            workspace_path="d:/project",
            raw_workspace_path="d:/project",
            description="",
        ),
        channel_id="channel-default",
        working_path="d:/project",
        members=members,
        sessions=[
            Session(
                id=member.session_id,
                name=member.name,
                provider="codex",
                presence="available",
            )
            for member in members
            if member.session_id is not None
        ],
    )


@pytest.fixture
def repositories(room_state: RoomState) -> Mock:
    rooms = Mock(spec=RoomRepository)
    rooms.room.return_value = room_state.room
    rooms.find_room.return_value = room_state.room
    rooms.rooms.return_value = [room_state.room]
    rooms.workspace_paths.return_value = []

    def default_channel(room_id: str, channel_id: str, *, workspace_path: str = "") -> Channel:
        return Channel(
            id=channel_id,
            room_id=room_id,
            name="默认",
            description="",
            working_path=room_state.working_path,
            is_default=channel_id == room_state.channel_id,
            workspace_kind="existing",
        )

    channels = Mock(spec=ChannelRepository)
    channels.default_channel_id.return_value = room_state.channel_id
    channels.channel_exists.return_value = False
    channels.channel.side_effect = default_channel
    channels.find_channel.side_effect = default_channel
    channels.working_path.side_effect = lambda room_id, channel_id, *, workspace_path="": (
        room_state.working_path
    )
    channels.list_active.side_effect = (
        lambda room_id, *, workspace_path="", keyword=None, limit=None, offset=0: [
            default_channel(room_id, room_state.channel_id, workspace_path=workspace_path)
        ]
    )
    channels.list_archived.side_effect = (
        lambda room_id, *, workspace_path="", keyword=None, limit=None, offset=0: []
    )
    channels.list_by_status.side_effect = (
        lambda room_id, *, workspace_path="", status="active", keyword=None, limit=None, offset=0: (
            channels.list_active(room_id, workspace_path=workspace_path)
            if status == "active"
            else channels.list_archived(room_id, workspace_path=workspace_path)
            if status == "archived"
            else [
                *channels.list_active(room_id, workspace_path=workspace_path),
                *channels.list_archived(room_id, workspace_path=workspace_path),
            ]
        )
    )
    channels.active_channel_ids.return_value = {(room_state.room.id, room_state.channel_id)}
    channels.active_names.return_value = {"默认"}
    channels.worktree_paths.return_value = []

    members = Mock(spec=MemberRepository)
    members.list_members.side_effect = lambda room_id, channel_id, *, include_deleted=False: (
        list(room_state.members)
        if include_deleted
        else [item for item in room_state.members if item.deleted_at is None]
    )
    members.list_sessions.side_effect = lambda room_id, channel_id: list(room_state.sessions)
    members.get_member.side_effect = lambda room_id, channel_id, member_id: next(
        (item for item in room_state.members if item.id == member_id),
        None,
    )
    members.member_names.side_effect = lambda room_id, channel_id, member_ids: {
        item.id: item.name for item in room_state.members if item.id in member_ids
    }
    members.active_bindings_in_room.side_effect = lambda room_id: [
        (item.session_id, room_state.channel_id, item.id)
        for item in room_state.members
        if item.session_id and not item.deleted_at
    ]

    def save_members(
        room_id: str,
        channel_id: str,
        updated: Sequence[Member],
        original: Sequence[Member],
    ) -> list[str]:
        room_state.members[:] = [item.model_copy(deep=True) for item in updated]
        return []

    def save_sessions(
        room_id: str,
        updated: Sequence[Session],
        original: Sequence[Session],
    ) -> list[str]:
        room_state.sessions[:] = [item.model_copy(deep=True) for item in updated]
        return []

    members.all_active_bindings.side_effect = lambda: [
        (room_state.room.id, room_state.channel_id, item.id, item.name, item.session_id)
        for item in room_state.members
        if item.session_id and not item.deleted_at
    ]
    members.save_members.side_effect = save_members
    members.save_sessions.side_effect = save_sessions
    members.session_runtimes.return_value = {}
    members.save_observation.return_value = (False, False)

    groups = Mock(spec=GroupRepository)
    groups.list_groups.return_value = []

    messages = Mock(spec=MessageRepository)
    messages.next_seq.return_value = 1
    messages.publication.return_value = None
    messages.message_exists.return_value = False
    messages.count.return_value = 0
    messages.select_window.return_value = ([], False, False)
    messages.select_around_window.return_value = ([], False, False)
    messages.visible_message_ids.return_value = []
    messages.mark_deleted.return_value = False
    messages.mark_deleted_by_channel.return_value = 0

    deliveries = Mock(spec=DeliveryRepository)
    deliveries.status_counts.return_value = {}
    deliveries.by_messages.return_value = {}
    deliveries.has_submitting.return_value = False
    deliveries.has_submitting_for_session.return_value = False
    deliveries.channels_by_client_messages.return_value = []
    deliveries.recovery_channels.return_value = []
    deliveries.soft_delete_active.return_value = []
    deliveries.soft_delete_by_message.return_value = 0
    deliveries.codex_queue_targets.return_value = []

    events = Mock(spec=EventRepository)
    events.latest_event_id.return_value = 0
    events.append.return_value = 1
    events.events.return_value = RoomEventPage(
        events=[], next_event_id=0, has_more=False, resync_required=False
    )

    context = Mock(spec=ContextRepository)

    bundle = Mock(spec=Repositories)
    bundle.rooms = rooms
    bundle.channels = channels
    bundle.groups = groups
    bundle.members = members
    bundle.messages = messages
    bundle.deliveries = deliveries
    bundle.events = events
    bundle.context = context
    return bundle


@pytest.fixture
def room_scope(repositories: Mock) -> MagicMock:
    scope = MagicMock(spec=RepositoryScope)
    scope.read.return_value.__enter__.return_value = repositories
    scope.write.return_value.__enter__.return_value = repositories
    return scope


@pytest.fixture
def operation_guard() -> MagicMock:
    guard = MagicMock(spec=OperationGuard)
    guard.room.return_value.__enter__.return_value = None
    guard.room.return_value.__exit__.return_value = None
    guard.session.return_value.__enter__.return_value = None
    guard.session.return_value.__exit__.return_value = None
    return guard
