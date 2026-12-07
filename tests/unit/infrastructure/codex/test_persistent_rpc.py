from __future__ import annotations

import json
import queue
import threading
from collections.abc import Sequence
from concurrent.futures import ThreadPoolExecutor
from typing import Any
from unittest.mock import Mock

import pytest

from conflua.application.runtimes.ports import CodexRuntimeConfig
from conflua.infrastructure.codex.driver import CodexDriver
from conflua.infrastructure.codex.errors import RpcDisconnectedError, RpcRejectedError
from conflua.infrastructure.codex.rpc import PersistentProxyRpc


class InMemoryWebSocket:
    """Thread-safe in-memory WebSocket double for testing PersistentProxyRpc."""

    def __init__(self) -> None:
        self.inbound: queue.Queue[str | Exception | None] = queue.Queue()
        self.sent: list[dict[str, Any]] = []
        self._lock = threading.Lock()
        self.closed = False
        self.on_send: Any = None

    def send(self, payload: str) -> None:
        if self.closed:
            raise OSError("socket closed")
        decoded = json.loads(payload)
        with self._lock:
            self.sent.append(decoded)
        if self.on_send is not None:
            self.on_send(decoded, self)

    def recv(self, timeout: float | None = None) -> str:
        item = self.inbound.get(timeout=timeout)
        if item is None:
            raise OSError("EOF")
        if isinstance(item, Exception):
            raise item
        return item

    def push(self, payload: dict[str, Any]) -> None:
        self.inbound.put(json.dumps(payload))

    def close(self) -> None:
        self.closed = True
        self.inbound.put(None)


class FakeTransport:
    def __init__(self, ws: InMemoryWebSocket) -> None:
        self.ws = ws
        self.opened = False
        self.closed = False

    @property
    def is_alive(self) -> bool:
        return self.opened and not self.closed and not self.ws.closed

    def open(self) -> Any:
        self.opened = True
        return self.ws

    def close(self) -> None:
        self.closed = True
        self.ws.close()


def _wire_handshake(ws: InMemoryWebSocket, handler: Any) -> None:
    def on_send(msg: dict[str, Any], sock: InMemoryWebSocket) -> None:
        if msg.get("method") == "initialize":
            sock.push({"id": msg["id"], "result": {"serverInfo": {"name": "fake"}}})
        elif "id" in msg and "method" in msg:
            handler(msg, sock)

    ws.on_send = on_send


def test_persistent_proxy_rpc_multiplexes_calls_drains_notifications_and_replies_to_requests() -> (
    None
):
    ws = InMemoryWebSocket()
    transport = FakeTransport(ws)
    activity_events: list[str] = []
    activity_ready = threading.Event()
    disconnected = Mock()

    def on_activity(thread_id: str) -> None:
        activity_events.append(thread_id)
        activity_ready.set()

    def handle_call(msg: dict[str, Any], sock: InMemoryWebSocket) -> None:
        method = msg["method"]
        req_id = msg["id"]
        if method == "slow/call":
            # Emit notification & server-initiated request before answering out of order
            sock.push(
                {
                    "method": "thread/status/changed",
                    "params": {"threadId": "thread-1", "status": {"type": "active"}},
                }
            )
            sock.push({"id": "srv-99", "method": "approval/request", "params": {}})

            def reply_later() -> None:
                threading.Event().wait(0.05)
                sock.push({"id": req_id, "result": {"kind": "slow"}})

            threading.Thread(target=reply_later, daemon=True).start()
        elif method == "fast/call":
            sock.push({"id": req_id, "result": {"kind": "fast"}})
        elif method == "reject/call":
            sock.push(
                {"id": req_id, "error": {"code": -32602, "message": "bad args", "data": {"x": 1}}}
            )

    _wire_handshake(ws, handle_call)

    client = PersistentProxyRpc(
        ["codex", "app-server", "proxy"],
        5.0,
        on_activity_change=on_activity,
        on_disconnect=disconnected,
        transport_factory=lambda _cmd, _timeout: transport,  # type: ignore[arg-type,return-value]
    )
    client.start()
    try:
        assert client.is_alive

        with ThreadPoolExecutor(max_workers=2) as pool:
            slow_fut = pool.submit(client.call, "slow/call", {})
            fast_fut = pool.submit(client.call, "fast/call", {})
            assert fast_fut.result(timeout=2.0) == {"kind": "fast"}
            assert slow_fut.result(timeout=2.0) == {"kind": "slow"}

        assert activity_ready.wait(timeout=2.0)
        assert activity_events == ["thread-1"]

        # Verify server-initiated request got -32601 reply without hanging
        error_replies = [m for m in ws.sent if m.get("id") == "srv-99"]
        assert len(error_replies) == 1
        assert error_replies[0]["error"]["code"] == -32601

        with pytest.raises(RpcRejectedError) as caught:
            client.call("reject/call", {})
        assert caught.value.code == -32602
        assert caught.value.data == {"x": 1}
    finally:
        client.close()
    assert not client.is_alive
    assert transport.closed
    disconnected.assert_not_called()


