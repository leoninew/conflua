import logging
from collections.abc import Callable
from threading import Event
from unittest.mock import Mock

import pytest

from conflua.application.members.service import MemberService
from conflua.infrastructure.dispatch.presence import MemberPresenceRunner


def test_receipts_during_scan_coalesce_and_wake_targeted_refresh() -> None:
    members = Mock(spec=MemberService)
    logger = logging.getLogger("tests.member-presence")
    runner = MemberPresenceRunner(members, logger, interval=300)
    scanning = Event()
    release = Event()
    inspected = Event()

    def scan(*_: object, full: bool) -> None:
        assert full
        scanning.set()
        release.wait(5)

    members.refresh_presence.side_effect = scan
    members.refresh_session_presence.side_effect = lambda *_: inspected.set()
    runner.start()
    try:
        assert scanning.wait(5)
        runner.request_refresh("target")
        runner.request_refresh("target")
        release.set()
        assert inspected.wait(5)
    finally:
        release.set()
        runner.close()
    members.refresh_presence.assert_called_once()
    members.refresh_session_presence.assert_called_once_with("target", logger)


def test_first_scan_retries_then_ticks_light_and_coalesces_full_requests(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    members = Mock(spec=MemberService)
    runner = MemberPresenceRunner(members, Mock())
    assert runner.interval == 30
    clock = Mock(return_value=0.0)
    monkeypatch.setattr("conflua.infrastructure.dispatch.presence.monotonic", clock)
    modes: list[bool] = []
    finished = Event()

    def scan(*_: object, full: bool) -> None:
        modes.append(full)
        if len(modes) == 1:
            raise RuntimeError("first scan failed")
        if len(modes) == 3:
            runner.request_refresh("covered")
            runner.request_full_refresh()
            runner.request_full_refresh()
        if len(modes) == 4:
            finished.set()

    def wait_for(predicate: Callable[[], bool], timeout: float) -> None:
        if not predicate():
            if len(modes) < 3:
                clock.return_value += timeout
            else:
                original_wait(predicate, timeout=timeout)

    original_wait = runner.condition.wait_for
    monkeypatch.setattr(runner.condition, "wait_for", wait_for)
    members.refresh_presence.side_effect = scan
    runner.start()
    try:
        assert finished.wait(5)
    finally:
        runner.close()
    assert modes == [True, True, False, True]
    members.refresh_session_presence.assert_not_called()
