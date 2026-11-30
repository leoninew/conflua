from enum import StrEnum
from typing import Final


class HttpTimeoutProfile(StrEnum):
    FAST = "fast"
    RUNTIME = "runtime"
    BATCH_RUNTIME = "batch_runtime"


HTTP_TIMEOUT_SECONDS: Final[dict[HttpTimeoutProfile, float]] = {
    HttpTimeoutProfile.FAST: 15.0,
    HttpTimeoutProfile.RUNTIME: 60.0,
    HttpTimeoutProfile.BATCH_RUNTIME: 120.0,
}


def resolve_http_timeout(profile: HttpTimeoutProfile, override: float | None = None) -> float:
    return HTTP_TIMEOUT_SECONDS[profile] if override is None else override
