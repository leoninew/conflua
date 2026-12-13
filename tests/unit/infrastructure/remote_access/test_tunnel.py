import asyncio
import json
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager
from datetime import UTC, datetime, timedelta
from pathlib import Path
from typing import Any

import pytest
from fastapi import FastAPI, Response
from websockets.exceptions import ConnectionClosedOK

from conflua.application.dto.remote_access import SaveRemoteConfigRequest
from conflua.application.remote_access.service import RemoteAccessService
from conflua.infrastructure.remote_access.protocol import (
    FLAG_FIN,
    FLAG_NONE,
    Frame,
    FrameType,
    decode_frame,
    decode_json_payload,
    encode_frame,
)
from conflua.infrastructure.remote_access.store import SqliteRemoteAccessStore
from conflua.infrastructure.remote_access.tunnel import (
    RemoteAccessTunnelClient,
    _default_connect,
    _TunnelClientConnection,
)


class FakeGateSocket:
    def __init__(self) -> None:
        self.to_pc: asyncio.Queue[bytes] = asyncio.Queue()
        self.from_pc: asyncio.Queue[bytes] = asyncio.Queue()
        self.closed = False

    async def send(self, data: bytes) -> None:
        await self.from_pc.put(bytes(data))

    async def recv(self) -> bytes:
        if self.closed and self.to_pc.empty():
            raise ConnectionClosedOK(None, None)
        item = await self.to_pc.get()
        if item == b"__CLOSE__":
            self.closed = True
            raise ConnectionClosedOK(None, None)
        return item

    async def push_from_gate(self, raw: bytes) -> None:
        await self.to_pc.put(raw)

    async def pop_from_pc(self, timeout: float = 2.0) -> Frame:
        raw = await asyncio.wait_for(self.from_pc.get(), timeout=timeout)
        return decode_frame(raw)

    async def close(self) -> None:
        self.closed = True
        await self.to_pc.put(b"__CLOSE__")


def _make_asgi_app(gate_started: asyncio.Event | None = None) -> FastAPI:
    app = FastAPI()

    @app.get("/api/hello")
    async def hello() -> dict[str, str]:
        return {"hello": "world"}

    @app.get("/api/slow")
    async def slow() -> Response:
        if gate_started is not None:
            gate_started.set()
        await asyncio.sleep(10)
        return Response(content=b"done")

    return app


