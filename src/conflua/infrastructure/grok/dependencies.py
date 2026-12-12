from collections.abc import Callable

from conflua.application.runtimes.ports import GrokRuntimeConfig
from conflua.infrastructure.acp.adapter import MODEL_CACHE_TTL_SECONDS, SUMMARY_CACHE_TTL_SECONDS
from conflua.infrastructure.grok.driver import GrokRuntimeAdapter


def create_grok_adapter(
    *,
    conflua_url: str,
    config_provider: Callable[[], GrokRuntimeConfig],
    model_cache_ttl_seconds: float = MODEL_CACHE_TTL_SECONDS,
    summary_cache_ttl_seconds: float = SUMMARY_CACHE_TTL_SECONDS,
) -> GrokRuntimeAdapter:
    return GrokRuntimeAdapter(
        conflua_url=conflua_url,
        config_provider=config_provider,
        model_cache_ttl_seconds=model_cache_ttl_seconds,
        summary_cache_ttl_seconds=summary_cache_ttl_seconds,
    )
