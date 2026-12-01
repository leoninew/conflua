from datetime import datetime
from typing import Literal, Self

from pydantic import ConfigDict, Field, field_validator, model_validator

from conflua.domain.rooms.models import CapabilityReference, MessageGroupMention, RoomModel
from conflua.domain.rooms.text import NulFreeText


class CatalogMember(RoomModel):
    id: str
    kind: Literal["human", "agent"]
    name: str
    group_id: str | None = None


class MemberCatalog(RoomModel):
    channel_id: str
    working_path: str
    room_id: str
    room_name: str
    room_description: str
    workspace_path: str
    member_id: str
    members: list[CatalogMember]


class ContextQuery(RoomModel):
    model_config = ConfigDict(extra="forbid")

    message_id: NulFreeText | None = Field(default=None, min_length=1, max_length=128)
    message_seq: int | None = Field(default=None, ge=1)
    keyword: NulFreeText | None = Field(default=None, min_length=1, max_length=200)
    before_seq: int | None = Field(default=None, ge=1)
    after_seq: int | None = Field(default=None, ge=0)
    limit: int = Field(default=50, ge=1, le=200)

    @field_validator("keyword")
    @classmethod
    def strip_keyword(cls, value: str | None) -> str | None:
        if value is None:
            return None
        value = value.strip()
        if not value:
            raise ValueError("Keyword cannot be blank")
        return value

    @model_validator(mode="after")
    def validate_selection(self) -> Self:
        if self.message_id is not None and self.message_seq is not None:
            raise ValueError("Choose either message_id or message_seq")
        if (self.message_id is not None or self.message_seq is not None) and any(
            value is not None
            for value in (
                self.keyword,
                self.before_seq,
                self.after_seq,
            )
        ):
            raise ValueError("Single message lookup cannot include filters or cursors")
        if self.before_seq is not None and self.after_seq is not None:
            raise ValueError("Choose one pagination direction")
        return self


class ContextMessage(RoomModel):
    id: str
    seq: int
    sender_id: str
    sender_name: str
    content: str
    capabilities: tuple[CapabilityReference, ...] = ()
    mentioned_member_ids: list[str]
    mentioned_group_ids: list[str] = []
    group_mentions: list[MessageGroupMention] = []
    reply_to_message_id: str | None
    created_at: datetime


class ContextResult(RoomModel):
    query_id: str | None
    messages: list[ContextMessage]
    has_more: bool
    next_before_seq: int | None
    next_after_seq: int | None
