from typing import Literal

from pydantic import ConfigDict, Field, field_validator

from conflua.application.dto.groups import MemberGroupNode
from conflua.application.dto.messages import MessagePage
from conflua.domain.rooms.models import Member, Room, RoomChangeKind, RoomModel, Session
from conflua.domain.rooms.text import NulFreeText


class SessionChannel(RoomModel):
    id: str
    name: str
    is_default: bool = False
    workspace_kind: Literal["existing", "worktree"] = "existing"


class RoomSession(Session):
    joined_channels: list[SessionChannel] = Field(default_factory=list)


class ChannelMessageHead(RoomModel):
    room_id: str
    channel_id: str
    latest_seq: int
    seen_seq: int = 0


class RoomSummary(RoomModel):
    total_messages: int
    queued_count: int
    received_count: int = 0
    pending_count: int = 0
    submitting_count: int = 0
    rejected_count: int = 0
    unknown_count: int = 0


class RoomActivity(RoomModel):
    summary: RoomSummary
    event_id: int


class RoomMetadata(RoomActivity):
    room: Room
    groups: list[MemberGroupNode] = Field(default_factory=list)
    members: list[Member]
    sessions: list[RoomSession]


class RoomSnapshot(RoomMetadata, MessagePage):
    pass


class ClearedRoom(RoomModel):
    removed_messages: int
    removed_members: int
    metadata: RoomMetadata


class RoomEvent(RoomModel):
    event_id: int
    kind: RoomChangeKind
    entity_id: str
    message_id: str | None


class RoomEventPage(RoomModel):
    events: list[RoomEvent]
    next_event_id: int
    has_more: bool
    resync_required: bool


class CreateRoom(RoomModel):
    name: NulFreeText = Field(min_length=1, max_length=80)
    workspace_path: NulFreeText = Field(min_length=1, max_length=500)

    @field_validator("name")
    @classmethod
    def strip_required(cls, value: str) -> str:
        value = value.strip()
        if not value:
            raise ValueError("Field cannot be blank")
        return value


class UpdateRoom(RoomModel):
    model_config = ConfigDict(extra="forbid")

    name: NulFreeText = Field(min_length=1, max_length=80)
    workspace_path: NulFreeText | None = Field(default=None, min_length=1, max_length=500)

    @field_validator("name")
    @classmethod
    def strip_required(cls, value: str) -> str:
        value = value.strip()
        if not value:
            raise ValueError("Field cannot be blank")
        return value
