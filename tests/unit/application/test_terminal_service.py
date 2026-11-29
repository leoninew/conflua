from concurrent.futures import ThreadPoolExecutor
from datetime import UTC, datetime
from threading import Event
from unittest.mock import MagicMock, Mock

import pytest

from conflua.application.errors.terminal import (
    MemberTerminalUnsupportedError,
    TerminalCapacityExceededError,
    TerminalUnavailableError,
)
from conflua.application.terminal.service import SessionTerminalService
from conflua.domain.rooms.errors import RoomNotFoundError
from conflua.domain.rooms.models import RoomState
from conflua.infrastructure.terminal.hub import SessionTerminalHub


def test_open_resolves_binding_and_runs_prepare_after_read_scope(
    room_scope: MagicMock, repositories: Mock, room_state: RoomState
) -> None:
    hub = SessionTerminalHub()
    repositories.members.session_runtime.return_value = "codex"

    def prepare(session_id: str) -> None:
        room_scope.read.return_value.__exit__.assert_called_once()
        hub.append(session_id, b"prepared")

    service = SessionTerminalService(room_scope, hub, prepares={"codex": prepare})
    opened = service.open(room_state.room.id, room_state.channel_id, "frontend-worker")
    repositories.members.get_member.assert_called_once_with(
        room_state.room.id, room_state.channel_id, "frontend-worker"
    )
    assert opened.runtime == "codex"
    assert opened.session_id == "frontend-worker-session"
    assert opened.subscription.initial_bytes == b"prepared"
    opened.subscription.close()


def test_rejects_missing_deleted_human_unbound_and_unavailable_members(
    room_scope: MagicMock, repositories: Mock, room_state: RoomState
) -> None:
    prepare = Mock()
    hub = SessionTerminalHub()
    service = SessionTerminalService(room_scope, hub, prepares={"codex": prepare})
    room_state.members[1].deleted_at = datetime.now(UTC)
    room_state.members[2].session_id = None
    for member_id in ("missing", room_state.members[1].id):
        with pytest.raises(RoomNotFoundError, match="成员不存在或已被移除") as missing:
            service.open(room_state.room.id, room_state.channel_id, member_id)
        assert missing.value.code == "member_not_found"
    for member_id in ("user", room_state.members[2].id):
        with pytest.raises(MemberTerminalUnsupportedError) as unsupported:
            service.open(room_state.room.id, room_state.channel_id, member_id)
        assert unsupported.value.code == "member_terminal_unsupported"
    repositories.members.session_runtime.return_value = None
    with pytest.raises(TerminalUnavailableError):
        service.open(room_state.room.id, room_state.channel_id, room_state.members[3].id)
    repositories.rooms.room.side_effect = RoomNotFoundError("missing room")
    with pytest.raises(RoomNotFoundError):
        service.open("missing", room_state.channel_id, "test-worker")
    prepare.assert_not_called()


def test_default_connection_limit_is_released_by_idempotent_close(
    room_scope: MagicMock, repositories: Mock, room_state: RoomState
) -> None:
    repositories.members.session_runtime.return_value = "antigravity"
    hub = SessionTerminalHub()
    service = SessionTerminalService(room_scope, hub)
    args = (room_state.room.id, room_state.channel_id, "test-worker")
    opened = [service.open(*args).subscription for _ in range(16)]
    with pytest.raises(TerminalCapacityExceededError):
        service.open(*args)
    opened[0].close()
    replacement = service.open(*args).subscription
    opened[0].close()
    with pytest.raises(TerminalCapacityExceededError):
        service.open(*args)
    service.close_all()
    assert replacement.get(timeout=0) is None
    assert all(subscription.get(timeout=0) is None for subscription in opened)
    with pytest.raises(TerminalUnavailableError):
        service.open(*args)


def test_in_flight_prepare_reserves_capacity_and_cannot_open_after_shutdown(
    room_scope: MagicMock, repositories: Mock, room_state: RoomState
) -> None:
    repositories.members.session_runtime.return_value = "codex"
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
    args = (room_state.room.id, room_state.channel_id, "test-worker")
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


def test_prepare_failure_does_not_leak_capacity(
    room_scope: MagicMock, repositories: Mock, room_state: RoomState
) -> None:
    repositories.members.session_runtime.return_value = "codex"
    prepare = Mock(side_effect=[RuntimeError("failed"), None])
    service = SessionTerminalService(
        room_scope, SessionTerminalHub(), prepares={"codex": prepare}, max_subscriptions=1
    )
    args = (room_state.room.id, room_state.channel_id, "test-worker")
    with pytest.raises(TerminalUnavailableError):
        service.open(*args)
    service.open(*args).subscription.close()
