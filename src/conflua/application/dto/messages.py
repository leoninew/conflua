from collections.abc import Sequence
from dataclasses import dataclass
from datetime import UTC, datetime
from typing import Self

from pydantic import ConfigDict, Field, field_validator, model_validator

from conflua.domain.rooms.errors import RoomInputError
from conflua.domain.rooms.models import CapabilityReference, Message, RoomModel
from conflua.domain.rooms.rules import validate_message_content
from conflua.domain.rooms.text import NulFreeText

MAX_MESSAGE_CONTENT_LENGTH = 6000
MAX_SEARCH_FILTER_ITEMS = 20
MAX_SEARCH_FILTER_ITEM_LENGTH = 200


def _normalize_filter_values(values: Sequence[str] | None, *, field_name: str) -> tuple[str, ...]:
    if not values:
        return ()
    normalized: list[str] = []
    seen: set[str] = set()
    for raw in values:
        cleaned = raw.strip()
        if not cleaned:
            continue
        if len(cleaned) > MAX_SEARCH_FILTER_ITEM_LENGTH:
            raise RoomInputError(
                f"{field_name} 单项最多 {MAX_SEARCH_FILTER_ITEM_LENGTH} 字符",
                code="validation_error",
            )
        if cleaned not in seen:
            seen.add(cleaned)
            normalized.append(cleaned)
    if len(normalized) > MAX_SEARCH_FILTER_ITEMS:
        raise RoomInputError(
            f"{field_name} 最多指定 {MAX_SEARCH_FILTER_ITEMS} 项",
            code="validation_error",
        )
    return tuple(normalized)


def _normalize_utc(value: datetime | None) -> datetime | None:
    if value is None:
        return None
    if value.tzinfo is None:
        return value.replace(tzinfo=UTC)
    return value.astimezone(UTC)


@dataclass(frozen=True)
class MessageSearchFilter:
    sender_ids: tuple[str, ...] = ()
    exclude_sender_ids: tuple[str, ...] = ()
    recipient_ids: tuple[str, ...] = ()
    exclude_recipient_ids: tuple[str, ...] = ()
    group_ids: tuple[str, ...] = ()
    exclude_group_ids: tuple[str, ...] = ()
    group_names: tuple[str, ...] = ()
    exclude_group_names: tuple[str, ...] = ()
    terms: tuple[str, ...] = ()
    exclude_terms: tuple[str, ...] = ()
    created_after: datetime | None = None
    created_before: datetime | None = None
    seq_min: int | None = None
    seq_max: int | None = None
    has_reply: bool | None = None
    has_code: bool | None = None
    has_image: bool | None = None

    def is_empty(self) -> bool:
        return not (
            self.sender_ids
            or self.exclude_sender_ids
            or self.recipient_ids
            or self.exclude_recipient_ids
            or self.group_ids
            or self.exclude_group_ids
            or self.group_names
            or self.exclude_group_names
            or self.terms
            or self.exclude_terms
            or self.created_after is not None
            or self.created_before is not None
            or self.seq_min is not None
            or self.seq_max is not None
            or self.has_reply is not None
            or self.has_code is not None
            or self.has_image is not None
        )


def validate_message_search_filter(search_filter: MessageSearchFilter) -> MessageSearchFilter:
    normalized = MessageSearchFilter(
        sender_ids=_normalize_filter_values(search_filter.sender_ids, field_name="sender_id"),
        exclude_sender_ids=_normalize_filter_values(
            search_filter.exclude_sender_ids, field_name="exclude_sender_id"
        ),
        recipient_ids=_normalize_filter_values(
            search_filter.recipient_ids, field_name="recipient_id"
        ),
        exclude_recipient_ids=_normalize_filter_values(
            search_filter.exclude_recipient_ids, field_name="exclude_recipient_id"
        ),
        group_ids=_normalize_filter_values(search_filter.group_ids, field_name="group_id"),
        exclude_group_ids=_normalize_filter_values(
            search_filter.exclude_group_ids, field_name="exclude_group_id"
        ),
        group_names=_normalize_filter_values(search_filter.group_names, field_name="group_name"),
        exclude_group_names=_normalize_filter_values(
            search_filter.exclude_group_names, field_name="exclude_group_name"
        ),
        terms=_normalize_filter_values(search_filter.terms, field_name="term"),
        exclude_terms=_normalize_filter_values(
            search_filter.exclude_terms, field_name="exclude_term"
        ),
        created_after=_normalize_utc(search_filter.created_after),
        created_before=_normalize_utc(search_filter.created_before),
        seq_min=search_filter.seq_min,
        seq_max=search_filter.seq_max,
        has_reply=search_filter.has_reply,
        has_code=search_filter.has_code,
        has_image=search_filter.has_image,
    )
    if normalized.seq_min is not None and normalized.seq_min < 1:
        raise RoomInputError("seq_min 必须大于等于 1", code="validation_error")
    if normalized.seq_max is not None and normalized.seq_max < 1:
        raise RoomInputError("seq_max 必须大于等于 1", code="validation_error")
    if (
        normalized.seq_min is not None
        and normalized.seq_max is not None
        and normalized.seq_min > normalized.seq_max
    ):
        raise RoomInputError("seq_min 不能大于 seq_max", code="validation_error")
    if (
        normalized.created_after is not None
        and normalized.created_before is not None
        and normalized.created_after >= normalized.created_before
    ):
        raise RoomInputError("after 必须早于 before", code="validation_error")
    return normalized


