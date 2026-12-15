from collections.abc import Callable

from conflua.application.runtimes.ports import CodexRuntimeConfig
from conflua.domain.rooms.names import DEFAULT_SESSION_NAME_MAX_LENGTH
from conflua.infrastructure.codex.driver import CodexDriver as CodexDriver
from conflua.infrastructure.codex.processes import (
    running_session_ids as running_codex_session_ids,
)
from conflua.infrastructure.codex.rpc import restart_codex_daemon as restart_codex_daemon
from conflua.infrastructure.codex.terminal import (
    CodexEventNormalizer as CodexEventNormalizer,
)
from conflua.infrastructure.codex.terminal import CodexTerminalBridge
from conflua.infrastructure.terminal.hub import MAX_SESSION_BYTES, MAX_SESSIONS, SessionTerminalHub

__all__ = [
    "CodexDriver",
    "CodexEventNormalizer",
    "CodexTerminalBridge",
    "create_codex_driver",
    "create_codex_terminal_bridge",
    "restart_codex_daemon",
    "running_codex_session_ids",
]


def create_codex_driver(
    command: list[str],
    timeout: float,
    *,
    config_provider: Callable[[], CodexRuntimeConfig] | None = None,
    persistent: bool = False,
    on_activity_change: Callable[[str], None] | None = None,
    session_name_max_length: int = DEFAULT_SESSION_NAME_MAX_LENGTH,
) -> CodexDriver:
    return CodexDriver(
        command,
        timeout,
        config_provider=config_provider,
        persistent=persistent,
        on_activity_change=on_activity_change,
        session_name_max_length=session_name_max_length,
    )


def create_codex_terminal_bridge(
    driver: CodexDriver,
    hub: SessionTerminalHub,
    *,
    max_sessions: int = MAX_SESSIONS,
    max_session_bytes: int = MAX_SESSION_BYTES,
) -> CodexTerminalBridge:
    return CodexTerminalBridge(
        driver,
        hub,
        max_sessions=max_sessions,
        max_session_bytes=max_session_bytes,
    )
