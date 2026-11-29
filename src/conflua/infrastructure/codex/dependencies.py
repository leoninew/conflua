from collections.abc import Callable

from conflua.application.capabilities.ports import CapabilityDriver
from conflua.application.delivery.ports import DeliveryDriver
from conflua.application.members.sessions import SessionDriver
from conflua.application.runtimes.ports import CodexRuntimeConfig
from conflua.domain.rooms.names import DEFAULT_SESSION_NAME_MAX_LENGTH
from conflua.infrastructure.codex.driver import CodexDriver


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


def create_session_driver(
    command: list[str],
    timeout: float,
    *,
    config_provider: Callable[[], CodexRuntimeConfig] | None = None,
    session_name_max_length: int = DEFAULT_SESSION_NAME_MAX_LENGTH,
) -> SessionDriver:
    return create_codex_driver(
        command,
        timeout,
        config_provider=config_provider,
        session_name_max_length=session_name_max_length,
    )


def create_queue_driver(
    command: list[str],
    timeout: float,
    *,
    config_provider: Callable[[], CodexRuntimeConfig] | None = None,
) -> DeliveryDriver:
    return create_codex_driver(command, timeout, config_provider=config_provider)


def create_capability_driver(
    command: list[str],
    timeout: float,
    *,
    config_provider: Callable[[], CodexRuntimeConfig] | None = None,
) -> CapabilityDriver:
    return create_codex_driver(command, timeout, config_provider=config_provider)
