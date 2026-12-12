from conflua.infrastructure.terminal.hub import (
    MAX_SESSION_BYTES,
    MAX_SESSIONS,
    SUBSCRIBER_QUEUE_SIZE,
)
from conflua.infrastructure.terminal.hub import (
    SessionTerminalHub as SessionTerminalHub,
)

__all__ = ["SessionTerminalHub", "create_terminal_hub"]


def create_terminal_hub(
    *,
    max_session_bytes: int = MAX_SESSION_BYTES,
    max_sessions: int = MAX_SESSIONS,
    subscriber_queue_size: int = SUBSCRIBER_QUEUE_SIZE,
) -> SessionTerminalHub:
    return SessionTerminalHub(
        max_session_bytes=max_session_bytes,
        max_sessions=max_sessions,
        subscriber_queue_size=subscriber_queue_size,
    )