def test_persistent_proxy_rpc_fails_pending_calls_on_disconnect() -> None:
    ws = InMemoryWebSocket()
    transport = FakeTransport(ws)
    sent_hang = threading.Event()
    disconnected = threading.Event()
    notifications: list[tuple[bool, bool]] = []

    def handle_call(msg: dict[str, Any], _sock: InMemoryWebSocket) -> None:
        if msg["method"] == "hang/call":
            sent_hang.set()

    _wire_handshake(ws, handle_call)

    client = PersistentProxyRpc(
        ["codex", "app-server", "proxy"],
        5.0,
        transport_factory=lambda _cmd, _timeout: transport,  # type: ignore[arg-type,return-value]
    )
    client.start()

    def notify() -> None:
        notifications.append((transport.closed, client.is_alive))
        disconnected.set()

    client.set_disconnect_callback(notify)

    def drop_after_send() -> None:
        assert sent_hang.wait(timeout=2.0)
        ws.close()

    threading.Thread(target=drop_after_send, daemon=True).start()
    with pytest.raises(RpcDisconnectedError):
        client.call("hang/call", {})
    assert not client.is_alive
    assert disconnected.wait(timeout=2)
    client.close()
    assert notifications == [(True, False)]


def test_failed_initialize_does_not_request_reconnect() -> None:
    ws = InMemoryWebSocket()
    transport = FakeTransport(ws)
    ws.on_send = lambda _message, sock: sock.close()
    callback = Mock()
    client = PersistentProxyRpc(
        ["codex"],
        2.0,
        on_disconnect=callback,
        transport_factory=Mock(return_value=transport),
    )
    with pytest.raises(RpcDisconnectedError):
        client.start()
    assert transport.closed
    callback.assert_not_called()


def test_codex_driver_persistent_reuses_connection_reconnects_and_closes() -> None:
    created: list[Any] = []
    current_command = ["codex", "app-server", "proxy"]

    class StubPersistentRpc:
        def __init__(
            self,
            command: Sequence[str],
            timeout: float,
            *,
            on_activity_change: Any = None,
        ) -> None:
            self.command = tuple(command)
            self.timeout = timeout
            self.on_activity_change = on_activity_change
            self.alive = False
            self.closed = False
            self.calls: list[tuple[str, dict[str, Any]]] = []
            created.append(self)

        @property
        def is_alive(self) -> bool:
            return self.alive and not self.closed

        def start(self) -> StubPersistentRpc:
            self.alive = True
            return self

        def set_activity_callback(self, callback: Any) -> None:
            self.on_activity_change = callback

        def set_disconnect_callback(self, callback: Any) -> None:
            self.on_disconnect = callback

        def call(self, method: str, params: dict[str, Any]) -> dict[str, Any]:
            self.calls.append((method, params))
            if method == "thread/start":
                return {
                    "thread": {
                        "id": "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3bb",
                        "modelProvider": "codex",
                        "model": "gpt-6",
                        "cwd": "D:/Work/project",
                        "status": {"type": "idle"},
                    }
                }
            if method == "thread/loaded/list":
                return {"data": [], "nextCursor": None}
            return {}

        def close(self) -> None:
            self.alive = False
            self.closed = True

    driver = CodexDriver(
        ["codex", "app-server", "proxy"],
        10.0,
        config_provider=lambda: CodexRuntimeConfig(
            command=tuple(current_command), timeout=10.0, permission="full-access"
        ),
        persistent=True,
        persistent_rpc_factory=StubPersistentRpc,  # type: ignore[arg-type]
    )

    locks: list[bool] = []

    def refresh() -> None:
        locks.append(driver._persistent_lock.locked())

    try:
        driver.set_reconnect_callback(refresh)
        info = driver.create_session("D:/Work/project", "gpt-6")
        assert info.id == "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3bb"
        assert driver.connected_sessions(frozenset()) == []
        assert len(created) == 1
        assert created[0].is_alive
        assert not locks
        driver.set_reconnect_callback(None)
        assert created[0].on_disconnect is None
        driver.set_reconnect_callback(refresh)
        registered = created[0].on_disconnect
        assert callable(registered)
        registered()

        # If transport drops, next call reconnects transparently
        created[0].alive = False
        _ = driver.create_session("D:/Work/project", "gpt-6")
        assert len(created) == 2
        assert created[0].closed
        assert created[1].is_alive

        # If Settings updates the CLI command, driver closes old client and opens new one
        current_command = ["C:/custom/codex.exe", "app-server", "proxy"]
        _ = driver.create_session("D:/Work/project", "gpt-6")
        assert len(created) == 3
        assert created[1].closed
        assert created[2].command == ("C:/custom/codex.exe", "app-server", "proxy")
        assert created[2].on_disconnect is refresh
        assert locks == [False, False, False]
    finally:
        driver.close()
    assert created[2].closed


