import asyncio
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager
from datetime import UTC, datetime, timedelta
from pathlib import Path
from typing import Any

import pytest
from fastapi import FastAPI, Response
from websockets.exceptions import ConnectionClosedOK

from conflua.application.dto.remote_access import (
    AddGatewayRequest,
    UpdateGatewayRequest,
)
from conflua.application.remote_access.service import RemoteAccessService
from conflua.infrastructure.remote_access.protocol import (
    FLAG_FIN,
    Frame,
    FrameType,
    decode_frame,
    decode_json_payload,
    encode_frame,
)
from conflua.infrastructure.remote_access.store import SqliteRemoteAccessStore
from conflua.infrastructure.remote_access.tunnel_pool import RemoteAccessTunnelPool


class FakeGateSocket:
    def __init__(self, ws_url: str) -> None:
        self.ws_url = ws_url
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


def _make_app(slow_started: asyncio.Event | None = None) -> FastAPI:
    app = FastAPI()

    @app.get("/api/slow")
    async def slow() -> Response:
        if slow_started is not None:
            slow_started.set()
        await asyncio.sleep(10)
        return Response(content=b"done")

    return app


async def _wait_until(predicate: Any, *, timeout: float = 2.0) -> None:
    deadline = asyncio.get_running_loop().time() + timeout
    while asyncio.get_running_loop().time() < deadline:
        if predicate():
            return
        await asyncio.sleep(0.01)
    assert predicate()


