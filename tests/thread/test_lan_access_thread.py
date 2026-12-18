import json
import secrets
import socket
import threading
from collections.abc import Iterator
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from datetime import UTC, datetime
from http.client import HTTPConnection
from pathlib import Path
from typing import Any

import pytest
from fastapi import FastAPI, WebSocket, WebSocketDisconnect
from fastapi.testclient import TestClient
from websockets.exceptions import ConnectionClosedError
from websockets.sync.client import ClientConnection, connect
from websockets.typing import Origin

from conflua.application.dto.remote_access import DeviceGrant, LanInterface, SaveLanConfigRequest
from conflua.bootstrap.config import load_settings
from conflua.bootstrap.remote_access import DesktopRemoteAccessRuntime, create_desktop_remote_access
from conflua.infrastructure.remote_access.lan_gate import LanConnectionRegistry

pytestmark = pytest.mark.thread


def test_one_failed_disconnect_does_not_prevent_other_revocations() -> None:
    registry = LanConnectionRegistry()
    calls = []
    grant = DeviceGrant("lan-grant", "home", "phone", "fp", datetime.now(UTC), access_mode="lan")

    def failed() -> None:
        calls.append("failed")
        raise RuntimeError("closed loop")

    registry.authorize(lambda: grant, failed)
    registry.authorize(lambda: grant, lambda: calls.append("closed"))
    registry.revoke(grant)
    assert set(calls) == {"failed", "closed"}


def test_revoke_racing_socket_authorization_observes_registration() -> None:
    registry = LanConnectionRegistry()
    checked, revoking, kicked = threading.Event(), threading.Event(), threading.Event()
    grant = DeviceGrant(
        "grant", "home", "phone", "fingerprint", datetime.now(UTC), access_mode="lan"
    )

    def verify() -> DeviceGrant:
        checked.set()
        assert revoking.wait(timeout=3)
        return grant

    def revoke() -> None:
        assert checked.wait(timeout=3)
        revoking.set()
        registry.revoke(grant)

    with ThreadPoolExecutor(max_workers=2) as pool:
        registered = pool.submit(registry.authorize, verify, kicked.set)
        revoked = pool.submit(revoke)
        assert registered.result(timeout=5) == grant
        revoked.result(timeout=5)
    assert kicked.is_set()


@pytest.fixture
def server(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> Iterator[tuple[int, DesktopRemoteAccessRuntime]]:
    monkeypatch.setattr(
        "conflua.bootstrap.remote_access.active_lan_interfaces",
        lambda: [LanInterface("127.0.0.1", "Loopback")],
    )
    app = FastAPI()

    @app.websocket("/api/{path:path}")
    async def stream(websocket: WebSocket, path: str) -> None:
        await websocket.accept()
        await websocket.send_text(path)
        try:
            while True:
                await websocket.send_text(await websocket.receive_text())
        except WebSocketDisconnect:
            pass

    with TestClient(app) as local:
        assert local.get("/lan/access").status_code == 404
    runtime = create_desktop_remote_access(
        app=app, loop=None, user_root=tmp_path, settings=load_settings()
    )
    try:
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        snapshot = runtime.service.save_lan_config(SaveLanConfigRequest(enabled=True, port=port))
        assert snapshot.lan_status.status == "listening"
        yield port, runtime
    finally:
        runtime.close()


def _post(port: int, path: str, headers: dict[str, str]) -> tuple[int, dict[str, Any]]:
    with closing(HTTPConnection("127.0.0.1", port, timeout=5)) as connection:
        connection.request("POST", path, body=b"{}", headers=headers)
        response = connection.getresponse()
        return response.status, json.loads(response.read())


def _approved(port: int, runtime: DesktopRemoteAccessRuntime) -> tuple[str, dict[str, str]]:
    headers = {
        "X-Conflua-Pairing-Claim": secrets.token_urlsafe(32),
        "X-Conflua-Claim-Format": "token",
    }
    status, ticket = _post(port, "/lan/pairing", headers)
    assert status == 201
    runtime.service.approve_pairing(ticket["requestId"])
    return "/lan/pairing/" + ticket["requestId"] + "/claim", headers


def test_concurrent_claim_returns_one_token(server: tuple[int, DesktopRemoteAccessRuntime]) -> None:
    port, runtime = server
    path, headers = _approved(port, runtime)
    barrier = threading.Barrier(8, timeout=5)

    def claim() -> tuple[int, dict[str, Any]]:
        barrier.wait()
        return _post(port, path, headers)

    with ThreadPoolExecutor(max_workers=8) as pool:
        futures = [pool.submit(claim) for _ in range(8)]
        results = [future.result(timeout=10) for future in futures]
    assert sorted(status for status, _ in results) == [200] + [410] * 7
    assert sum("grantToken" in body for _, body in results) == 1


def _assert_closed(stream: ClientConnection, code: int, reason: str) -> None:
    with pytest.raises(ConnectionClosedError) as error:
        stream.recv(timeout=3)
    assert error.value.rcvd and (error.value.rcvd.code, error.value.rcvd.reason) == (code, reason)


def test_revoke_closes_only_target_grant_event_and_terminal_sockets(
    server: tuple[int, DesktopRemoteAccessRuntime],
) -> None:
    port, runtime = server
    target_path, headers = _approved(port, runtime)
    _, grant = _post(port, target_path, headers)
    peer_path, peer_headers = _approved(port, runtime)
    _, peer = _post(port, peer_path, peer_headers)
    host = f"127.0.0.1:{port}"
    origin = Origin(f"http://{host}")
    events = f"ws://{host}/api/channel/1/event/stream"
    terminal = f"ws://{host}/api/channel/1/member/2/terminal/stream"
    cookie = {"Cookie": "conflua_lan_grant=" + grant["grantToken"]}
    bearer = {"Authorization": "Bearer " + peer["grantToken"]}
    with (
        connect(events, origin=origin, additional_headers=cookie, proxy=None) as first,
        connect(terminal, origin=origin, additional_headers=cookie, proxy=None) as second,
        connect(events, origin=origin, additional_headers=bearer, proxy=None) as survivor,
    ):
        assert first.recv(timeout=3) == survivor.recv(timeout=3) == "channel/1/event/stream"
        assert second.recv(timeout=3) == "channel/1/member/2/terminal/stream"
        runtime.service.revoke_grant(grant["grantId"])
        _assert_closed(first, 4401, "grant_revoked")
        _assert_closed(second, 4401, "grant_revoked")
        survivor.send("active")
        assert survivor.recv(timeout=3) == "active"
    with connect(events, origin=origin, additional_headers=cookie, proxy=None) as revoked:
        _assert_closed(revoked, 4401, "grant_revoked")
    with connect(events, origin=origin, proxy=None) as missing:
        _assert_closed(missing, 4401, "grant_missing")
    for invalid in [None, Origin("http://other")]:
        with connect(events, origin=invalid, additional_headers=bearer, proxy=None) as denied:
            _assert_closed(denied, 4403, "origin_forbidden")
