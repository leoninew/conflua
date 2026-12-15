from conflua.application.runtimes.ports import TerminalEventCallback
from conflua.infrastructure.acp.terminal import AcpEventNormalizer
from conflua.infrastructure.terminal.hub import MAX_SESSIONS, SessionTerminalHub


def create_acp_terminal_normalizer(
    hub: SessionTerminalHub,
    *,
    max_sessions: int = MAX_SESSIONS,
) -> TerminalEventCallback:
    return AcpEventNormalizer(hub, max_sessions=max_sessions)