@pytest.mark.anyio
async def test_tunnel_auth_access_check_http_forwarding_and_live_revocation(tmp_path: Path) -> None:
    gate_started = asyncio.Event()
    app = _make_asgi_app(gate_started)
    store = SqliteRemoteAccessStore(tmp_path / "remote_access.db")
    service = RemoteAccessService(store)
    socket = FakeGateSocket()

    @asynccontextmanager
    async def connect_fn(_url: str) -> AsyncIterator[Any]:
        yield socket

    loop = asyncio.get_running_loop()
    tunnel = RemoteAccessTunnelClient(
        app,
        service,
        loop=loop,
        connect_fn=connect_fn,
        heartbeat_interval_seconds=60.0,
        heartbeat_timeout_seconds=2.0,
    )
    service.attach_tunnel(tunnel)

    try:
        service.save_config(
            SaveRemoteConfigRequest(
                gate_url="https://gate.example",
                server_device_id="pc-home-01",
                device_secret="sec_tunnel_secret",
                enabled=True,
            )
        )

        # 1. Expect auth.hello from PC
        hello = await socket.pop_from_pc()
        assert hello.frame_type == FrameType.AUTH_HELLO
        assert decode_json_payload(hello) == {
            "serverDeviceId": "pc-home-01",
            "deviceSecret": "sec_tunnel_secret",
        }

        await socket.push_from_gate(
            encode_frame(
                FrameType.AUTH_OK,
                0,
                {"serverDeviceId": "pc-home-01", "generation": 1},
                flags=FLAG_FIN,
            )
        )
        await asyncio.sleep(0.05)
        assert service.get_snapshot().connection_status == "connected"

        # 2. Pair request -> approve -> pair.decision
        expires_at = (datetime.now(UTC) + timedelta(seconds=120)).isoformat()
        await socket.push_from_gate(
            encode_frame(
                FrameType.PAIR_REQUEST,
                0,
                {
                    "requestId": "pair_01",
                    "serverDeviceId": "pc-home-01",
                    "deviceLabel": "iPhone Safari",
                    "fingerprint": "fp-1",
                    "confirmCode": "482917",
                    "expiresAt": expires_at,
                },
                flags=FLAG_FIN,
            )
        )
        await asyncio.sleep(0.05)
        approved = service.approve_pairing("pair_01")
        assert approved.grant is not None and approved.device_token is not None

        decision_frame = await socket.pop_from_pc()
        assert decision_frame.frame_type == FrameType.PAIR_DECISION
        decision_json = decode_json_payload(decision_frame)
        assert decision_json["requestId"] == "pair_01"
        assert decision_json["approved"] is True
        assert decision_json["grantId"] == approved.grant.grant_id
        assert decision_json["deviceToken"] == approved.device_token

        # 3. 1-RTT access.check (authorized and unauthorized)
        await socket.push_from_gate(
            encode_frame(
                FrameType.ACCESS_CHECK,
                0,
                {"requestId": "acc_ok", "grantToken": approved.device_token},
                flags=FLAG_FIN,
            )
        )
        acc_ok = await socket.pop_from_pc()
        assert acc_ok.frame_type == FrameType.ACCESS_RESULT
        assert decode_json_payload(acc_ok) == {
            "requestId": "acc_ok",
            "authorized": True,
            "grantId": approved.grant.grant_id,
        }

        # 4. Invalid token on http.req.head -> immediate stream.reset(grant_revoked)
        await socket.push_from_gate(
            encode_frame(
                FrameType.HTTP_REQ_HEAD,
                1,
                {
                    "requestId": "req_bad",
                    "method": "GET",
                    "path": "/api/hello",
                    "query": "",
                    "headers": [],
                    "grantToken": "bad-token",
                },
                flags=FLAG_FIN,
            )
        )
        reset_bad = await socket.pop_from_pc()
        assert reset_bad.frame_type == FrameType.STREAM_RESET
        assert reset_bad.stream_id == 1
        assert decode_json_payload(reset_bad)["code"] == "grant_revoked"

        # 5. Valid token on http.req.head -> ASGI HTTP response
        await socket.push_from_gate(
            encode_frame(
                FrameType.HTTP_REQ_HEAD,
                2,
                {
                    "requestId": "req_ok",
                    "method": "GET",
                    "path": "/api/hello",
                    "query": "",
                    "headers": [["accept", "application/json"]],
                    "grantToken": approved.device_token,
                },
                flags=FLAG_FIN,
            )
        )
        resp_head = await socket.pop_from_pc()
        assert resp_head.frame_type == FrameType.HTTP_RESP_HEAD
        assert decode_json_payload(resp_head)["status"] == 200
        resp_body = await socket.pop_from_pc()
        assert resp_body.frame_type == FrameType.HTTP_RESP_BODY
        assert json.loads(resp_body.payload.decode("utf-8")) == {"hello": "world"}

        # 6. Online revocation cancels active /api/slow stream and sends stream_reset
        await socket.push_from_gate(
            encode_frame(
                FrameType.HTTP_REQ_HEAD,
                3,
                {
                    "requestId": "req_slow",
                    "method": "GET",
                    "path": "/api/slow",
                    "query": "",
                    "headers": [],
                    "grantToken": approved.device_token,
                },
                flags=FLAG_FIN,
            )
        )
        await asyncio.wait_for(gate_started.wait(), timeout=2.0)

        service.revoke_grant(approved.grant.grant_id)
        received = [await socket.pop_from_pc(), await socket.pop_from_pc()]
        types = {frame.frame_type for frame in received}
        assert types == {FrameType.GRANT_REVOKED, FrameType.STREAM_RESET}
        grant_frame = next(f for f in received if f.frame_type == FrameType.GRANT_REVOKED)
        reset_frame = next(f for f in received if f.frame_type == FrameType.STREAM_RESET)
        assert decode_json_payload(grant_frame) == {"grantId": approved.grant.grant_id}
        assert reset_frame.stream_id == 3
        assert decode_json_payload(reset_frame)["code"] == "grant_revoked"
    finally:
        await tunnel.close_async()
        store.close()


