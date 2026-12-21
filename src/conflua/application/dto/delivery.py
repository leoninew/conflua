from collections.abc import Mapping
from dataclasses import dataclass

from conflua.domain.rooms.inline_skills import message_text
from conflua.domain.rooms.models import (
    CapabilityReference,
    Delivery,
    Message,
    Room,
)


@dataclass(frozen=True)
class DeliveryImage:
    media_type: str
    path: str


@dataclass(frozen=True)
class QueueRequest:
    text: str
    workspace_path: str
    capabilities: tuple[CapabilityReference, ...] = ()
    images: tuple[DeliveryImage, ...] = ()
    body_template: str | None = None
    metadata_line: str | None = None
    inline_skill_ids: frozenset[str] = frozenset()

    def render_text(
        self,
        *,
        skill_prefix: str = "/",
        skill_names: Mapping[str, str] | None = None,
    ) -> str:
        if self.body_template is None:
            return self.text
        content = message_text(
            self.body_template,
            self.capabilities,
            skill_prefix=skill_prefix,
            skill_names=skill_names,
        )
        if self.metadata_line:
            return f"{content}\n\n{self.metadata_line}" if content else self.metadata_line
        return content


@dataclass(frozen=True)
class QueueReceipt:
    id: str
    metadata: dict[str, object]
    note: str | None = None


@dataclass(frozen=True)
class SteerReceipt:
    turn_id: str


@dataclass(frozen=True)
class DirectReceipt:
    item_id: str
    turn_id: str
    note: str | None = None


@dataclass(frozen=True)
class QueueEntry:
    id: str
    client_message_id: str | None


@dataclass(frozen=True)
class QueueHead:
    id: str
    client_message_id: str | None


@dataclass(frozen=True)
class ReceivedInput:
    client_message_id: str
    item_id: str
    turn_id: str


@dataclass(frozen=True)
class InputPage:
    inputs: tuple[ReceivedInput, ...]
    next_cursor: str | None


@dataclass(frozen=True)
class QueuedInput:
    client_message_id: str
    receipt: QueueReceipt


@dataclass(frozen=True)
class QueuePage:
    inputs: tuple[QueuedInput, ...]
    next_cursor: str | None


@dataclass(frozen=True)
class ClaimedDelivery:
    room_id: str
    room: Room
    message: Message
    delivery: Delivery
    channel_id: str
    working_path: str
    target_member_name: str
    attempt_count: int = 1
    reply_to_message_seq: int | None = None


@dataclass(frozen=True)
class DeliveryOutcome:
    work: ClaimedDelivery
    delivery: Delivery | None = None
    retry_reason: str | None = None


@dataclass(frozen=True)
class ActivationWork:
    session_id: str
    client_message_id: str
    queued_submission_id: str
