import logging
from dataclasses import replace
from datetime import UTC, datetime
from pathlib import Path
from unittest.mock import MagicMock, Mock, call

import pytest
from fastapi import FastAPI, WebSocketDisconnect
from fastapi.testclient import TestClient
from starlette.testclient import WebSocketTestSession

from conflua.application.persistence import Repositories
from conflua.application.terminal.service import SessionTerminalService
from conflua.application.transactions import RepositoryScope
from conflua.bootstrap import dependencies, http
from conflua.bootstrap.config import load_settings
from conflua.domain.rooms.errors import RoomNotFoundError
from conflua.domain.rooms.models import AgentRuntime, Channel, Member, Room
from conflua.infrastructure.acp.adapter import AcpRuntimeAdapter
from conflua.infrastructure.codex.driver import CodexDriver
from conflua.infrastructure.persistence.orm.database import Database
from conflua.infrastructure.terminal.hub import SessionTerminalHub

STREAM = "/api/channel/channel/member/member/terminal/stream"


@pytest.fixture
def terminal_repos() -> Mock:
    repos = Mock(spec=Repositories)
    repos.rooms.room.return_value = Room(
        id="room",
        name="Room",
        workspace_path="D:/project",
        raw_workspace_path="D:/project",
        description="",
    )
    repos.channels.channel.return_value = Channel(
        id="channel", room_id="room", name="Channel", working_path="D:/project", is_default=True
    )
    repos.channels.room_id_for_channel.return_value = "room"
    repos.members.get_member.return_value = Member(
        id="member", name="Worker", initials="W", session_id="thread", presence="busy", activity=""
    )
    repos.members.session_runtime.return_value = "codex"
    return repos


@pytest.fixture
def terminal_scope(terminal_repos: Mock) -> MagicMock:
    scope = MagicMock(spec=RepositoryScope)
    scope.read.return_value.__enter__.return_value = terminal_repos
    return scope


@pytest.fixture
def runners(monkeypatch: pytest.MonkeyPatch) -> Mock:
    runners = Mock()
    monkeypatch.setattr(http, "create_presence_runner", Mock(return_value=runners.presence))
    monkeypatch.setattr(http, "create_delivery_runner", Mock(return_value=runners.delivery))
    return runners


@pytest.fixture
def terminal_app(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, terminal_scope: MagicMock, runners: Mock
) -> tuple[TestClient, SessionTerminalService, SessionTerminalHub]:
    hub = SessionTerminalHub()
    service = SessionTerminalService(terminal_scope, hub, max_subscriptions=1)
    database = Mock(spec=Database, path=tmp_path / "test.db")
    database.request_transaction.side_effect = AssertionError("WebSocket used HTTP transaction")
    monkeypatch.setattr(dependencies, "create_repository_scope", Mock(return_value=terminal_scope))
    app = http.create_app(
        logging.getLogger(__name__),
        settings=load_settings(),
        database=database,
        static_directory=tmp_path,
        session_driver=Mock(),
        queue_driver=Mock(),
        capability_driver=Mock(),
        preferences_service=Mock(),
        terminal_service=service,
    )
    return TestClient(app), service, hub


def assert_stream_error(socket: WebSocketTestSession, code: str, close_code: int) -> None:
    error = socket.receive_json()
    assert set(error) == {"type", "code", "message"}
    assert error["type"] == "error"
    assert error["code"] == code
    assert isinstance(error["message"], str) and error["message"]
    with pytest.raises(WebSocketDisconnect) as closed:
        socket.receive_json()
    assert closed.value.code == close_code


@pytest.mark.parametrize(
    ("runtime", "snapshot"), [("codex", b"\x1b[32mprior\x1b[0m"), ("antigravity", b"")]
)
def test_ready_snapshot_and_live_output_are_ordered(
    terminal_app: tuple[TestClient, SessionTerminalService, SessionTerminalHub],
    terminal_repos: Mock,
    runtime: AgentRuntime,
    snapshot: bytes,
) -> None:
    client, _, hub = terminal_app
    terminal_repos.members.session_runtime.return_value = runtime
    hub.append("thread", snapshot)
    with client.websocket_connect(STREAM) as socket:
        assert socket.receive_json() == {
            "type": "ready",
            "runtime": runtime,
            "sessionId": "thread",
            "hasHistory": bool(snapshot),
        }
        hub.append("thread", b"\x1b[33mlive\x1b[0m")
        if snapshot:
            assert socket.receive_bytes() == snapshot
        assert socket.receive_bytes() == b"\x1b[33mlive\x1b[0m"
    terminal_repos.channels.room_id_for_channel.assert_called_once_with("channel")
    terminal_repos.members.get_member.assert_called_once_with("room", "channel", "member")


def test_only_text_ping_with_string_nonce_gets_a_reply(
    terminal_app: tuple[TestClient, SessionTerminalService, SessionTerminalHub],
) -> None:
    client, _, hub = terminal_app
    with client.websocket_connect(STREAM) as socket:
        assert socket.receive_json()["type"] == "ready"
        socket.send_text("invalid JSON")
        socket.send_text("9" * 5000)
        socket.send_json(["ping"])
        socket.send_json({"type": "input", "data": "not terminal output"})
        socket.send_json({"type": "ping"})
        socket.send_json({"type": "ping", "nonce": 1})
        socket.send_json({"type": "ping", "nonce": "binary"}, mode="binary")
        socket.send_json({"type": "ping", "nonce": "marker"})
        assert socket.receive_json() == {"type": "pong", "nonce": "marker"}
    assert not hub.has_buffer("thread")


