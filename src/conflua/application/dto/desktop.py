from dataclasses import dataclass
from typing import Literal


@dataclass(frozen=True)
class ShutdownNotificationTarget:
    room_id: str
    agent_member_ids: tuple[str, ...]
    channel_id: str


@dataclass(frozen=True)
class DesktopExitSessionFailure:
    session_id: str
    code: str
    status: Literal["rejected", "unknown"]
