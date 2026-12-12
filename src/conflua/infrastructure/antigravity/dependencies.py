from collections.abc import Callable, Sequence

from conflua.application.runtimes.ports import AntigravityRuntimeConfig
from conflua.infrastructure.acp.adapter import MODEL_CACHE_TTL_SECONDS
from conflua.infrastructure.antigravity.driver import AntigravityRuntimeAdapter


def create_antigravity_adapter(
    command: Sequence[str],
    timeout: float,
    *,
    conflua_url: str,
    config_provider: Callable[[], AntigravityRuntimeConfig] | None = None,
    on_activity_change: Callable[[str], None] | None = None,
    model_cache_ttl_seconds: float = MODEL_CACHE_TTL_SECONDS,
) -> AntigravityRuntimeAdapter:
    return AntigravityRuntimeAdapter(
        command,
        timeout,
        conflua_url=conflua_url,
        config_provider=config_provider,
        on_activity_change=on_activity_change,
        model_cache_ttl_seconds=model_cache_ttl_seconds,
    )


def create_local_antigravity_adapter(
    command: Sequence[str],
    timeout: float,
) -> AntigravityRuntimeAdapter:
    return AntigravityRuntimeAdapter(command, timeout, conflua_url=None)