@pytest.mark.parametrize(
    ("state", "code", "close_code"),
    [
        ("missing_channel", "channel_not_found", 4404),
        ("missing_member", "member_not_found", 4404),
        ("deleted", "member_not_found", 4404),
        ("human", "member_terminal_unsupported", 4400),
        ("unbound", "member_terminal_unsupported", 4400),
        ("unavailable", "terminal_unavailable", 4503),
    ],
)
def test_stream_errors_are_sent_before_close(
    terminal_app: tuple[TestClient, SessionTerminalService, SessionTerminalHub],
    terminal_repos: Mock,
    state: str,
    code: str,
    close_code: int,
) -> None:
    client, _, _ = terminal_app
    member = terminal_repos.members.get_member.return_value
    if state == "missing_channel":
        terminal_repos.channels.room_id_for_channel.side_effect = RoomNotFoundError(
            "频道不存在", code="channel_not_found"
        )
    elif state == "missing_member":
        terminal_repos.members.get_member.return_value = None
    elif state == "deleted":
        member.deleted_at = datetime.now(UTC)
    elif state == "human":
        member.session_id = None
        member.kind = "human"
    elif state == "unbound":
        member.session_id = None
    elif state == "unavailable":
        terminal_repos.members.session_runtime.return_value = None
    with client.websocket_connect(STREAM) as socket:
        assert_stream_error(socket, code, close_code)


def test_capacity_recovers_after_client_disconnect(
    terminal_app: tuple[TestClient, SessionTerminalService, SessionTerminalHub],
) -> None:
    client, _, _ = terminal_app
    with client.websocket_connect(STREAM) as first:
        assert first.receive_json()["type"] == "ready"
        with client.websocket_connect(STREAM) as rejected:
            assert_stream_error(rejected, "terminal_limit_reached", 4429)
    with client.websocket_connect(STREAM) as replacement:
        assert replacement.receive_json()["type"] == "ready"


def test_close_all_ends_an_idle_stream(
    terminal_app: tuple[TestClient, SessionTerminalService, SessionTerminalHub],
) -> None:
    client, service, _ = terminal_app
    with client.websocket_connect(STREAM) as socket:
        assert socket.receive_json()["hasHistory"] is False
        service.close_all()
        with pytest.raises(WebSocketDisconnect) as closed:
            socket.receive_bytes()
        assert closed.value.code == 1000
    with client.websocket_connect(STREAM) as socket:
        assert_stream_error(socket, "terminal_unavailable", 4503)


def test_app_without_terminal_service_returns_unavailable(
    terminal_app: tuple[TestClient, SessionTerminalService, SessionTerminalHub],
) -> None:
    client, _, _ = terminal_app
    app = client.app
    assert isinstance(app, FastAPI)
    app.state.http_dependencies = replace(app.state.http_dependencies, terminal_service=None)
    with client.websocket_connect(STREAM) as socket:
        assert_stream_error(socket, "terminal_unavailable", 4503)


def test_default_runtime_bridges_and_lifespan_shutdown_order(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    terminal_scope: MagicMock,
    terminal_repos: Mock,
    runners: Mock,
) -> None:
    codex = Mock(spec=CodexDriver)
    codex.ensure_stream_ready.return_value = []
    antigravity = Mock(spec=AcpRuntimeAdapter)
    database = Mock(spec=Database, path=tmp_path / "test.db")
    monkeypatch.setattr(http, "create_codex_driver", Mock(return_value=codex))
    monkeypatch.setattr(http, "create_antigravity_adapter", Mock(return_value=antigravity))
    monkeypatch.setattr(http, "create_database", Mock(return_value=database))
    monkeypatch.setattr(http, "create_repository_scope", Mock(return_value=terminal_scope))
    monkeypatch.setattr(dependencies, "create_repository_scope", Mock(return_value=terminal_scope))
    app = http.build_app(
        settings=load_settings(), static_directory=tmp_path, preferences_service=Mock()
    )
    service = app.state.http_dependencies.terminal_service
    assert isinstance(service, SessionTerminalService)
    close_order = Mock()
    close_service = Mock(wraps=service.close_all)
    monkeypatch.setattr(service, "close_all", close_service)
    close_order.attach_mock(runners.presence.close, "presence")
    close_order.attach_mock(runners.delivery.close, "delivery")
    close_order.attach_mock(close_service, "terminal")
    close_order.attach_mock(codex.close, "codex")
    close_order.attach_mock(antigravity.close, "antigravity")
    close_order.attach_mock(database.close, "database")

    with TestClient(app) as client:
        codex_callback = codex.set_notification_callback.call_args.args[0]
        codex_callback("item/agentMessage/delta", {"threadId": "thread", "delta": "codex output"})
        with client.websocket_connect(STREAM) as socket:
            assert socket.receive_json()["runtime"] == "codex"
            assert b"codex output" in socket.receive_bytes()
        codex.ensure_stream_ready.assert_called_once_with("thread", backfill_turns=0)

        terminal_repos.members.session_runtime.return_value = "antigravity"
        terminal_repos.members.get_member.return_value.session_id = "agy-thread"
        with client.websocket_connect(STREAM) as socket:
            assert socket.receive_json()["runtime"] == "antigravity"
            acp_callback = antigravity.set_terminal_event_callback.call_args.args[0]
            acp_callback(
                "agy-thread",
                "session_update",
                {
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": "ACP output"},
                },
            )
            assert b"ACP output" in socket.receive_bytes()

        subscription = service.open("room", "channel", "member").subscription
    assert close_order.mock_calls == [
        call.presence(),
        call.delivery(),
        call.terminal(),
        call.codex(),
        call.antigravity(),
        call.database(),
    ]
    assert subscription.get(timeout=0) is None
