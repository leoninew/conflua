import os
from collections.abc import Mapping


def https_proxy_overrides(proxy: str) -> dict[str, str]:
    return {"HTTPS_PROXY": proxy, "https_proxy": proxy} if proxy else {}


def child_environment(overrides: Mapping[str, str] | None) -> dict[str, str] | None:
    return {**os.environ, **overrides} if overrides else None
