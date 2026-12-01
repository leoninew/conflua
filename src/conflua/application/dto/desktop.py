from dataclasses import dataclass
from typing import Literal

from conflua.domain.rooms.models import Message


@dataclass(frozen=True)
class ShutdownNotificationTarget:
    room_id: str
    agent_member_ids: tuple[str, ...]
    channel_id: str


@dataclass(frozen=True)
class PublishedExitNotification:
    room_id: str
    channel_id: str
    message: Message


@dataclass(frozen=True)
class DesktopExitSessionFailure:
    session_id: str
    code: str
    status: Literal["rejected", "unknown"]
