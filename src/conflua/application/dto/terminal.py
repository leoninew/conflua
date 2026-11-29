from dataclasses import dataclass

from conflua.application.terminal.ports import TerminalSubscription
from conflua.domain.rooms.models import AgentRuntime


@dataclass(frozen=True)
class OpenedMemberTerminal:
    session_id: str
    runtime: AgentRuntime
    subscription: TerminalSubscription