@pytest.mark.anyio
async def test_tunnel_stops_reconnecting_on_auth_error(tmp_path: Path) -> None:
    app = _make_asgi_app()
    store = SqliteRemoteAccessStore(tmp_path / "remote_access.db")
    service = RemoteAccessService(store)
    attempts = 0

    @asynccontextmanager
    async def connect_fn(_url: str) -> AsyncIterator[Any]:
        nonlocal attempts
        attempts += 1
        socket = FakeGateSocket()
        await socket.push_from_gate(
            encode_frame(
                FrameType.AUTH_ERROR,
                0,
                {"code": "auth_failed", "error": "Invalid secret"},
                flags=FLAG_FIN,
            )
        )
        yield socket

    tunnel = RemoteAccessTunnelClient(
        app,
        service,
        loop=asyncio.get_running_loop(),
        connect_fn=connect_fn,
        reconnect_base_seconds=0.05,
        reconnect_max_seconds=0.1,
    )
    service.attach_tunnel(tunnel)

    try:
        service.save_config(
            SaveRemoteConfigRequest(
                gate_url="https://gate.example",
                server_device_id="pc-home-01",
                device_secret="bad-secret",
                enabled=True,
            )
        )
        await asyncio.sleep(0.25)
        assert attempts == 1
        snapshot = service.get_snapshot()
        assert snapshot.connection_status == "auth_error"
        assert snapshot.last_error == "Invalid secret"
    finally:
        await tunnel.close_async()
        store.close()


@pytest.mark.anyio
async def test_tunnel_control_frame_priority_and_heartbeat_timeout(tmp_path: Path) -> None:
    app = _make_asgi_app()
    store = SqliteRemoteAccessStore(tmp_path / "remote_access.db")
    service = RemoteAccessService(store)
    sockets: list[FakeGateSocket] = []

    @asynccontextmanager
    async def connect_fn(_url: str) -> AsyncIterator[Any]:
        socket = FakeGateSocket()
        sockets.append(socket)
        await socket.push_from_gate(
            encode_frame(
                FrameType.AUTH_OK,
                0,
                {"serverDeviceId": "pc-home-01", "generation": len(sockets)},
                flags=FLAG_FIN,
            )
        )
        yield socket

    tunnel = RemoteAccessTunnelClient(
        app,
        service,
        loop=asyncio.get_running_loop(),
        connect_fn=connect_fn,
        heartbeat_interval_seconds=0.05,
        heartbeat_timeout_seconds=0.05,
        reconnect_base_seconds=0.02,
        reconnect_max_seconds=0.05,
    )
    service.attach_tunnel(tunnel)

    try:
        service.save_config(
            SaveRemoteConfigRequest(
                gate_url="https://gate.example",
                server_device_id="pc-home-01",
                device_secret="sec_value",
                enabled=True,
            )
        )
        await asyncio.sleep(0.03)
        assert len(sockets) >= 1
        ws = sockets[0]
        # Verify priority queue ordering directly while writer is active
        assert tunnel._control_queue is not None and tunnel._data_queue is not None
        tunnel._data_queue.put_nowait(
            encode_frame(FrameType.HTTP_RESP_BODY, 10, b"data-first", flags=FLAG_NONE)
        )
        tunnel._control_queue.put_nowait(
            encode_frame(FrameType.GRANT_REVOKED, 0, {"grantId": "g-prio"}, flags=FLAG_FIN)
        )
        assert tunnel._wake_writer is not None
        tunnel._wake_writer.set()

        # Drain until we see both frames (skipping auth.hello / any ping)
        seen_types: list[FrameType] = []
        for _ in range(10):
            frame = await ws.pop_from_pc(timeout=1.0)
            if frame.frame_type in (FrameType.GRANT_REVOKED, FrameType.HTTP_RESP_BODY):
                seen_types.append(frame.frame_type)
                if len(seen_types) == 2:
                    break
        assert seen_types == [FrameType.GRANT_REVOKED, FrameType.HTTP_RESP_BODY]

        # Wait for heartbeat timeout (no pong sent) to trigger reconnect to a second socket
        await asyncio.sleep(0.2)
        assert len(sockets) >= 2
    finally:
        await tunnel.close_async()
        store.close()


