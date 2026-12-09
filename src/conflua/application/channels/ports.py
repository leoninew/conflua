from collections.abc import Mapping, Sequence
from datetime import datetime
from typing import Protocol

from conflua.domain.rooms.models import Channel, ChannelListStatus


class ChannelRepository(Protocol):
    def default_channel_id(self, room_id: str) -> str: ...
    def room_id_for_channel(self, channel_id: str) -> str: ...
    def channel_exists(self, room_id: str, channel_id: str) -> bool: ...
    def find_channel(
        self, room_id: str, channel_id: str, *, workspace_path: str
    ) -> Channel | None: ...
    def channel(self, room_id: str, channel_id: str, *, workspace_path: str) -> Channel: ...
    def working_path(self, room_id: str, channel_id: str, *, workspace_path: str) -> str: ...
    def list_active(
        self,
        room_id: str,
        *,
        workspace_path: str,
        keyword: str | None = None,
        limit: int | None = None,
        offset: int = 0,
    ) -> list[Channel]: ...
    def list_archived(
        self,
        room_id: str,
        *,
        workspace_path: str,
        keyword: str | None = None,
        limit: int | None = None,
        offset: int = 0,
    ) -> list[Channel]: ...
    def count_archived(self, room_id: str, *, keyword: str | None = None) -> int: ...
    def count_by_status(
        self,
        room_id: str,
        *,
        status: ChannelListStatus = "active",
        keyword: str | None = None,
    ) -> int: ...
    def list_by_status(
        self,
        room_id: str,
        *,
        workspace_path: str,
        status: ChannelListStatus = "active",
        keyword: str | None = None,
        limit: int | None = None,
        offset: int = 0,
    ) -> list[Channel]: ...
    def list_active_for_rooms(self, room_workspaces: Mapping[str, str]) -> list[Channel]: ...
    def active_channel_ids(self, room_ids: Sequence[str] | None = None) -> set[tuple[str, str]]: ...
    def active_names(self, room_id: str, *, exclude_channel_id: str | None = None) -> list[str]: ...
    def worktree_paths(self) -> list[str]: ...
    def insert(self, channel: Channel) -> None: ...
    def save(self, channel: Channel) -> None: ...
    def mark_deleted(self, room_id: str, channel_id: str, deleted_at: datetime) -> None: ...
    def mark_room_deleted(self, room_id: str, deleted_at: datetime) -> None: ...


class ChannelQueries(Protocol):
    def channels(
        self,
        room_id: str,
        status: ChannelListStatus = "active",
        *,
        keyword: str | None = None,
        limit: int | None = None,
        offset: int = 0,
    ) -> list[Channel]: ...
    def channels_summary(
        self,
        room_id: str,
        status: ChannelListStatus = "active",
        *,
        keyword: str | None = None,
        limit: int | None = None,
        offset: int = 0,
    ) -> tuple[list[Channel], int]: ...
    def channel(self, room_id: str, channel_id: str) -> Channel: ...
    def resolve_room_id(self, channel_id: str) -> str: ...


class WorktreeDriver(Protocol):
    def inspect(self, source: str) -> str: ...
    def available(self, source: str, path: str, branch: str) -> None: ...
    def create(self, source: str, path: str, branch: str, commit: str) -> None: ...
    def verify(self, source: str, path: str, branch: str, commit: str) -> None: ...
