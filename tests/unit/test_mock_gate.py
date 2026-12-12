from __future__ import annotations

import asyncio
import json
from collections.abc import AsyncIterator
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Any

import httpx2
from fastapi import FastAPI, Request, WebSocket
from fastapi.responses import StreamingResponse
from fastapi.testclient import TestClient
from helpers.mock_gate import FIN, TYPES, MockGate, pack, unpack
from starlette.websockets import WebSocketDisconnect
from websockets.asyncio.client import connect
from websockets.exceptions import ConnectionClosedError
from websockets.typing import Origin

from conflua.application.dto.remote_access import SaveRemoteConfigRequest
from conflua.application.remote_access.service import RemoteAccessService
from conflua.infrastructure.remote_access.store import SqliteRemoteAccessStore
from conflua.infrastructure.remote_access.tunnel import RemoteAccessTunnelClient


def receive(socket: Any, expected: str) -> tuple[int, int, bytes]:
    kind, stream, flags, payload = unpack(socket.receive_bytes())
    assert kind == TYPES[expected]
    return stream, flags, payload


def authorize(socket: Any) -> None:
    socket.send_bytes(
        pack(
            "authHello",
            payload={"serverDeviceId": "pc-test", "deviceSecret": "secret"},
            flags=FIN,
        )
    )
    assert json.loads(receive(socket, "authOk")[2])["serverDeviceId"] == "pc-test"


def test_fixture_frames_and_authentication() -> None:
    gate = MockGate({"pc-test": "secret"}, secure_cookies=False)
    with TestClient(gate.app) as client, client.websocket_connect("/tunnel/v1") as socket:
        authorize(socket)
        socket.send_bytes(pack("ping", payload=b"hello", flags=FIN))
        assert receive(socket, "pong")[2] == b"hello"
        socket.send_bytes(pack("grantRevoked", payload={"grantId": "grant-a"}, flags=FIN))
        assert json.loads(receive(socket, "grantRevokedAck")[2]) == {"grantId": "grant-a"}


def test_pairing_access_and_http_proxy() -> None:
    gate = MockGate({"pc-test": "secret"}, secure_cookies=False)
    origin = "http://testserver"
    headers = {"X-Conflua-Device": "pc-test", "Origin": origin}
    with TestClient(gate.app) as client, client.websocket_connect("/tunnel/v1") as socket:
        authorize(socket)
        result = client.get("/gate/access?device=pc-test")
        assert result.json() == {"state": "unpaired", "serverDeviceId": "pc-test"}
        result = client.post("/gate/pairing", headers=headers, json={"deviceLabel": "Mobile"})
        assert result.status_code == 200
        assert "HttpOnly" in result.headers["set-cookie"]
        assert "Secure" not in result.headers["set-cookie"]
        pair = result.json()
        request = json.loads(receive(socket, "pairRequest")[2])
        assert request["requestId"] == pair["requestId"]
        assert len(pair["confirmCode"]) == 6
        socket.send_bytes(
            pack(
                "pairDecision",
                payload={
                    "requestId": pair["requestId"],
                    "approved": True,
                    "grantId": "grant-a",
                    "deviceToken": "token-a",
                },
                flags=FIN,
            )
        )
        with ThreadPoolExecutor() as pool:
            for _ in range(100):
                status = client.get(f"/gate/pairing/{pair['requestId']}", headers=headers)
                if status.json()["status"] == "approved":
                    break
            assert status.json()["status"] == "approved"
            claim = client.post(f"/gate/pairing/{pair['requestId']}/claim", headers=headers)
            assert claim.json() == {
                "status": "claimed",
                "serverDeviceId": "pc-test",
                "grantId": "grant-a",
            }
            assert (
                client.post(f"/gate/pairing/{pair['requestId']}/claim", headers=headers).status_code
                == 410
            )
            access = pool.submit(client.get, "/gate/access", headers=headers)
            _, _, payload = receive(socket, "accessCheck")
            check = json.loads(payload)
            assert check["grantToken"] == "token-a"
            socket.send_bytes(
                pack(
                    "accessResult",
                    payload={
                        "requestId": check["requestId"],
                        "authorized": True,
                        "grantId": "grant-a",
                    },
                    flags=FIN,
                )
            )
            assert access.result(timeout=3).json()["state"] == "authorized"
            proxied = pool.submit(
                client.post,
                "/api/test?device=pc-test&x=%2f&value=one%20two",
                headers={
                    "Origin": origin,
                    "Authorization": "Bearer ignore",
                    "X-Conflua-Session-Id": "fake",
                },
                content=b"hello",
            )
            stream, _, payload = receive(socket, "httpReqHead")
            head = json.loads(payload)
            assert head["path"] == "/api/test"
            assert head["query"] == "x=%2f&value=one%20two"
            assert head["grantToken"] == "token-a"
            assert not {"cookie", "authorization", "x-conflua-session-id"} & {
                name for name, _ in head["headers"]
            }
            assert receive(socket, "httpReqBody")[2] == b"hello"
            socket.send_bytes(
                pack(
                    "httpRespHead",
                    stream,
                    {
                        "status": 200,
                        "grantId": "grant-a",
                        "headers": [["set-cookie", "bad=1"], ["content-type", "application/json"]],
                    },
                )
            )
            socket.send_bytes(pack("httpRespBody", stream, b'{"ok":true}', FIN))
            response = proxied.result(timeout=3)
            assert response.json() == {"ok": True}
            assert "set-cookie" not in response.headers


