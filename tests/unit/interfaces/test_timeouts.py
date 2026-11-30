import pytest

from conflua.interfaces.timeouts import HttpTimeoutProfile, resolve_http_timeout


@pytest.mark.parametrize(
    ("profile", "seconds"),
    [
        (HttpTimeoutProfile.FAST, 15.0),
        (HttpTimeoutProfile.RUNTIME, 60.0),
        (HttpTimeoutProfile.BATCH_RUNTIME, 120.0),
    ],
)
def test_http_timeout_profile_defaults_and_overrides(
    profile: HttpTimeoutProfile, seconds: float
) -> None:
    assert resolve_http_timeout(profile) == seconds
    assert resolve_http_timeout(profile, 2.5) == 2.5
    assert resolve_http_timeout(profile, 180.0) == 180.0
