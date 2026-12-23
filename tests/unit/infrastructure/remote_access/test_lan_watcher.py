from __future__ import annotations

import logging
import threading
import time
from collections.abc import Sequence

import pytest

from conflua.application.dto.remote_access import LanInterface, LanListenerStatus
from conflua.infrastructure.remote_access.lan_watcher import LanInterfaceWatcher


def test_watcher_reconciles_on_interface_ip_drift_and_logs_transition(
    caplog: pytest.LogCaptureFixture,
) -> None:
    current_interfaces = [
        LanInterface("192.168.10.20", "en0", False),
        LanInterface("10.10.0.9", "utun0", True),
    ]
    current_status = LanListenerStatus("listening", listening_hosts=("192.168.10.20", "10.10.0.9"))
    reconciled_batches: list[list[LanInterface]] = []

    def reconcile(interfaces: Sequence[LanInterface]) -> LanListenerStatus:
        nonlocal current_status
        reconciled_batches.append(list(interfaces))
        hosts = tuple(item.host for item in interfaces)
        if hosts != current_status.listening_hosts:
            current_status = LanListenerStatus("listening", listening_hosts=hosts)
        return current_status

    watcher = LanInterfaceWatcher(
        is_enabled_fn=lambda: True,
        reconcile_fn=reconcile,
        get_status_fn=lambda: current_status,
        interfaces_fn=lambda: list(current_interfaces),
        interval_seconds=0.05,
    )

    with caplog.at_level(logging.INFO, logger="conflua.remote_access.lan_watcher"):
        # Unchanged interfaces -> no transition log
        assert watcher.poll_once() == LanListenerStatus(
            "listening", listening_hosts=("192.168.10.20", "10.10.0.9")
        )
        assert not [r for r in caplog.records if "reconciled" in r.message]

        # Simulate virtual interface IP drift: 10.10.0.9 -> 10.10.0.23
        current_interfaces = [
            LanInterface("192.168.10.20", "en0", False),
            LanInterface("10.10.0.23", "utun0", True),
        ]
        updated = watcher.poll_once()
        assert updated == LanListenerStatus(
            "listening", listening_hosts=("192.168.10.20", "10.10.0.23")
        )

    assert len(reconciled_batches) == 2
    assert any("10.10.0.9" in r.message and "10.10.0.23" in r.message for r in caplog.records)


def test_watcher_skips_poll_when_lan_disabled() -> None:
    enumerated = False
    reconciled = False

    def enum_ifaces() -> list[LanInterface]:
        nonlocal enumerated
        enumerated = True
        return []

    def reconcile(_: Sequence[LanInterface]) -> LanListenerStatus:
        nonlocal reconciled
        reconciled = True
        return LanListenerStatus("disabled")

    watcher = LanInterfaceWatcher(
        is_enabled_fn=lambda: False,
        reconcile_fn=reconcile,
        interfaces_fn=enum_ifaces,
        interval_seconds=0.05,
    )
    assert watcher.poll_once() is None
    assert not enumerated
    assert not reconciled


def test_watcher_survives_enumeration_errors_and_closes_promptly() -> None:
    attempts = 0
    recovered = threading.Event()

    def flaky_interfaces() -> list[LanInterface]:
        nonlocal attempts
        attempts += 1
        if attempts == 1:
            raise OSError("temporary interface lookup failure")
        return [LanInterface("10.10.0.23", "utun0", True)]

    def reconcile(interfaces: Sequence[LanInterface]) -> LanListenerStatus:
        recovered.set()
        return LanListenerStatus("listening", listening_hosts=tuple(i.host for i in interfaces))

    watcher = LanInterfaceWatcher(
        is_enabled_fn=lambda: True,
        reconcile_fn=reconcile,
        interfaces_fn=flaky_interfaces,
        interval_seconds=0.05,
    )
    watcher.start()
    try:
        assert recovered.wait(timeout=2.0)
        assert attempts >= 2
    finally:
        close_start = time.monotonic()
        watcher.close()
        assert (time.monotonic() - close_start) < 1.0