def build_message_search_filter(
    *,
    sender_ids: Sequence[str] | None = None,
    exclude_sender_ids: Sequence[str] | None = None,
    recipient_ids: Sequence[str] | None = None,
    exclude_recipient_ids: Sequence[str] | None = None,
    group_ids: Sequence[str] | None = None,
    exclude_group_ids: Sequence[str] | None = None,
    group_names: Sequence[str] | None = None,
    exclude_group_names: Sequence[str] | None = None,
    terms: Sequence[str] | None = None,
    exclude_terms: Sequence[str] | None = None,
    created_after: datetime | None = None,
    created_before: datetime | None = None,
    seq_min: int | None = None,
    seq_max: int | None = None,
    has_reply: bool | None = None,
    has_code: bool | None = None,
    has_image: bool | None = None,
) -> MessageSearchFilter | None:
    candidate = validate_message_search_filter(
        MessageSearchFilter(
            sender_ids=tuple(sender_ids or ()),
            exclude_sender_ids=tuple(exclude_sender_ids or ()),
            recipient_ids=tuple(recipient_ids or ()),
            exclude_recipient_ids=tuple(exclude_recipient_ids or ()),
            group_ids=tuple(group_ids or ()),
            exclude_group_ids=tuple(exclude_group_ids or ()),
            group_names=tuple(group_names or ()),
            exclude_group_names=tuple(exclude_group_names or ()),
            terms=tuple(terms or ()),
            exclude_terms=tuple(exclude_terms or ()),
            created_after=created_after,
            created_before=created_before,
            seq_min=seq_min,
            seq_max=seq_max,
            has_reply=has_reply,
            has_code=has_code,
            has_image=has_image,
        )
    )
    return None if candidate.is_empty() else candidate


@dataclass(frozen=True)
class CodexQueueTarget:
    session_id: str
    submission_id: str | None


class MessagePage(RoomModel):
    messages: list[Message]
    has_more: bool
    next_before_seq: int | None
    has_newer: bool
    next_after_seq: int | None = None


class MessageUpdatesQuery(RoomModel):
    model_config = ConfigDict(extra="forbid")

    message_ids: list[NulFreeText] = Field(max_length=200)
    retained_ids: list[NulFreeText] = Field(default_factory=list, max_length=200)
    member_id: NulFreeText | None = None
    keyword: NulFreeText | None = Field(default=None, max_length=200)


class QueueClearQuery(RoomModel):
    model_config = ConfigDict(extra="forbid")

    member_id: NulFreeText | None = None
    clear_codex: bool = False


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
    content: NulFreeText = Field(min_length=1)
    capabilities: list[CapabilityReference] = Field(default_factory=list, max_length=100)
    mentioned_member_ids: list[NulFreeText] = Field(default_factory=list)
    mentioned_group_ids: list[NulFreeText] = Field(default_factory=list)
    reply_to_message_id: NulFreeText | None = None
    reply_to_message_seq: int | None = Field(default=None, ge=1)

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
        if not self.mentioned_member_ids and not self.mentioned_group_ids:
            raise ValueError("Message requires a directly mentioned member or group")
        if self.reply_to_message_id is not None and self.reply_to_message_seq is not None:
            raise ValueError("Choose either reply_to_message_id or reply_to_message_seq")
        return self