def test_codex_driver_persistent_resubscribes_loaded_and_resumes_unarchived_not_loaded() -> None:
    created: list[Any] = []
    thread_loaded = "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3bb"
    thread_unloaded = "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3bc"
    thread_archived = "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3bd"
    statuses: dict[str, str] = {
        thread_loaded: "idle",
        thread_unloaded: "notLoaded",
        thread_archived: "notLoaded",
    }

    class ResumeStubRpc:
        def __init__(
            self,
            command: Sequence[str],
            timeout: float,
            *,
            on_activity_change: Any = None,
        ) -> None:
            del command, timeout, on_activity_change
            self.alive = False
            self.closed = False
            self.calls: list[tuple[str, dict[str, Any]]] = []
            created.append(self)

        @property
        def is_alive(self) -> bool:
            return self.alive and not self.closed

        def start(self) -> ResumeStubRpc:
            self.alive = True
            return self

        def set_activity_callback(self, callback: Any) -> None:
            del callback

        def call(self, method: str, params: dict[str, Any]) -> dict[str, Any]:
            self.calls.append((method, params))
            if method == "thread/read":
                tid = params["threadId"]
                return {
                    "thread": {
                        "id": tid,
                        "modelProvider": "codex",
                        "model": "gpt-6",
                        "reasoningEffort": "high",
                        "cwd": "D:/Work/project",
                        "status": {"type": statuses[tid]},
                    }
                }
            if method == "thread/list":
                if params.get("archived") is True:
                    return {
                        "data": [
                            {
                                "id": thread_archived,
                                "modelProvider": "codex",
                                "cwd": "D:/Work/project",
                                "status": {"type": "notLoaded"},
                            }
                        ],
                        "nextCursor": None,
                    }
                return {"data": [], "nextCursor": None}
            if method == "thread/resume":
                tid = params["threadId"]
                assert params.get("excludeTurns") is True
                statuses[tid] = "idle"
                return {
                    "reasoningEffort": "high",
                    "thread": {
                        "id": tid,
                        "modelProvider": "codex",
                        "model": "gpt-6",
                        "reasoningEffort": "high",
                        "cwd": "D:/Work/project",
                        "status": {"type": "idle"},
                    },
                }
            return {}

        def close(self) -> None:
            self.alive = False
            self.closed = True

    driver = CodexDriver(
        ["codex", "app-server", "proxy"],
        10.0,
        persistent=True,
        persistent_rpc_factory=ResumeStubRpc,  # type: ignore[arg-type]
    )
    try:
        # First inspect_sessions on fresh connection:
        # - thread_loaded (idle) gets re-subscribed via thread/resume(excludeTurns=True)
        # - thread_unloaded (notLoaded, unarchived) gets auto-resumed & subscribed
        # - thread_archived (notLoaded, archived) is NEVER resumed
        first = driver.inspect_sessions(
            [thread_loaded, thread_unloaded, thread_archived], include_offline=False
        )
        assert first[thread_loaded].usable  # type: ignore[union-attr]
        assert first[thread_unloaded].usable  # type: ignore[union-attr]
        assert not first[thread_archived].usable  # type: ignore[union-attr]
        assert first[thread_archived].archived  # type: ignore[union-attr]

        resumed_ids = [
            params["threadId"] for method, params in created[0].calls if method == "thread/resume"
        ]
        assert resumed_ids == [thread_loaded, thread_unloaded]

        # Second inspect_sessions on same connection skips already-subscribed threads
        created[0].calls.clear()
        _ = driver.inspect_sessions([thread_loaded, thread_unloaded])
        assert [m for m, _ in created[0].calls if m == "thread/resume"] == []

        # After connection drop/reconnect, subscription cache clears and re-subscribes automatically
        created[0].alive = False
        _ = driver.inspect_sessions([thread_loaded])
        assert len(created) == 2
        assert [
            params["threadId"] for method, params in created[1].calls if method == "thread/resume"
        ] == [thread_loaded]
    finally:
        driver.close()
