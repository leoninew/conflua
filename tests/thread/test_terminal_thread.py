from concurrent.futures import ThreadPoolExecutor
from queue import Empty
from threading import Barrier, Event
from unittest.mock import MagicMock, Mock

import pytest

from conflua.application.dto.terminal import AssistantDeltaEvent
from conflua.application.errors.terminal import (
    TerminalCapacityExceededError,
    TerminalUnavailableError,
)
from conflua.application.members.ports import MemberRepository
from conflua.application.persistence import Repositories
from conflua.application.rooms.ports import RoomRepository
from conflua.application.terminal.service import SessionTerminalService
from conflua.application.transactions import RepositoryScope
from conflua.domain.rooms.models import Member, Room
from conflua.infrastructure.terminal.hub import SessionTerminalHub

pytestmark = pytest.mark.thread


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


def test_event_snapshot_and_subscription_are_atomic_with_concurrent_append() -> None:
    hub = SessionTerminalHub()
    with ThreadPoolExecutor(max_workers=1) as pool:
        for index in range(50):
            session_id = f"ev-{index}"
            hub.append_event(
                session_id, AssistantDeltaEvent(turn_id="t1", item_id="a1", delta="before")
            )
            start = Barrier(2)

            def publish(start: Barrier, session_id: str) -> None:
                start.wait(timeout=2)
                hub.append_event(
                    session_id, AssistantDeltaEvent(turn_id="t1", item_id="a1", delta="during")
                )

            producer = pool.submit(publish, start, session_id)
            start.wait(timeout=2)
            subscriber = hub.subscribe_events(session_id)
            producer.result(timeout=2)
            hub.append_event(
                session_id, AssistantDeltaEvent(turn_id="t1", item_id="a1", delta="after")
            )

            seen = list(subscriber.initial_events)
            while True:
                try:
                    event = subscriber.get(timeout=0)
                except Empty:
                    break
                assert event is not None
                seen.append(event)

            assert [event.seq for event in seen] == [1, 2, 3]
            assert [event.delta for event in seen if isinstance(event, AssistantDeltaEvent)] == [
                "before",
                "during",
                "after",
            ]
            subscriber.close()


def test_close_all_wakes_waiting_consumers() -> None:
    hub = SessionTerminalHub()
    first = hub.subscribe("first")
    second = hub.subscribe("second")
    third = hub.subscribe_events("first")
    with ThreadPoolExecutor(max_workers=3) as pool:
        one = pool.submit(first.get, 2)
        two = pool.submit(second.get, 2)
        three = pool.submit(third.get, 2)
        hub.close_all()
        assert one.result(timeout=2) is None
        assert two.result(timeout=2) is None
        assert three.result(timeout=2) is None


def test_in_flight_prepare_reserves_capacity_and_cannot_open_after_shutdown() -> None:
    room = Room(
        id="conflua",
        name="Room",
        workspace_path="d:/project",
        raw_workspace_path="d:/project",
        description="",
    )
    member = Member(
        id="test-worker",
        kind="agent",
        session_id="test-worker-session",
        name="test-worker",
        initials="te",
        presence="available",
        activity="",
    )
    rooms = Mock(spec=RoomRepository)
    rooms.room.return_value = room
    members = Mock(spec=MemberRepository)
    members.get_member.return_value = member
    members.session_runtime.return_value = "codex"
    repositories = Mock(spec=Repositories)
    repositories.rooms = rooms
    repositories.members = members
    room_scope = MagicMock(spec=RepositoryScope)
    room_scope.read.return_value.__enter__.return_value = repositories
    room_scope.read.return_value.__exit__.return_value = None

    started = Event()
    release = Event()

    def prepare(session_id: str) -> None:
        assert session_id == "test-worker-session"
        started.set()
        assert release.wait(2)

    hub = SessionTerminalHub()
    service = SessionTerminalService(
        room_scope, hub, prepares={"codex": prepare}, max_subscriptions=1
    )
    args = (room.id, "channel-default", "test-worker")
    with ThreadPoolExecutor(max_workers=1) as pool:
        pending = pool.submit(service.open, *args)
        try:
            assert started.wait(2)
            with pytest.raises(TerminalCapacityExceededError):
                service.open(*args)
            service.close_all()
        finally:
            release.set()
        with pytest.raises(TerminalUnavailableError):
            pending.result(timeout=2)