@pytest.mark.anyio
async def test_tunnel_rapid_disable_then_enable_preserves_connected_state(tmp_path: Path) -> None:
    app = _make_asgi_app()
    store = SqliteRemoteAccessStore(tmp_path / "remote_access.db")
    service = RemoteAccessService(store)
    first_cleanup_started = asyncio.Event()
    allow_first_cleanup = asyncio.Event()
    connect_calls = 0
    sockets: list[FakeGateSocket] = []

    @asynccontextmanager
    async def connect_fn(_url: str) -> AsyncIterator[Any]:
        nonlocal connect_calls
        connect_calls += 1
        call_index = connect_calls
        socket = FakeGateSocket()
        sockets.append(socket)
        await socket.push_from_gate(
            encode_frame(
                FrameType.AUTH_OK,
                0,
                {"serverDeviceId": "pc-home-01", "generation": call_index},
                flags=FLAG_FIN,
            )
        )
        try:
            yield socket
        finally:
            if call_index == 1:
                first_cleanup_started.set()
                await allow_first_cleanup.wait()

    tunnel = RemoteAccessTunnelClient(
        app,
        service,
        loop=asyncio.get_running_loop(),
        connect_fn=connect_fn,
        heartbeat_interval_seconds=60.0,
        heartbeat_timeout_seconds=2.0,
    )
    service.attach_tunnel(tunnel)

    try:
        service.save_config(
            SaveRemoteConfigRequest(
                gate_url="https://gate.example",
                server_device_id="pc-home-01",
                device_secret="sec_value",
                enabled=True,
            )
        )
        for _ in range(100):
            if service.get_snapshot().connection_status == "connected":
                break
            await asyncio.sleep(0.01)
        assert service.get_snapshot().connection_status == "connected"

        # Disable starts cancelling runner #1, which blocks in its context-manager finally block.
        service.set_enabled(False)
        await asyncio.wait_for(first_cleanup_started.wait(), timeout=2.0)

        # Re-enable while runner #1 cleanup is still pending.
        service.set_enabled(True)
        await asyncio.sleep(0.02)

        # Release runner #1 cleanup; tunnel must converge cleanly to connected (not disabled).
        allow_first_cleanup.set()
        for _ in range(100):
            if connect_calls >= 2 and service.get_snapshot().connection_status == "connected":
                break
            await asyncio.sleep(0.01)
        await asyncio.sleep(0.05)

        snapshot = service.get_snapshot()
        assert snapshot.config.enabled is True
        assert snapshot.connection_status == "connected"
        assert connect_calls == 2
        assert tunnel._runner_task is not None and not tunnel._runner_task.done()
    finally:
        allow_first_cleanup.set()
        await tunnel.close_async()
        store.close()


@pytest.mark.anyio
async def test_tunnel_client_connection_handles_connection_lost_before_connection_made() -> None:
    from websockets.client import ClientProtocol
    from websockets.protocol import CLOSED
    from websockets.uri import parse_uri

    protocol = ClientProtocol(parse_uri("wss://gate.example/tunnel/v1"))
    connection = _TunnelClientConnection(protocol, ping_interval=None, ping_timeout=None)
    assert not hasattr(connection, "recv_messages")

    exc = ConnectionResetError("proxy reset")
    connection.connection_lost(exc)

    assert protocol.state is CLOSED
    assert connection.connection_exc is exc
    assert connection.connection_lost_waiter.done()