@pytest.mark.anyio
async def test_tunnel_pool_concurrent_gateways_pairing_routing_and_incremental_lifecycle(
    tmp_path: Path,
) -> None:
    app = _make_app()
    store = SqliteRemoteAccessStore(tmp_path / "remote_access.db")
    service = RemoteAccessService(store)

    sockets_by_url: dict[str, list[FakeGateSocket]] = {}
    connect_counts: dict[str, int] = {}

    @asynccontextmanager
    async def connect_fn(ws_url: str) -> AsyncIterator[Any]:
        connect_counts[ws_url] = connect_counts.get(ws_url, 0) + 1
        sock = FakeGateSocket(ws_url)
        sockets_by_url.setdefault(ws_url, []).append(sock)
        try:
            yield sock
        finally:
            await sock.close()

    pool = RemoteAccessTunnelPool(
        app,
        service,
        loop=asyncio.get_running_loop(),
        connect_fn=connect_fn,
        heartbeat_interval_seconds=60.0,
        heartbeat_timeout_seconds=2.0,
        reconnect_base_seconds=0.05,
        reconnect_max_seconds=0.1,
    )
    service.attach_tunnel(pool)

    try:
        # 1. Add and enable Gate A
        snap_a = service.add_gateway(
            AddGatewayRequest(url="https://gate-a.example", label="Gate A", activate=True)
        )
        gw_a = snap_a.config.gateways[0]
        device_id = snap_a.config.server_device_id
        device_secret = store.get_config().device_secret

        await _wait_until(
            lambda: len(sockets_by_url.get("wss://gate-a.example/tunnel/v1", [])) == 1
        )
        sock_a1 = sockets_by_url["wss://gate-a.example/tunnel/v1"][0]
        hello_a = await sock_a1.pop_from_pc()
        assert hello_a.frame_type == FrameType.AUTH_HELLO
        assert decode_json_payload(hello_a) == {
            "serverDeviceId": device_id,
            "deviceSecret": device_secret,
        }
        await sock_a1.push_from_gate(
            encode_frame(
                FrameType.AUTH_OK,
                0,
                {"serverDeviceId": device_id, "generation": 1},
                flags=FLAG_FIN,
            )
        )
        await _wait_until(
            lambda: (
                service.get_snapshot().gateway_status_map()[gw_a.id].connection_status
                == "connected"
            )
        )

        # 2. Add Gate B (disabled by default per D04), then enable it concurrently
        snap_b_added = service.add_gateway(
            AddGatewayRequest(url="https://gate-b.example", label="Gate B")
        )
        gw_b = snap_b_added.config.gateways[1]
        assert gw_b.enabled is False
        assert connect_counts.get("wss://gate-b.example/tunnel/v1", 0) == 0

        service.update_gateway(UpdateGatewayRequest(gateway_id=gw_b.id, enabled=True))
        await _wait_until(
            lambda: len(sockets_by_url.get("wss://gate-b.example/tunnel/v1", [])) == 1
        )
        # Gate A must NOT have reconnected when Gate B was enabled!
        assert connect_counts["wss://gate-a.example/tunnel/v1"] == 1
        sock_b1 = sockets_by_url["wss://gate-b.example/tunnel/v1"][0]
        hello_b = await sock_b1.pop_from_pc()
        assert hello_b.frame_type == FrameType.AUTH_HELLO
        # D01: Gate B reuses the exact same serverDeviceId and deviceSecret
        assert decode_json_payload(hello_b) == {
            "serverDeviceId": device_id,
            "deviceSecret": device_secret,
        }
        await sock_b1.push_from_gate(
            encode_frame(
                FrameType.AUTH_OK,
                0,
                {"serverDeviceId": device_id, "generation": 1},
                flags=FLAG_FIN,
            )
        )
        await _wait_until(
            lambda: (
                service.get_snapshot().gateway_status_map()[gw_b.id].connection_status
                == "connected"
            )
        )
        assert service.get_snapshot().connection_status == "connected"

        # 3. Pair requests from Gate A and Gate B route decisions strictly back to origin socket
        expires_at = (datetime.now(UTC) + timedelta(seconds=120)).isoformat()
        await sock_a1.push_from_gate(
            encode_frame(
                FrameType.PAIR_REQUEST,
                0,
                {
                    "requestId": "pair_from_a",
                    "serverDeviceId": device_id,
                    "deviceLabel": "Phone A",
                    "fingerprint": "fp-a",
                    "confirmCode": "111222",
                    "expiresAt": expires_at,
                },
                flags=FLAG_FIN,
            )
        )
        await sock_b1.push_from_gate(
            encode_frame(
                FrameType.PAIR_REQUEST,
                0,
                {
                    "requestId": "pair_from_b",
                    "serverDeviceId": device_id,
                    "deviceLabel": "Phone B",
                    "fingerprint": "fp-b",
                    "confirmCode": "333444",
                    "expiresAt": expires_at,
                },
                flags=FLAG_FIN,
            )
        )
        await _wait_until(lambda: len(service.get_snapshot().pending_pairings) == 2)
        pending_by_id = {p.request_id: p for p in service.get_snapshot().pending_pairings}
        assert pending_by_id["pair_from_a"].gateway_id == gw_a.id
        assert pending_by_id["pair_from_b"].gateway_id == gw_b.id

        # Approve pair_from_a -> arrives ONLY on sock_a1
        approved_a = service.approve_pairing("pair_from_a")
        decision_a = await sock_a1.pop_from_pc()
        assert decision_a.frame_type == FrameType.PAIR_DECISION
        assert decode_json_payload(decision_a)["requestId"] == "pair_from_a"
        assert decode_json_payload(decision_a)["approved"] is True
        assert sock_b1.from_pc.empty()

        # Reject pair_from_b -> arrives ONLY on sock_b1
        service.reject_pairing("pair_from_b")
        decision_b = await sock_b1.pop_from_pc()
        assert decision_b.frame_type == FrameType.PAIR_DECISION
        assert decode_json_payload(decision_b)["requestId"] == "pair_from_b"
        assert decode_json_payload(decision_b)["approved"] is False
        assert sock_a1.from_pc.empty()

        # Direct pool.send_pair_decision(gateway_id, result) positional form also works
        pool.send_pair_decision(gw_b.id, approved_a)
        direct_frame = await sock_b1.pop_from_pc()
        assert direct_frame.frame_type == FrameType.PAIR_DECISION
        assert decode_json_payload(direct_frame)["requestId"] == "pair_from_a"

        # 4. select_gateway on already-enabled Gate A reconnects ONLY Gate A (Gate B untouched)
        service.select_gateway(gw_a.id)
        await _wait_until(lambda: len(sockets_by_url["wss://gate-a.example/tunnel/v1"]) == 2)
        assert connect_counts["wss://gate-b.example/tunnel/v1"] == 1
        assert sock_a1.closed is True
        assert sock_b1.closed is False
        sock_a2 = sockets_by_url["wss://gate-a.example/tunnel/v1"][1]
        await sock_a2.pop_from_pc()  # AUTH_HELLO
        await sock_a2.push_from_gate(
            encode_frame(
                FrameType.AUTH_OK,
                0,
                {"serverDeviceId": device_id, "generation": 2},
                flags=FLAG_FIN,
            )
        )
        await _wait_until(
            lambda: (
                service.get_snapshot().gateway_status_map()[gw_a.id].connection_status
                == "connected"
            )
        )

        # 5. Updating Gate A URL rebuilds ONLY Gate A, leaving Gate B connected
        service.update_gateway(
            UpdateGatewayRequest(gateway_id=gw_a.id, url="https://gate-a2.example")
        )
        await _wait_until(
            lambda: len(sockets_by_url.get("wss://gate-a2.example/tunnel/v1", [])) == 1
        )
        assert connect_counts["wss://gate-b.example/tunnel/v1"] == 1
        assert sock_b1.closed is False
        sock_a_new = sockets_by_url["wss://gate-a2.example/tunnel/v1"][0]
        await sock_a_new.pop_from_pc()
        await sock_a_new.push_from_gate(
            encode_frame(
                FrameType.AUTH_ERROR,
                0,
                {"error": "invalid_secret"},
                flags=FLAG_FIN,
            )
        )
        await _wait_until(
            lambda: (
                service.get_snapshot().gateway_status_map()[gw_a.id].connection_status
                == "auth_error"
            )
        )
        # Gate A is auth_error, Gate B is connected -> overall aggregate stays connected
        snap_mixed = service.get_snapshot()
        assert snap_mixed.connection_status == "connected"
        assert snap_mixed.gateway_status_map()[gw_a.id].last_error == "invalid_secret"
        assert snap_mixed.gateway_status_map()[gw_b.id].connection_status == "connected"

        # 6. Disabling Gate A closes it cleanly while Gate B remains connected
        service.update_gateway(UpdateGatewayRequest(gateway_id=gw_a.id, enabled=False))
        await _wait_until(lambda: sock_a_new.closed is True)
        assert gw_a.id not in pool.status_by_gateway()
        assert pool.status_by_gateway()[gw_b.id].connection_status == "connected"
        assert sock_b1.closed is False
    finally:
        await pool.close_async()
        store.close()

    assert sock_b1.closed is True
    assert pool.active_gateway_ids == ()


