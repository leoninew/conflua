from conflua.application.runtimes.ports import TerminalEventCallback
from conflua.infrastructure.acp.terminal import AcpAnsiFormatter
from conflua.infrastructure.terminal.hub import MAX_SESSIONS, SessionTerminalHub


def create_acp_terminal_formatter(
    hub: SessionTerminalHub,
    *,
    max_sessions: int = MAX_SESSIONS,
) -> TerminalEventCallback:
    return AcpAnsiFormatter(hub, max_sessions=max_sessions)