def test_invalid_routes_origin_and_offline() -> None:
    gate = MockGate({"pc-test": "secret"}, secure_cookies=False)
    with TestClient(gate.app) as client:
        assert (
            client.get("/gate/access", headers={"X-Conflua-Device": "pc-test"}).json()["state"]
            == "offline"
        )
        response = client.get("/api/test?device=pc-test", headers={"X-Conflua-Device": "pc-other"})
        assert response.status_code == 400
        assert response.json()["code"] == "invalid_device_routing"
        assert response.headers["x-request-id"] == response.json()["requestId"]
        assert (
            client.post(
                "/gate/pairing",
                headers={"X-Conflua-Device": "pc-test", "Origin": "http://bad"},
                json={},
            ).status_code
            == 403
        )
        assert client.get("/api/test?device=pc-test").json()["code"] == "grant_missing"
        client.cookies.set("conflua_grant_pc-test", "token-a")
        assert client.get("/api/test?device=pc-test").json()["code"] == "device_offline"


def test_websocket_proxy_and_revocation() -> None:
    gate = MockGate({"pc-test": "secret"}, secure_cookies=False)
    with TestClient(gate.app) as client, client.websocket_connect("/tunnel/v1") as tunnel:
        authorize(tunnel)
        client.cookies.set("conflua_grant_pc-test", "token-a")

        def run_browser() -> int:
            with client.websocket_connect(
                "/api/events?device=pc-test&after=5", headers={"Origin": "http://testserver"}
            ) as browser:
                browser.send_text("hello")
                assert browser.receive_text() == "world"
                try:
                    browser.receive_text()
                except WebSocketDisconnect as error:
                    return error.code
                return 0

        with ThreadPoolExecutor() as pool:
            result = pool.submit(run_browser)
            stream, _, payload = receive(tunnel, "wsOpen")
            assert json.loads(payload)["query"] == "after=5"
            tunnel.send_bytes(pack("wsOpened", stream, {"grantId": "grant-a"}))
            assert receive(tunnel, "wsMsg")[2] == b"hello"
            tunnel.send_bytes(pack("wsMsg", stream, b"world"))
            assert json.loads(receive(tunnel, "streamWindow")[2]) == {"deltaBytes": 5}
            tunnel.send_bytes(pack("grantRevoked", payload={"grantId": "grant-a"}, flags=FIN))
            receive(tunnel, "grantRevokedAck")
            assert result.result(timeout=3) == 4401


def test_static_files_and_spa_fallback(tmp_path: Path) -> None:
    (tmp_path / "index.html").write_text("app", encoding="utf-8")
    (tmp_path / "assets").mkdir()
    (tmp_path / "assets" / "main.js").write_text("asset", encoding="utf-8")
    with TestClient(MockGate({"pc-test": "secret"}, static_dir=tmp_path).app) as client:
        assert client.get("/static/assets/main.js").text == "asset"
        assert client.get("/remote/pair").text == "app"
        assert client.get("/static/remote/pair?device=pc-test").text == "app"
        assert client.get("/static/channel/0SD1234567890?device=pc-test").text == "app"
        assert client.get("/static/missing.js").status_code == 404
        assert client.get("/static/assets/missing.js").status_code == 404


