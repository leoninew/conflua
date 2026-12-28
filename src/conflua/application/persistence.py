from collections import defaultdict
from collections.abc import Collection, Iterable, Sequence
from datetime import UTC, datetime
from typing import Protocol

from conflua.application.channels.ports import ChannelRepository
from conflua.application.context.ports import ContextRepository
from conflua.application.delivery.ports import DeliveryRepository
from conflua.application.dto.groups import MemberGroupNode
from conflua.application.dto.rooms import (
    RoomActivity,
    RoomMetadata,
    RoomSession,
    RoomSummary,
    SessionChannel,
)
from conflua.application.members.ports import GroupRepository, MemberRepository
from conflua.application.messages.ports import MessageRepository
from conflua.application.rooms.ports import EventRepository, RepositoryKeyResolver, RoomRepository
from conflua.application.tasks.ports import TaskRepository
from conflua.domain.rooms.channels import require_active_channel
from conflua.domain.rooms.models import Channel, Member, Message, Room, RoomChangeKind, RoomState
from conflua.domain.rooms.rules import same_session_id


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
    repos: Repositories,
    room_id: str,
    channel_id: str | None = None,
    *,
    lock: bool = False,
) -> tuple[Room, Channel]:
    room = repos.rooms.room(room_id)
    target_id = channel_id if channel_id is not None else repos.channels.default_channel_id(room_id)
    if lock:
        repos.channels.lock(room.id, target_id)
    channel = repos.channels.channel(room_id, target_id, workspace_path=room.workspace_path)
    return room, channel


def resolve_active_channel(
    repos: Repositories,
    room_id: str,
    channel_id: str | None = None,
    *,
    lock: bool = False,
) -> tuple[Room, Channel]:
    room, channel = resolve_channel(repos, room_id, channel_id, lock=lock)
    require_active_channel(channel)
    return room, channel


