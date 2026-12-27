from collections.abc import Sequence
from datetime import datetime
from typing import Protocol

from conflua.application.dto.messages import MessageSearchFilter, MessageUpdatesQuery
from conflua.domain.rooms.models import Message


class MessageRepository(Protocol):
    def next_seq(self, room_id: str, channel_id: str) -> int: ...
    def message_id_by_seq(self, room_id: str, channel_id: str, seq: int) -> str | None: ...
    def message_seq(self, room_id: str, channel_id: str, message_id: str) -> int | None: ...
    def message_exists(self, room_id: str, channel_id: str, message_id: str) -> bool: ...
    def count(self, room_id: str, channel_id: str) -> int: ...
    def message(self, room_id: str, channel_id: str, message_id: str) -> Message | None: ...
    def publication(
        self, room_id: str, channel_id: str, publisher_id: str, publication_id: str
    ) -> Message | None: ...
    def insert(self, room_id: str, channel_id: str, message: Message) -> None: ...
    def list_updates(
        self, room_id: str, channel_id: str, request: MessageUpdatesQuery
    ) -> list[Message]: ...
    def select_window(
        self,
        room_id: str,
        channel_id: str,
        *,
        visible_to_member_id: str | None = None,
        message_id: str | None = None,
        keyword: str | None = None,
        search_filter: MessageSearchFilter | None = None,
        before_seq: int | None = None,
        after_seq: int | None = None,
        message_ids: Sequence[str] | None = None,
        forward: bool = False,
        limit: int = 50,
    ) -> tuple[list[Message], bool, bool]: ...
    def select_around_window(
        self,
        room_id: str,
        channel_id: str,
        *,
        around_seq: int,
        visible_to_member_id: str | None = None,
        keyword: str | None = None,
        search_filter: MessageSearchFilter | None = None,
        limit: int = 50,
    ) -> tuple[list[Message], bool, bool]: ...
    def mark_deleted(
        self, room_id: str, channel_id: str, message_id: str, deleted_at: datetime
    ) -> bool: ...
    def mark_deleted_by_channel(
        self, room_id: str, channel_id: str, deleted_at: datetime
    ) -> int: ...
    def mark_deleted_without_deliveries(
        self, targets: Sequence[tuple[str, str, str]], deleted_at: datetime
    ) -> list[tuple[str, str, str]]: ...
    def visible_message_ids(
        self,
        room_id: str,
        channel_id: str,
        *,
        member_id: str | None = None,
        message_id: str | None = None,
    ) -> list[str]: ...
    def latest_seqs_excluding_publishers(
        self, pairs_and_excluded: Sequence[tuple[str, str, str]]
    ) -> dict[tuple[str, str], int]: ...
    def channels_with_messages_by_publishers_since(
        self, started_at: datetime, publisher_ids: Sequence[str]
    ) -> list[tuple[str, str]]: ...
