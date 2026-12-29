from __future__ import annotations

import os
from collections.abc import Mapping

_HOST_TERMINAL_STRIPPED_PREFIXES: tuple[str, ...] = ("ORCA_",)
_ORCA_TERM_PROGRAM_KEYS = frozenset({"TERM_PROGRAM", "TERM_PROGRAM_VERSION"})


def sanitize_host_terminal_env(base_env: Mapping[str, str] | None = None) -> dict[str, str]:
    """Strip host Orca terminal session env vars while preserving PATH and other settings."""
    source = os.environ if base_env is None else base_env
    is_orca_term = any(
        key.upper() == "TERM_PROGRAM" and value.strip().lower() == "orca"
        for key, value in source.items()
    )
    sanitized: dict[str, str] = {}
    for key, value in source.items():
        upper = key.upper()
        if upper.startswith(_HOST_TERMINAL_STRIPPED_PREFIXES):
            continue
        if is_orca_term and upper in _ORCA_TERM_PROGRAM_KEYS:
            continue
        sanitized[key] = value
    return sanitized


def https_proxy_overrides(proxy: str) -> dict[str, str]:
    return {"HTTPS_PROXY": proxy, "https_proxy": proxy} if proxy else {}


def child_environment(overrides: Mapping[str, str] | None = None) -> dict[str, str]:
    env = sanitize_host_terminal_env()
    if overrides:
        env.update(overrides)
    return env
