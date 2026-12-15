from datetime import UTC, datetime
from unittest.mock import MagicMock, Mock

import pytest

from conflua.application.dto.terminal import TurnStartedEvent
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


def test_open_events_resolves_binding_prepares_and_shares_capacity(
    room_scope: MagicMock, repositories: Mock, room_state: RoomState
) -> None:
    hub = SessionTerminalHub()
    repositories.members.session_runtime.return_value = "codex"

    def prepare(session_id: str) -> None:
        assert (
            room_scope.read.return_value.__exit__.call_count
            == room_scope.read.return_value.__enter__.call_count
        )
        hub.seed_events_if_empty(session_id, [TurnStartedEvent(turn_id="t1", prompt="seeded")])

    service = SessionTerminalService(
        room_scope, hub, prepares={"codex": prepare}, max_subscriptions=2
    )
    args = (room_state.room.id, room_state.channel_id, "frontend-worker")
    opened_events = service.open_events(*args)
    assert opened_events.runtime == "codex"
    assert opened_events.session_id == "frontend-worker-session"
    assert len(opened_events.subscription.initial_events) == 1
    assert opened_events.subscription.initial_events[0].seq == 1

    opened_ansi = service.open(*args)
    with pytest.raises(TerminalCapacityExceededError):
        service.open_events(*args)

    opened_events.subscription.close()
    opened_events.subscription.close()
    replacement = service.open_events(*args)
    hub.append_event(opened_events.session_id, TurnStartedEvent(turn_id="t2", prompt="live"))
    live = replacement.subscription.get(timeout=0)
    assert live is not None
    assert live.seq == 2

    service.close_all()
    assert replacement.subscription.get(timeout=0) is None
    assert opened_ansi.subscription.get(timeout=0) is None
    with pytest.raises(TerminalUnavailableError):
        service.open_events(*args)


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
