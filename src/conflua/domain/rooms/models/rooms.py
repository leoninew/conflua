from dataclasses import dataclass, field
from datetime import datetime
from typing import Literal, Self

from pydantic import Field, model_validator

from conflua.domain.rooms.models.base import RoomModel

type AgentRuntime = Literal["codex", "antigravity", "grok", "claude"]
AGENT_RUNTIMES: tuple[AgentRuntime, ...] = ("codex", "antigravity", "grok", "claude")
type ChannelStatus = Literal["active", "archived"]
type ChannelListStatus = Literal["active", "archived", "all"]
CHANNEL_LIST_STATUSES: tuple[ChannelListStatus, ...] = ("active", "archived", "all")
RoomChangeKind = Literal[
    "room", "member", "session", "message", "message_deleted", "delivery", "clear", "task"
]


class Room(RoomModel):
    id: str
    name: str
    workspace_path: str
    raw_workspace_path: str
    description: str
    created_at: datetime | None = None
    archived_at: datetime | None = None
    repository_key: str | None = None


class Channel(RoomModel):
    id: str
    room_id: str
    name: str
    description: str = ""
    working_path: str
    is_default: bool
    status: ChannelStatus = "active"
    workspace_kind: Literal["existing", "worktree"] = "existing"
    branch: str | None = None
    base_branch: str | None = None
    base_commit: str | None = None
    created_at: datetime | None = None
    archived_at: datetime | None = None


class MemberGroup(RoomModel):
    id: str
    room_id: str
    channel_id: str
    name: str
    parent_group_id: str | None = None
    deleted_at: datetime | None = None


class Member(RoomModel):
    id: str
    kind: Literal["human", "agent"] = "agent"
    session_id: str | None
    group_id: str | None = None
    name: str
    initials: str
    presence: Literal["available", "busy", "offline", "unknown"]
    activity: str
    activity_source: str = "unknown"
    observed_at: datetime | None = None
    deleted_at: datetime | None = None

    @model_validator(mode="after")
    def validate_session(self) -> Self:
        if self.kind == "human" and self.session_id is not None:
            raise ValueError("Human members cannot bind a session")
        return self


class Session(RoomModel):
    id: str
    name: str
    provider: str
    runtime: AgentRuntime = "codex"
    model: str | None = None
    presence: Literal["available", "busy", "offline", "unknown"]
    observed_at: datetime | None = None
    can_rename: bool = Field(default_factory=lambda data: data["runtime"] == "codex")


@dataclass
class RoomState:
    room: Room
    channel_id: str
    working_path: str
    members: list[Member] = field(default_factory=list)
    sessions: list[Session] = field(default_factory=list)