def load_room_state(
    repos: Repositories,
    room_id: str,
    channel_id: str | None = None,
    *,
    active_only: bool = False,
    lock: bool = False,
) -> RoomState:
    room, channel = (
        resolve_active_channel(repos, room_id, channel_id, lock=lock)
        if active_only
        else resolve_channel(repos, room_id, channel_id, lock=lock)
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


def _matches_any_session(bound_id: str, target_ids: Sequence[str]) -> bool:
    return any(
        same_session_id(bound_id, target_id) or same_session_id(target_id, bound_id)
        for target_id in target_ids
    )


def lock_room_session_channels(
    repos: Repositories,
    room_id: str,
    session_ids: Iterable[str],
    *,
    include_channel_ids: Iterable[str] = (),
) -> None:
    targets: set[tuple[str, str]] = {(room_id, channel_id) for channel_id in include_channel_ids}
    unique_sessions = list(dict.fromkeys(session_ids))
    if unique_sessions:
        active_channels = repos.channels.active_channel_ids([room_id])
        if active_channels:
            for bound_id, channel_id, _member_id in repos.members.active_bindings_in_room(room_id):
                if (room_id, channel_id) in active_channels and _matches_any_session(
                    bound_id, unique_sessions
                ):
                    targets.add((room_id, channel_id))
    if targets:
        repos.channels.lock_many(sorted(targets))


def lock_active_session_channels(
    repos: Repositories,
    session_ids: Iterable[str],
    *,
    include_targets: Iterable[tuple[str, str]] = (),
) -> None:
    targets: set[tuple[str, str]] = set(include_targets)
    unique_sessions = list(dict.fromkeys(session_ids))
    if unique_sessions:
        active_rooms = {room.id for room in repos.rooms.rooms()}
        active_channels = repos.channels.active_channel_ids(list(active_rooms))
        if active_channels:
            for (
                room_id,
                channel_id,
                _member_id,
                _name,
                bound_id,
            ) in repos.members.all_active_bindings():
                if (
                    room_id in active_rooms
                    and (room_id, channel_id) in active_channels
                    and _matches_any_session(bound_id, unique_sessions)
                ):
                    targets.add((room_id, channel_id))
    if targets:
        repos.channels.lock_many(sorted(targets))


def _active_agent_session_ids(members: Sequence[Member]) -> set[str]:
    return {
        member.session_id
        for member in members
        if member.kind == "agent" and member.deleted_at is None and member.session_id is not None
    }


def session_joined_channels(
    repos: Repositories,
    room_id: str,
    workspace_path: str,
    *,
    session_ids: Collection[str] | None = None,
) -> dict[str, list[SessionChannel]]:
    if session_ids is not None and not session_ids:
        return {}
    allowed_sessions = set(session_ids) if session_ids is not None else None
    channels_by_id = {
        channel.id: channel
        for channel in repos.channels.list_active(room_id, workspace_path=workspace_path)
    }
    if not channels_by_id:
        return {}
    bindings = list(
        dict.fromkeys(
            (session_id, channel_id)
            for session_id, channel_id, _member_id in repos.members.active_bindings_in_room(room_id)
            if channel_id in channels_by_id
            and (allowed_sessions is None or session_id in allowed_sessions)
        )
    )
    bindings.sort(
        key=lambda item: (
            0 if channels_by_id[item[1]].is_default else 1,
            channels_by_id[item[1]].created_at or datetime.min.replace(tzinfo=UTC),
            item[1],
        )
    )
    joined: dict[str, list[SessionChannel]] = defaultdict(list)
    for session_id, channel_id in bindings:
        channel = channels_by_id[channel_id]
        joined[session_id].append(
            SessionChannel(
                id=channel.id,
                name=channel.name,
                is_default=channel.is_default,
                workspace_kind=channel.workspace_kind,
            )
        )
    return joined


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
    binding_changes = _active_agent_session_ids(state.members).symmetric_difference(
        _active_agent_session_ids(original.members)
    )
    if binding_changes:
        record_session_changes(
            repos,
            room_id,
            binding_changes,
            exclude_channel_id=state.channel_id,
        )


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


def attach_repository_key(
    room: Room, repository_resolver: RepositoryKeyResolver | None = None
) -> Room:
    if repository_resolver is None:
        return room
    repository_key = repository_resolver.resolve(room.workspace_path)
    if room.repository_key == repository_key:
        return room
    return room.model_copy(update={"repository_key": repository_key})


def attach_metadata_repository_key(
    metadata: RoomMetadata, repository_resolver: RepositoryKeyResolver | None = None
) -> RoomMetadata:
    room = attach_repository_key(metadata.room, repository_resolver)
    if room is metadata.room:
        return metadata
    return metadata.model_copy(update={"room": room})


def build_metadata(
    repos: Repositories,
    room_id: str,
    channel_id: str | None = None,
) -> RoomMetadata:
    state = load_room_state(repos, room_id, channel_id)
    room = state.room
    activity = build_activity(repos, room_id, state.channel_id)
    groups = [
        MemberGroupNode.model_validate(group)
        for group in sorted(
            repos.groups.list_groups(room_id, state.channel_id, include_deleted=False),
            key=lambda item: (item.name, item.id),
        )
    ]
    joined_by_session = session_joined_channels(
        repos,
        state.room.id,
        state.room.workspace_path,
        session_ids=[session.id for session in state.sessions],
    )
    sessions = [
        RoomSession(
            **session.model_dump(),
            joined_channels=joined_by_session.get(session.id, []),
        )
        for session in state.sessions
    ]
    return RoomMetadata(
        room=room,
        groups=groups,
        members=state.members,
        sessions=sessions,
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


def record_session_changes(
    repos: Repositories,
    room_id: str,
    session_ids: Iterable[str],
    *,
    exclude_channel_id: str | None = None,
) -> None:
    targets = set(session_ids)
    if not targets:
        return
    active_channels = repos.channels.active_channel_ids([room_id])
    if not active_channels:
        return
    affected = sorted(
        {
            (channel_id, bound_id)
            for bound_id, channel_id, _ in repos.members.active_bindings_in_room(room_id)
            if bound_id in targets
            and channel_id != exclude_channel_id
            and (room_id, channel_id) in active_channels
        }
    )
    for channel_id, session_id in affected:
        repos.events.append(room_id, channel_id, "session", session_id)


def record_session_change(repos: Repositories, room_id: str, session_id: str) -> None:
    record_session_changes(repos, room_id, (session_id,))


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
