from collections.abc import Sequence
from datetime import datetime
from typing import Protocol

from conflua.application.dto.groups import MemberTree
from conflua.application.dto.messages import (
    MessagePage,
    MessageQueuePage,
    MessageSearchFilter,
    MessageUpdatesQuery,
)
from conflua.application.dto.rooms import (
    ChannelMessageHead,
    RoomActivity,
    RoomEventPage,
    RoomMetadata,
    RoomSnapshot,
)
from conflua.domain.rooms.models import Member, Message, Room, RoomChangeKind


class RepositoryKeyResolver(Protocol):
    def resolve(self, workspace_path: str) -> str | None: ...


class RoomRepository(Protocol):
    def lock(self, room_id: str) -> None: ...
    def lock_workspace(self, workspace_identity: str) -> None: ...
    def rooms(self) -> list[Room]: ...
    def room(self, room_id: str) -> Room: ...
    def find_room(self, room_id: str) -> Room | None: ...
    def workspace_paths(self, *, exclude_room_id: str | None = None) -> list[str]: ...
    def insert(self, room: Room) -> None: ...
    def update(self, room: Room) -> None: ...
    def mark_deleted(self, room_id: str, deleted_at: datetime) -> None: ...


class EventRepository(Protocol):
    def append(
        self,
        room_id: str,
        channel_id: str,
        kind: RoomChangeKind,
        entity_id: str,
        *,
        message_id: str | None = None,
    ) -> None: ...
    def append_many(
        self,
        events: Sequence[tuple[str, str, RoomChangeKind, str, str | None]],
    ) -> None: ...
    def events(
        self, room_id: str, channel_id: str, after_event_id: int, limit: int = 200
    ) -> RoomEventPage: ...
    def latest_event_id(self, room_id: str, channel_id: str) -> int: ...


class RoomQueries(Protocol):
    def channel_message_heads(self) -> list[ChannelMessageHead]: ...
    def channel_message_heads_summary(self) -> tuple[list[ChannelMessageHead], bool]: ...
    def activity(self, room_id: str) -> RoomActivity: ...
    def message_updates(self, room_id: str, request: MessageUpdatesQuery) -> list[Message]: ...
    def rooms(self) -> list[Room]: ...
    def require_active_channel(self, room_id: str) -> None: ...
    def member_for_session(self, room_id: str, session_id: str) -> Member: ...
    def member_tree(self, room_id: str) -> MemberTree: ...
    def metadata(self, room_id: str) -> RoomMetadata: ...
    def snapshot(
        self,
        room_id: str,
        *,
        member_id: str | None = None,
        keyword: str | None = None,
        before_seq: int | None = None,
        after_seq: int | None = None,
        around_seq: int | None = None,
        limit: int = 50,
    ) -> RoomSnapshot: ...
    def page(
        self,
        room_id: str,
        *,
        member_id: str | None = None,
        keyword: str | None = None,
        search_filter: MessageSearchFilter | None = None,
        before_seq: int | None = None,
        after_seq: int | None = None,
        around_seq: int | None = None,
        limit: int = 50,
    ) -> MessagePage: ...
    def message(self, room_id: str, message_id: str) -> Message: ...
    def message_by_seq(self, room_id: str, seq: int) -> Message: ...
    def queue(
        self,
        room_id: str,
        *,
        member_id: str | None = None,
        before_seq: int | None = None,
        limit: int = 50,
    ) -> MessageQueuePage: ...
    def events(self, room_id: str, after_event_id: int, limit: int = 200) -> RoomEventPage: ...
