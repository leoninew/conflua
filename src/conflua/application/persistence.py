from collections.abc import Sequence
from typing import Protocol

from conflua.application.channels.ports import ChannelRepository
from conflua.application.context.ports import ContextRepository
from conflua.application.delivery.ports import DeliveryRepository
from conflua.application.dto.groups import MemberGroupNode
from conflua.application.dto.rooms import RoomActivity, RoomMetadata, RoomSummary
from conflua.application.members.ports import GroupRepository, MemberRepository
from conflua.application.messages.ports import MessageRepository
from conflua.application.rooms.ports import EventRepository, RoomRepository
from conflua.application.tasks.ports import TaskRepository
from conflua.domain.rooms.channels import require_active_channel
from conflua.domain.rooms.models import Channel, Message, Room, RoomChangeKind, RoomState


class Repositories(Protocol):
    @property
    def rooms(self) -> RoomRepository: ...
    @property
    def channels(self) -> ChannelRepository: ...
    @property
    def groups(self) -> GroupRepository: ...
    @property
    def members(self) -> MemberRepository: ...
    @property
    def messages(self) -> MessageRepository: ...
    @property
    def deliveries(self) -> DeliveryRepository: ...
    @property
    def events(self) -> EventRepository: ...
    @property
    def tasks(self) -> TaskRepository: ...
    @property
    def context(self) -> ContextRepository: ...


def resolve_channel(
    repos: Repositories, room_id: str, channel_id: str | None = None
) -> tuple[Room, Channel]:
    room = repos.rooms.room(room_id)
    target_id = channel_id if channel_id is not None else repos.channels.default_channel_id(room_id)
    channel = repos.channels.channel(room_id, target_id, workspace_path=room.workspace_path)
    return room, channel


def resolve_active_channel(
    repos: Repositories, room_id: str, channel_id: str | None = None
) -> tuple[Room, Channel]:
    room, channel = resolve_channel(repos, room_id, channel_id)
    require_active_channel(channel)
    return room, channel


def resolve_channel_id(repos: Repositories, room_id: str, channel_id: str | None = None) -> str:
    return channel_id if channel_id is not None else repos.channels.default_channel_id(room_id)


def load_room_state(
    repos: Repositories,
    room_id: str,
    channel_id: str | None = None,
    *,
    active_only: bool = False,
) -> RoomState:
    room, channel = (
        resolve_active_channel(repos, room_id, channel_id)
        if active_only
        else resolve_channel(repos, room_id, channel_id)
    )
    members = repos.members.list_members(room.id, channel.id, include_deleted=True)
    sessions = repos.members.list_sessions(room.id, channel.id)
    return RoomState(
        room=room,
        channel_id=channel.id,
        working_path=channel.working_path,
        members=members,
        sessions=sessions,
    )


def save_room_state(repos: Repositories, state: RoomState, original: RoomState) -> None:
    room_id = state.room.id
    if state.room != original.room:
        repos.rooms.update(state.room)
        repos.events.append(room_id, state.channel_id, "room", room_id)
    for session_id in repos.members.save_sessions(room_id, state.sessions, original.sessions):
        repos.events.append(room_id, state.channel_id, "session", session_id)
    for member_id in repos.members.save_members(
        room_id, state.channel_id, state.members, original.members
    ):
        repos.events.append(room_id, state.channel_id, "member", member_id)


def build_activity(repos: Repositories, room_id: str, channel_id: str) -> RoomActivity:
    statuses = repos.deliveries.status_counts(room_id, channel_id)
    total = repos.messages.count(room_id, channel_id)
    event_id = repos.events.latest_event_id(room_id, channel_id)
    return RoomActivity(
        summary=RoomSummary(
            total_messages=total,
            queued_count=statuses.get("queued", 0),
            received_count=statuses.get("received", 0),
            pending_count=statuses.get("pending", 0),
            submitting_count=statuses.get("submitting", 0),
            rejected_count=statuses.get("rejected", 0),
            unknown_count=statuses.get("unknown", 0),
        ),
        event_id=event_id,
    )


def build_metadata(
    repos: Repositories, room_id: str, channel_id: str | None = None
) -> RoomMetadata:
    state = load_room_state(repos, room_id, channel_id)
    activity = build_activity(repos, room_id, state.channel_id)
    groups = [
        MemberGroupNode.model_validate(group)
        for group in sorted(
            repos.groups.list_groups(room_id, state.channel_id, include_deleted=False),
            key=lambda item: (item.name, item.id),
        )
    ]
    return RoomMetadata(
        room=state.room,
        groups=groups,
        members=state.members,
        sessions=state.sessions,
        **activity.model_dump(),
    )


def enrich_messages(
    repos: Repositories,
    room_id: str,
    channel_id: str,
    messages: Sequence[Message],
    *,
    include_deliveries: bool = True,
) -> list[Message]:
    if not messages:
        return []
    names = repos.members.member_names(
        room_id, channel_id, [message.sender_id for message in messages]
    )
    deliveries = (
        repos.deliveries.by_messages(room_id, channel_id, [message.id for message in messages])
        if include_deliveries
        else {}
    )
    return [
        message.model_copy(
            update={
                "sender_name": names.get(message.sender_id, message.sender_name),
                "deliveries": deliveries.get(message.id, []),
            }
        )
        for message in messages
    ]


def record_session_change(repos: Repositories, room_id: str, session_id: str) -> None:
    channels = {
        channel_id
        for bound_id, channel_id, _ in repos.members.active_bindings_in_room(room_id)
        if bound_id == session_id
    }
    for channel_id in sorted(channels):
        repos.events.append(room_id, channel_id, "session", session_id)


def record_delivery_events(
    repos: Repositories, changed: Sequence[tuple[str, str, str, str]]
) -> None:
    if not changed:
        return
    events: list[tuple[str, str, RoomChangeKind, str, str | None]] = [
        (room_id, channel_id, "delivery", delivery_id, message_id)
        for room_id, channel_id, delivery_id, message_id in changed
    ]
    repos.events.append_many(events)