@pytest.mark.anyio
async def test_default_connect_falls_back_to_direct_when_proxy_handshake_fails(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    import conflua.infrastructure.remote_access.ws_transport as transport_mod

    proxy_calls: list[bool | None] = []
    direct_socket = FakeGateSocket()

    @asynccontextmanager
    async def fake_open_ws(url: str, *, proxy: bool | None) -> AsyncIterator[Any]:
        assert url == "wss://gate.example/tunnel/v1"
        proxy_calls.append(proxy)
        if proxy is True:
            raise ConnectionResetError("proxy TLS reset")
        yield direct_socket

    monkeypatch.setattr(transport_mod, "get_proxy", lambda _uri: "http://127.0.0.1:7890")
    monkeypatch.setattr(transport_mod, "_open_ws_connection", fake_open_ws)

    async with _default_connect("wss://gate.example/tunnel/v1") as ws:
        assert ws is direct_socket

    assert proxy_calls == [True, None]


@pytest.mark.anyio
async def test_default_connect_does_not_retry_direct_on_session_error_after_proxy_connect(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    import conflua.infrastructure.remote_access.ws_transport as transport_mod

    proxy_calls: list[bool | None] = []
    proxy_socket = FakeGateSocket()

    @asynccontextmanager
    async def fake_open_ws(_url: str, *, proxy: bool | None) -> AsyncIterator[Any]:
        proxy_calls.append(proxy)
        yield proxy_socket

    monkeypatch.setattr(transport_mod, "get_proxy", lambda _uri: "http://127.0.0.1:7890")
    monkeypatch.setattr(transport_mod, "_open_ws_connection", fake_open_ws)

    with pytest.raises(TimeoutError, match="heartbeat"):
        async with _default_connect("wss://gate.example/tunnel/v1") as ws:
            assert ws is proxy_socket
            raise TimeoutError("heartbeat")

    assert proxy_calls == [True]


@pytest.mark.anyio
async def test_default_connect_skips_proxy_probe_when_no_proxy_configured(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    import conflua.infrastructure.remote_access.ws_transport as transport_mod

    proxy_calls: list[bool | None] = []
    direct_socket = FakeGateSocket()

    @asynccontextmanager
    async def fake_open_ws(_url: str, *, proxy: bool | None) -> AsyncIterator[Any]:
        proxy_calls.append(proxy)
        yield direct_socket

    monkeypatch.setattr(transport_mod, "get_proxy", lambda _uri: None)
    monkeypatch.setattr(transport_mod, "_open_ws_connection", fake_open_ws)

    async with _default_connect("wss://gate.example/tunnel/v1") as ws:
        assert ws is direct_socket

    assert proxy_calls == [None]


def test_websocket_ssl_kwargs_uses_client_ssl_context_for_wss_and_https_proxy(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    import ssl

    import conflua.infrastructure.remote_access.ws_transport as transport_mod

    contexts: list[ssl.SSLContext] = []

    def fake_ssl_context() -> ssl.SSLContext:
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        contexts.append(ctx)
        return ctx

    monkeypatch.setattr(transport_mod, "create_client_ssl_context", fake_ssl_context)
    monkeypatch.setattr(transport_mod, "get_proxy", lambda _uri: "https://proxy.example:8443")

    assert transport_mod.websocket_ssl_kwargs("ws://127.0.0.1:8787/tunnel/v1", proxy=None) == {}

    direct_kwargs = transport_mod.websocket_ssl_kwargs("wss://gate.example/tunnel/v1", proxy=None)
    assert direct_kwargs == {"ssl": contexts[0]}

    proxied_kwargs = transport_mod.websocket_ssl_kwargs("wss://gate.example/tunnel/v1", proxy=True)
    assert proxied_kwargs == {"ssl": contexts[1], "proxy_ssl": contexts[2]}

    monkeypatch.setattr(transport_mod, "get_proxy", lambda _uri: "http://127.0.0.1:7890")
    http_proxy_kwargs = transport_mod.websocket_ssl_kwargs(
        "wss://gate.example/tunnel/v1", proxy=True
    )
    assert http_proxy_kwargs == {"ssl": contexts[3]}


@pytest.mark.anyio
async def test_tunnel_survives_malformed_json_payloads_and_resets_bad_streams(
    tmp_path: Path,
) -> None:
    app = _make_asgi_app()
    store = SqliteRemoteAccessStore(tmp_path / "remote_access.db")
    service = RemoteAccessService(store)
    socket = FakeGateSocket()

    @asynccontextmanager
    async def connect_fn(_url: str) -> AsyncIterator[Any]:
        yield socket

    tunnel = RemoteAccessTunnelClient(
        app,
        service,
        loop=asyncio.get_running_loop(),
        connect_fn=connect_fn,
        heartbeat_interval_seconds=60.0,
        heartbeat_timeout_seconds=2.0,
    )
    service.attach_tunnel(tunnel)

    try:
        service.save_config(
            SaveRemoteConfigRequest(
                gate_url="https://gate.example",
                server_device_id="pc-home-01",
                device_secret="sec_value",
                enabled=True,
            )
        )
        hello = await socket.pop_from_pc()
        assert hello.frame_type == FrameType.AUTH_HELLO
        await socket.push_from_gate(
            encode_frame(
                FrameType.AUTH_OK,
                0,
                {"serverDeviceId": "pc-home-01", "generation": 1},
                flags=FLAG_FIN,
            )
        )
        await asyncio.sleep(0.05)
        assert service.get_snapshot().connection_status == "connected"
        assert tunnel._control_queue is not None and tunnel._control_queue.maxsize == 256
        assert tunnel._data_queue is not None and tunnel._data_queue.maxsize == 1024

        # Push malformed JSON payloads for control and stream frames
        for frame_type, stream_id in (
            (FrameType.ACCESS_CHECK, 0),
            (FrameType.PAIR_REQUEST, 0),
            (FrameType.DEVICE_AUTH_CHALLENGE, 0),
            (FrameType.DEVICE_AUTH_EXCHANGE, 0),
            (FrameType.STREAM_WINDOW, 9),
            (FrameType.HTTP_REQ_HEAD, 42),
            (FrameType.WS_OPEN, 43),
        ):
            await socket.push_from_gate(
                encode_frame(frame_type, stream_id, b"{not-valid-json", flags=FLAG_FIN)
            )

        resets = [await socket.pop_from_pc(), await socket.pop_from_pc()]
        assert {f.stream_id for f in resets} == {42, 43}
        assert all(f.frame_type == FrameType.STREAM_RESET for f in resets)
        assert all(decode_json_payload(f)["code"] == "protocol_error" for f in resets)

        # Tunnel reader loop must remain alive and respond to PING
        await socket.push_from_gate(encode_frame(FrameType.PING, 0, b"alive", flags=FLAG_FIN))
        pong = await socket.pop_from_pc()
        assert pong.frame_type == FrameType.PONG
        assert pong.payload == b"alive"
        assert service.get_snapshot().connection_status == "connected"
    finally:
        await tunnel.close_async()
        store.close()


@pytest.mark.anyio
async def test_tunnel_reader_loop_does_not_block_ping_during_slow_auth_handler(
    tmp_path: Path,
) -> None:
    import threading

    app = _make_asgi_app()
    store = SqliteRemoteAccessStore(tmp_path / "remote_access.db")
    service = RemoteAccessService(store)
    socket = FakeGateSocket()

    entered = threading.Event()
    release = threading.Event()
    original_verify = service.verify_grant_token

    def slow_verify(server_device_id: str, grant_token: str, *, access_mode: Any = "gate") -> Any:
        entered.set()
        release.wait(timeout=3.0)
        return original_verify(server_device_id, grant_token, access_mode=access_mode)

    service.verify_grant_token = slow_verify  # type: ignore[method-assign]

    @asynccontextmanager
    async def connect_fn(_url: str) -> AsyncIterator[Any]:
        yield socket

    tunnel = RemoteAccessTunnelClient(
        app,
        service,
        loop=asyncio.get_running_loop(),
        connect_fn=connect_fn,
        heartbeat_interval_seconds=60.0,
        heartbeat_timeout_seconds=2.0,
    )
    service.attach_tunnel(tunnel)

    try:
        service.save_config(
            SaveRemoteConfigRequest(
                gate_url="https://gate.example",
                server_device_id="pc-home-01",
                device_secret="sec_value",
                enabled=True,
            )
        )
        await socket.pop_from_pc()
        await socket.push_from_gate(
            encode_frame(
                FrameType.AUTH_OK,
                0,
                {"serverDeviceId": "pc-home-01", "generation": 1},
                flags=FLAG_FIN,
            )
        )
        await asyncio.sleep(0.05)

        await socket.push_from_gate(
            encode_frame(
                FrameType.ACCESS_CHECK,
                0,
                {"requestId": "slow-acc", "grantToken": "tok"},
                flags=FLAG_FIN,
            )
        )
        await asyncio.to_thread(entered.wait, 2.0)
        assert entered.is_set()

        # While ACCESS_CHECK is blocked in worker thread, PING must be answered immediately
        await socket.push_from_gate(encode_frame(FrameType.PING, 0, b"fast", flags=FLAG_FIN))
        pong = await socket.pop_from_pc(timeout=1.0)
        assert pong.frame_type == FrameType.PONG
        assert pong.payload == b"fast"

        release.set()
        acc_res = await socket.pop_from_pc(timeout=1.0)
        assert acc_res.frame_type == FrameType.ACCESS_RESULT
        assert decode_json_payload(acc_res)["requestId"] == "slow-acc"
    finally:
        release.set()
        await tunnel.close_async()
        store.close()


@pytest.mark.anyio
async def test_tunnel_register_stream_cancels_duplicate_stream_id_without_clobbering_replacement(
    tmp_path: Path,
) -> None:
    from conflua.infrastructure.remote_access.asgi_dispatch import StreamFlowWindow
    from conflua.infrastructure.remote_access.tunnel import _ActiveStream

    app = _make_asgi_app()
    store = SqliteRemoteAccessStore(tmp_path / "remote_access.db")
    service = RemoteAccessService(store)
    tunnel = RemoteAccessTunnelClient(app, service, loop=asyncio.get_running_loop())

    async def sleeper() -> None:
        await asyncio.sleep(60)

    old_task = asyncio.create_task(sleeper())
    old_window = StreamFlowWindow(1024)
    old_stream = _ActiveStream(
        stream_id=77,
        grant_id="grant-old",
        kind="http",
        receive_queue=asyncio.Queue(),
        flow_window=old_window,
        task=old_task,
    )
    new_task = asyncio.create_task(sleeper())
    new_window = StreamFlowWindow(1024)
    new_stream = _ActiveStream(
        stream_id=77,
        grant_id="grant-new",
        kind="http",
        receive_queue=asyncio.Queue(),
        flow_window=new_window,
        task=new_task,
    )

    try:
        tunnel._register_stream(old_stream)
        tunnel._register_stream(new_stream)

        # Let old_task cancellation & done callbacks execute
        await asyncio.gather(old_task, return_exceptions=True)
        await asyncio.sleep(0)

        assert old_task.cancelled()
        assert old_window._closed is True
        assert tunnel._streams.get(77) is new_stream
        assert "grant-old" not in tunnel._grant_streams
        assert tunnel._grant_streams.get("grant-new") == {77}
        assert not new_task.done()
    finally:
        await tunnel.close_async()
        store.close()
