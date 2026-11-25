from dataclasses import dataclass
from typing import Self

from pydantic import ConfigDict, Field, field_validator, model_validator

from conflua.domain.rooms.inline_skills import inline_skills, without_inline_skills
from conflua.domain.rooms.models import CapabilityReference, Message, RoomModel

MAX_MESSAGE_CONTENT_LENGTH = 6000


def validate_message_content(content: str, skill_ids: set[str]) -> None:
    inline = inline_skills(content)
    if any(reference.id not in skill_ids for reference in inline):
        raise ValueError("Inline skill requires a matching capability reference")
    if not without_inline_skills(content).strip() and not inline:
        raise ValueError("Message content cannot be blank")


@dataclass(frozen=True)
class CodexQueueTarget:
    session_id: str
    submission_id: str | None


class MessagePage(RoomModel):
    messages: list[Message]
    has_more: bool
    next_before_seq: int | None
    has_newer: bool


class MessageUpdatesQuery(RoomModel):
    model_config = ConfigDict(extra="forbid")

    message_ids: list[str] = Field(max_length=200)
    retained_ids: list[str] = Field(default_factory=list, max_length=200)
    member_id: str | None = None
    keyword: str | None = Field(default=None, max_length=200)


class MessageQueuePage(RoomModel):
    messages: list[Message]
    total_messages: int
    has_more: bool
    next_before_seq: int | None


class CodexQueueClearResult(RoomModel):
    deleted: int = 0
    not_found: int = 0
    rejected: int = 0
    unknown: int = 0
    without_receipt: int = 0


class ClearedMessageQueue(RoomModel):
    removed_messages: int
    codex_queue: CodexQueueClearResult | None = None


class CreateMessage(RoomModel):
    model_config = ConfigDict(extra="forbid")

    publication_id: str = Field(min_length=1, max_length=128, pattern=r"^[A-Za-z0-9_-]+$")
    content: str = Field(min_length=1, max_length=MAX_MESSAGE_CONTENT_LENGTH)
    capabilities: list[CapabilityReference] = Field(default_factory=list, max_length=100)
    mentioned_member_ids: list[str] = Field(default_factory=list)
    reply_to_message_id: str | None = None

    @field_validator("content")
    @classmethod
    def strip_content(cls, content: str) -> str:
        content = content.strip()
        if not content:
            raise ValueError("Message content cannot be blank")
        return content

    @model_validator(mode="after")
    def require_targets(self) -> Self:
        skills = {reference.id for reference in self.capabilities if reference.type == "skill"}
        validate_message_content(self.content, skills)
        if not self.mentioned_member_ids:
            raise ValueError("Message requires a directly mentioned member")
        return self
