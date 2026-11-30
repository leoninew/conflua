from collections.abc import Sequence
from datetime import datetime
from typing import Protocol

from conflua.domain.rooms.models import AgentRuntime, Member, MemberGroup, Session


class GroupRepository(Protocol):
    def list_groups(
        self, room_id: str, channel_id: str, *, include_deleted: bool = False
    ) -> list[MemberGroup]: ...
    def save_group(self, group: MemberGroup) -> None: ...


class MemberRepository(Protocol):
    def list_members(
        self, room_id: str, channel_id: str, *, include_deleted: bool = False
    ) -> list[Member]: ...
    def list_sessions(self, room_id: str, channel_id: str) -> list[Session]: ...
    def get_member(self, room_id: str, channel_id: str, member_id: str) -> Member | None: ...
    def member_names(
        self, room_id: str, channel_id: str, member_ids: Sequence[str]
    ) -> dict[str, str]: ...
    def human_member_ids(
        self, pairs: Sequence[tuple[str, str]] | None = None
    ) -> dict[tuple[str, str], str]: ...
    def active_agent_members(
        self, pairs: Sequence[tuple[str, str]]
    ) -> dict[tuple[str, str], list[str]]: ...
    def has_active_agent_sessions(self, pairs: Sequence[tuple[str, str]]) -> bool: ...
    def active_agent_session_ids(self, pairs: Sequence[tuple[str, str]]) -> list[str]: ...
    def active_bindings_in_room(self, room_id: str) -> list[tuple[str, str, str]]: ...
    def all_active_bindings(self) -> list[tuple[str, str, str, str, str]]: ...
    def session_runtime(self, session_id: str) -> AgentRuntime | None: ...
    def session_runtimes(self, session_ids: Sequence[str]) -> dict[str, AgentRuntime]: ...
    def save_members(
        self,
        room_id: str,
        channel_id: str,
        members: Sequence[Member],
        original: Sequence[Member],
    ) -> list[str]: ...
    def save_sessions(
        self,
        room_id: str,
        sessions: Sequence[Session],
        original: Sequence[Session],
    ) -> list[str]: ...
    def save_observation(
        self,
        room_id: str,
        channel_id: str,
        member_id: str,
        session_id: str,
        presence: str,
        activity: str,
        observed_at: datetime,
        session_name: str | None,
        *,
        refresh_cutoff: datetime,
        activity_source: str = "codex",
        session_model: str | None = None,
    ) -> tuple[bool, bool]: ...
    def update_session_model(self, room_id: str, session_id: str, model: str | None) -> bool: ...
    def update_session_name(self, session_id: str, name: str) -> list[str]: ...
    def mark_agents_deleted(
        self, room_id: str, *, channel_id: str | None = None, deleted_at: datetime
    ) -> None: ...