def test_pairing_records_are_pruned_after_expiry() -> None:
    gate = MockGate({"pc-test": "secret"}, secure_cookies=False)
    origin = "http://testserver"
    headers = {"X-Conflua-Device": "pc-test", "Origin": origin}
    with TestClient(gate.app) as client, client.websocket_connect("/tunnel/v1") as socket:
        authorize(socket)
        created = client.post("/gate/pairing", headers=headers, json={"deviceLabel": "Mobile"})
        assert created.status_code == 200
        request_id = created.json()["requestId"]
        receive(socket, "pairRequest")
        assert request_id in gate.pairings
        # Force expiration and verify next lookup prunes stale record and returns 410
        gate.pairings[request_id].expires = 0
        expired = client.get(f"/gate/pairing/{request_id}", headers=headers)
        assert expired.status_code == 410
        assert request_id not in gate.pairings


def test_real_pc_tunnel_pairing_and_revocation(tmp_path: Path) -> None:
    async def run() -> None:
        gate = MockGate({"pc-test": "secret"}, secure_cookies=False)
        origin = await gate.start()
        pc_app = FastAPI()
        release_stream = asyncio.Event()

        @pc_app.post("/api/echo")
        async def echo(request: Request) -> dict[str, str]:
            return {"body": (await request.body()).decode(), "query": request.url.query}

        @pc_app.get("/api/stream")
        async def event_stream() -> StreamingResponse:
            async def generate() -> AsyncIterator[bytes]:
                yield b"first"
                await release_stream.wait()
                yield b"second"

            return StreamingResponse(generate())

        @pc_app.websocket("/api/events")
        async def events(websocket: WebSocket) -> None:
            await websocket.accept()
            try:
                while True:
                    await websocket.send_text(await websocket.receive_text())
            except WebSocketDisconnect:
                pass

        store = SqliteRemoteAccessStore(tmp_path / "remote.db")
        service = RemoteAccessService(store)
        tunnel = RemoteAccessTunnelClient(pc_app, service, loop=asyncio.get_running_loop())
        service.attach_tunnel(tunnel)
        try:
            service.save_config(
                SaveRemoteConfigRequest(
                    gate_url=origin,
                    server_device_id="pc-test",
                    device_secret="secret",
                    enabled=True,
                )
            )
            async with httpx2.AsyncClient(base_url=origin, headers={"Origin": origin}) as client:
                for _ in range(200):
                    if service.get_snapshot().connection_status == "connected":
                        break
                    await asyncio.sleep(0.01)
                assert service.get_snapshot().connection_status == "connected"
                response = await client.post(
                    "/gate/pairing?device=pc-test", json={"deviceLabel": "phone"}
                )
                assert response.status_code == 200
                request_id = response.json()["requestId"]
                for _ in range(200):
                    if service.get_snapshot().pending_pairings:
                        break
                    await asyncio.sleep(0.01)
                approval = service.approve_pairing(request_id)
                for _ in range(200):
                    response = await client.get(f"/gate/pairing/{request_id}?device=pc-test")
                    if response.json()["status"] == "approved":
                        break
                    await asyncio.sleep(0.01)
                assert response.json()["status"] == "approved"
                response = await client.post(f"/gate/pairing/{request_id}/claim?device=pc-test")
                assert response.status_code == 200
                response = await client.post(
                    "/api/echo?device=pc-test&name=value", content=b"hello"
                )
                assert response.json() == {"body": "hello", "query": "name=value"}
                async with client.stream("GET", "/api/stream?device=pc-test") as streamed:
                    chunks = streamed.aiter_bytes()
                    assert await asyncio.wait_for(anext(chunks), 2) == b"first"
                    release_stream.set()
                    assert await asyncio.wait_for(anext(chunks), 2) == b"second"
                assert approval.grant is not None
                cookie = client.cookies.get("conflua_grant_pc-test")
                async with connect(
                    origin.replace("http://", "ws://") + "/api/events?device=pc-test",
                    origin=Origin(origin),
                    additional_headers={"Cookie": f"conflua_grant_pc-test={cookie}"},
                ) as browser:
                    await browser.send("hello websocket")
                    assert await browser.recv() == "hello websocket"
                    service.revoke_grant(approval.grant.grant_id)
                    try:
                        await asyncio.wait_for(browser.recv(), 3)
                    except ConnectionClosedError as error:
                        assert error.rcvd is not None and error.rcvd.code == 4401
                    else:
                        raise AssertionError("Revoked WebSocket remained open")
                response = await client.get("/api/echo?device=pc-test")
                assert response.status_code == 401
                assert response.json()["code"] == "grant_revoked"
        finally:
            tunnel.close()
            await asyncio.sleep(0.05)
            store.close()
            await gate.stop()

    asyncio.run(run())
