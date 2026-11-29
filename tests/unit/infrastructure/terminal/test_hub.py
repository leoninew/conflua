from concurrent.futures import ThreadPoolExecutor
from queue import Empty
from threading import Barrier

import pytest

from conflua.infrastructure.terminal.hub import (
    MAX_SESSION_BYTES,
    MAX_SESSIONS,
    SUBSCRIBER_QUEUE_SIZE,
    SessionTerminalHub,
)


def test_snapshot_and_subscription_are_atomic_with_concurrent_append() -> None:
    hub = SessionTerminalHub()
    with ThreadPoolExecutor(max_workers=1) as pool:
        for index in range(50):
            session_id = str(index)
            hub.append(session_id, b"before")
            start = Barrier(2)

            def publish(start: Barrier, session_id: str) -> None:
                start.wait(timeout=2)
                hub.append(session_id, b"during")

            producer = pool.submit(publish, start, session_id)
            start.wait(timeout=2)
            subscriber = hub.subscribe(session_id)
            producer.result(timeout=2)
            hub.append(session_id, b"after")
            if subscriber.initial_bytes == b"before":
                assert subscriber.get(timeout=0) == b"during"
            else:
                assert subscriber.initial_bytes == b"beforeduring"
            assert subscriber.get(timeout=0) == b"after"
            with pytest.raises(Empty):
                subscriber.get(timeout=0)
            subscriber.close()


def test_buffer_limit_and_seed_priority() -> None:
    hub = SessionTerminalHub()
    subscriber = hub.subscribe("seeded")
    assert subscriber.initial_bytes == b""
    assert not hub.has_buffer("seeded")
    assert hub.seed_if_empty("seeded", b"history")
    assert subscriber.get(timeout=0) == b"history"
    assert not hub.seed_if_empty("seeded", b"duplicate")
    hub.append("seeded", b"live")
    assert hub.subscribe("seeded").initial_bytes == b"historylive"

    chunk = b"z" * (MAX_SESSION_BYTES // 2)
    hub.append("live", b"old")
    hub.append("live", chunk)
    hub.append("live", chunk)
    assert hub.subscribe("live").initial_bytes == chunk + chunk
    assert not hub.seed_if_empty("live", b"late history")
    hub.append("live", b"discard this prefix" + b"n" * MAX_SESSION_BYTES)
    assert hub.subscribe("live").initial_bytes == b"n" * MAX_SESSION_BYTES


def test_lru_keeps_active_and_recently_accessed_buffers() -> None:
    hub = SessionTerminalHub()
    hub.append("active", b"pinned")
    subscriber = hub.subscribe("active")
    for index in range(MAX_SESSIONS - 1):
        hub.append(str(index), b"old")
    assert hub.has_buffer("0")
    hub.append("new", b"new")
    assert hub.has_buffer("active")
    assert hub.has_buffer("0")
    assert not hub.has_buffer("1")
    assert hub.has_buffer("new")
    subscriber.close()


def test_slow_subscriber_keeps_newest_frames_and_full_queue_can_close() -> None:
    hub = SessionTerminalHub()
    slow = hub.subscribe("session")
    fast = hub.subscribe("session")
    for index in range(SUBSCRIBER_QUEUE_SIZE + 10):
        frame = str(index).encode()
        hub.append("session", frame)
        assert fast.get(timeout=0) == frame

    for index in range(10, SUBSCRIBER_QUEUE_SIZE + 10):
        assert slow.get(timeout=0) == str(index).encode()

    for index in range(SUBSCRIBER_QUEUE_SIZE):
        hub.append("session", str(index).encode())
    slow.close()
    slow.close()
    assert slow.get(timeout=0) is None
    hub.close_all()
    assert fast.get(timeout=0) is None
    assert fast.get(timeout=0) is None


def test_close_all_wakes_waiting_consumers() -> None:
    hub = SessionTerminalHub()
    first = hub.subscribe("first")
    second = hub.subscribe("second")
    with ThreadPoolExecutor(max_workers=2) as pool:
        one = pool.submit(first.get, 2)
        two = pool.submit(second.get, 2)
        hub.close_all()
        assert one.result(timeout=2) is None
        assert two.result(timeout=2) is None
