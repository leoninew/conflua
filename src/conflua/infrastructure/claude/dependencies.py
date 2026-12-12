from collections.abc import Callable
from pathlib import Path

from conflua.application.runtimes.ports import ClaudeRuntimeConfig, TerminalEventCallback
from conflua.infrastructure.claude.driver import CACHE_SECONDS, ClaudeRuntimeAdapter
from conflua.infrastructure.claude.terminal import ClaudeAnsiFormatter
from conflua.infrastructure.terminal.hub import SessionTerminalHub


def create_claude_adapter(
    *,
    conflua_url: str,
    config_provider: Callable[[], ClaudeRuntimeConfig],
    cache_ttl_seconds: float = CACHE_SECONDS,
    config_dir: Path | None = None,
) -> ClaudeRuntimeAdapter:
    return ClaudeRuntimeAdapter(
        conflua_url=conflua_url,
        config_provider=config_provider,
        cache_ttl_seconds=cache_ttl_seconds,
        config_dir=config_dir,
    )


def create_claude_terminal_formatter(hub: SessionTerminalHub) -> TerminalEventCallback:
    return ClaudeAnsiFormatter(hub)