@pytest.mark.anyio
async def test_tunnel_pool_revokes_grant_streams_across_all_active_gateways(tmp_path: Path) -> None:
    started_a = asyncio.Event()
    started_count = 0

    app = FastAPI()

    @app.get("/api/slow")
    async def slow() -> Response:
        nonlocal started_count
        started_count += 1
        if started_count >= 2:
            started_a.set()
        await asyncio.sleep(10)
        return Response(content=b"done")

    store = SqliteRemoteAccessStore(tmp_path / "remote_access.db")
    service = RemoteAccessService(store)
    sockets: dict[str, FakeGateSocket] = {}

    @asynccontextmanager
    async def connect_fn(ws_url: str) -> AsyncIterator[Any]:
        sock = FakeGateSocket(ws_url)
        sockets[ws_url] = sock
        try:
            yield sock
        finally:
            await sock.close()

    pool = RemoteAccessTunnelPool(
        app,
        service,
        loop=asyncio.get_running_loop(),
        connect_fn=connect_fn,
        heartbeat_interval_seconds=60.0,
        heartbeat_timeout_seconds=2.0,
    )
    service.attach_tunnel(pool)

    try:
        snap1 = service.add_gateway(
            AddGatewayRequest(url="https://g1.example", label="G1", activate=True)
        )
        snap2 = service.add_gateway(
            AddGatewayRequest(url="https://g2.example", label="G2", activate=True)
        )
        gw1, gw2 = snap2.config.gateways
        device_id = snap1.config.server_device_id

        await _wait_until(lambda: len(sockets) == 2)
        s1 = sockets["wss://g1.example/tunnel/v1"]
        s2 = sockets["wss://g2.example/tunnel/v1"]
        for sock in (s1, s2):
            await sock.pop_from_pc()
            await sock.push_from_gate(
                encode_frame(
                    FrameType.AUTH_OK,
                    0,
                    {"serverDeviceId": device_id, "generation": 1},
                    flags=FLAG_FIN,
                )
            )
        await _wait_until(
            lambda: all(
                service.get_snapshot().gateway_status_map()[g.id].connection_status == "connected"
                for g in (gw1, gw2)
            )
        )

        # Pair once via g1 -> grant token works across both g1 and g2 (D03)
        expires_at = (datetime.now(UTC) + timedelta(seconds=120)).isoformat()
        await s1.push_from_gate(
            encode_frame(
                FrameType.PAIR_REQUEST,
                0,
                {
                    "requestId": "pair_shared",
                    "serverDeviceId": device_id,
                    "deviceLabel": "Shared Phone",
                    "fingerprint": "fp-shared",
                    "confirmCode": "555666",
                    "expiresAt": expires_at,
                },
                flags=FLAG_FIN,
            )
        )
        await _wait_until(lambda: len(service.get_snapshot().pending_pairings) == 1)
        approved = service.approve_pairing("pair_shared")
        assert approved.grant is not None and approved.device_token is not None
        await s1.pop_from_pc()  # PAIR_DECISION

        # Open a slow HTTP stream on BOTH gateways using the same grant token
        for stream_id, sock in ((10, s1), (20, s2)):
            await sock.push_from_gate(
                encode_frame(
                    FrameType.HTTP_REQ_HEAD,
                    stream_id,
                    {
                        "requestId": f"req_{stream_id}",
                        "method": "GET",
                        "path": "/api/slow",
                        "query": "",
                        "headers": [],
                        "grantToken": approved.device_token,
                    },
                    flags=FLAG_FIN,
                )
            )
        await asyncio.wait_for(started_a.wait(), timeout=2.0)

        # Revoking grant notifies GRANT_REVOKED and resets active streams on BOTH gateways
        service.revoke_grant(approved.grant.grant_id)
        for expected_stream_id, sock in ((10, s1), (20, s2)):
            frames = [await sock.pop_from_pc(), await sock.pop_from_pc()]
            by_type = {frame.frame_type: frame for frame in frames}
            assert FrameType.GRANT_REVOKED in by_type
            assert decode_json_payload(by_type[FrameType.GRANT_REVOKED]) == {
                "grantId": approved.grant.grant_id
            }
            assert FrameType.STREAM_RESET in by_type
            reset = by_type[FrameType.STREAM_RESET]
            assert reset.stream_id == expected_stream_id
            assert decode_json_payload(reset)["code"] == "grant_revoked"
    finally:
        await pool.close_async()
        store.close()
