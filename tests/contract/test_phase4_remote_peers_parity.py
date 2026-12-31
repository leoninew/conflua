from __future__ import annotations

import asyncio
import contextlib
import json
import os
import shlex
import socket
import subprocess
import threading
import time
import urllib.error
import urllib.request
from collections.abc import Iterator
from datetime import UTC, datetime, timedelta
from pathlib import Path
from typing import Any
from uuid import uuid4

import uvicorn
import websockets
from fastapi import FastAPI, Header, Request, WebSocket
from fastapi.responses import JSONResponse
from starlette.websockets import WebSocketDisconnect

from conflua.application.remote_access.device_crypto import verify_device_auth_signature
from contract.conftest import (
    _prepare_isolated_dirs,
    default_python_cli_command,
    read_json_line,
    terminate_process,
)


def _find_free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
        sock.bind(("127.0.0.1", 0))
        return int(sock.getsockname()[1])


def _target_server_command() -> tuple[str, ...]:
    raw = os.environ.get("CONFLUA_CONTRACT_SERVER_CMD", "").strip()
    if raw:
        command = tuple(shlex.split(raw))
        if not command:
            raise RuntimeError("CONFLUA_CONTRACT_SERVER_CMD must not be empty")
        return command
    return (
        *default_python_cli_command(),
        "desktop-host",
        "--shell",
        "tauri",
        "--parent-pid",
        str(os.getpid()),
    )


def _http_call(
    url: str,
    *,
    method: str = "GET",
    headers: dict[str, str] | None = None,
    json_body: dict[str, Any] | None = None,
    timeout: float = 10.0,
) -> tuple[int, dict[str, str], str]:
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    merged_headers = dict(headers or {})
    data: bytes | None = None
    if json_body is not None:
        data = json.dumps(json_body).encode("utf-8")
        merged_headers.setdefault("Content-Type", "application/json")
    request = urllib.request.Request(url, data=data, method=method, headers=merged_headers)
    try:
        with opener.open(request, timeout=timeout) as response:
            resp_headers = {k.lower(): v for k, v in response.headers.items()}
            return int(response.status), resp_headers, response.read().decode("utf-8")
    except urllib.error.HTTPError as exc:
        resp_headers = {k.lower(): v for k, v in exc.headers.items()}
        return int(exc.code), resp_headers, exc.read().decode("utf-8")


@contextlib.contextmanager
def _run_server(root: Path) -> Iterator[dict[str, Any]]:
    _home, user_root, _static_dir, env = _prepare_isolated_dirs(root)
    command = _target_server_command()
    process = subprocess.Popen(
        list(command),
        env=env,
        cwd=root,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf-8",
        bufsize=1,
    )
    try:
        ready = read_json_line(process, timeout=30.0, label="phase4-remote-peers server ready")
        assert ready.get("event") == "ready", f"server failed to reach ready: {ready!r}"
        yield {
            "url": str(ready["url"]),
            "user_root": user_root,
            "root": root,
            "process": process,
        }
    finally:
        terminate_process(process)


class _MockLanPeerState:
    def __init__(self, server_device_id: str, label: str = "Peer A Workstation") -> None:
        self.server_device_id = server_device_id
        self.label = label
        self.pairings: dict[str, dict[str, Any]] = {}
        self.trusted_devices: dict[str, dict[str, Any]] = {}
        self.challenges: dict[str, dict[str, Any]] = {}
        self.grants: dict[str, dict[str, Any]] = {}  # token -> {grantId, clientDeviceId, revoked}
        self.room_fetch_count = 0
        self.rooms: list[dict[str, Any]] = [
            {
                "id": "rm-peer-1",
                "name": "Peer Repo",
                "workspacePath": "/tmp/peer-repo",
                "rawWorkspacePath": "/tmp/peer-repo",
                "repositoryKey": "github.com/org/peer-repo",
            }
        ]

    def approve_pairing(self, request_id: str) -> None:
        self.pairings[request_id]["status"] = "approved"

    def revoke_all_grants(self, *, untrust: bool = True) -> None:
        for item in self.grants.values():
            item["revoked"] = True
        if untrust:
            for dev in self.trusted_devices.values():
                dev["revoked"] = True

    def _token_state(self, token: str | None) -> str:
        if not token:
            return "unpaired"
        grant = self.grants.get(token)
        if grant is None:
            return "unpaired"
        return "revoked" if grant["revoked"] else "authorized"


def _build_mock_lan_peer_app(state: _MockLanPeerState) -> FastAPI:
    app = FastAPI()

    @app.get("/lan/access")
    async def lan_access(authorization: str | None = Header(default=None)) -> JSONResponse:
        token: str | None = None
        if authorization and authorization.lower().startswith("bearer "):
            token = authorization[7:].strip()
        access_state = state._token_state(token)
        return JSONResponse(
            {
                "state": access_state,
                "serverDeviceId": state.server_device_id,
                "label": state.label,
            }
        )

    @app.post("/lan/pairing")
    async def lan_create_pairing(
        request: Request,
        x_conflua_pairing_claim: str | None = Header(default=None),
    ) -> JSONResponse:
        body = await request.json()
        req_id = f"pair_{uuid4().hex[:12]}"
        expires_at = (datetime.now(UTC) + timedelta(seconds=120)).isoformat()
        state.pairings[req_id] = {
            "requestId": req_id,
            "confirmCode": "123456",
            "status": "pending",
            "expiresAt": expires_at,
            "serverDeviceId": state.server_device_id,
            "claimSecret": x_conflua_pairing_claim or "",
            "clientDeviceId": body.get("clientDeviceId"),
            "clientPublicKey": body.get("clientPublicKey"),
        }
        return JSONResponse(
            {
                "requestId": req_id,
                "confirmCode": "123456",
                "status": "pending",
                "expiresAt": expires_at,
                "serverDeviceId": state.server_device_id,
            },
            status_code=200,
        )

    @app.get("/lan/pairing/{request_id}")
    async def lan_pairing_status(
        request_id: str,
        x_conflua_pairing_claim: str | None = Header(default=None),
    ) -> JSONResponse:
        rec = state.pairings.get(request_id)
        if rec is None or (rec["claimSecret"] and rec["claimSecret"] != x_conflua_pairing_claim):
            return JSONResponse({"code": "pairing_expired"}, status_code=410)
        return JSONResponse(
            {
                "requestId": rec["requestId"],
                "confirmCode": rec["confirmCode"],
                "status": rec["status"],
                "expiresAt": rec["expiresAt"],
                "serverDeviceId": state.server_device_id,
            }
        )

    @app.post("/lan/pairing/{request_id}/claim")
    async def lan_claim_pairing(
        request_id: str,
        x_conflua_pairing_claim: str | None = Header(default=None),
    ) -> JSONResponse:
        rec = state.pairings.get(request_id)
        if rec is None or rec["status"] != "approved":
            return JSONResponse({"code": "pairing_not_approved"}, status_code=409)
        if rec["claimSecret"] and rec["claimSecret"] != x_conflua_pairing_claim:
            return JSONResponse({"code": "pairing_claim_mismatch"}, status_code=403)
        grant_id = f"grt_{uuid4().hex[:12]}"
        token = f"tok_{uuid4().hex}"
        cid = rec.get("clientDeviceId")
        pub = rec.get("clientPublicKey")
        if cid and pub:
            state.trusted_devices[cid] = {
                "clientDeviceId": cid,
                "publicKey": pub,
                "revoked": False,
            }
        state.grants[token] = {
            "grantId": grant_id,
            "clientDeviceId": cid,
            "revoked": False,
        }
        return JSONResponse(
            {
                "status": "claimed",
                "serverDeviceId": state.server_device_id,
                "grantId": grant_id,
                "grantToken": token,
            }
        )

    @app.post("/lan/auth/challenge")
    async def lan_auth_challenge(request: Request) -> JSONResponse:
        body = await request.json()
        cid = str(body.get("clientDeviceId") or "")
        dev = state.trusted_devices.get(cid)
        if dev is None or dev["revoked"]:
            return JSONResponse({"code": "device_not_trusted"}, status_code=401)
        chl_id = f"chl_{uuid4().hex[:12]}"
        nonce = uuid4().hex
        expires_at = (datetime.now(UTC) + timedelta(seconds=30)).isoformat()
        state.challenges[chl_id] = {
            "challengeId": chl_id,
            "nonce": nonce,
            "clientDeviceId": cid,
            "expiresAt": expires_at,
        }
        return JSONResponse(
            {
                "challengeId": chl_id,
                "nonce": nonce,
                "serverDeviceId": state.server_device_id,
                "expiresAt": expires_at,
            }
        )

    @app.post("/lan/auth/exchange")
    async def lan_auth_exchange(request: Request) -> JSONResponse:
        body = await request.json()
        chl_id = str(body.get("challengeId") or "")
        cid = str(body.get("clientDeviceId") or "")
        sig = str(body.get("signature") or "")
        chl = state.challenges.pop(chl_id, None)
        dev = state.trusted_devices.get(cid)
        if chl is None or dev is None or dev["revoked"] or chl["clientDeviceId"] != cid:
            return JSONResponse({"code": "device_not_trusted"}, status_code=401)
        valid = verify_device_auth_signature(
            public_key=dev["publicKey"],
            challenge_id=chl_id,
            nonce=chl["nonce"],
            server_device_id=state.server_device_id,
            access_mode="lan",
            client_device_id=cid,
            signature=sig,
        )
        if not valid:
            return JSONResponse({"code": "invalid_device_signature"}, status_code=401)
        grant_id = f"grt_{uuid4().hex[:12]}"
        token = f"tok_{uuid4().hex}"
        state.grants[token] = {
            "grantId": grant_id,
            "clientDeviceId": cid,
            "revoked": False,
        }
        return JSONResponse(
            {
                "status": "authorized",
                "serverDeviceId": state.server_device_id,
                "grantId": grant_id,
                "grantToken": token,
            }
        )

    @app.get("/api/room")
    async def api_rooms(request: Request) -> JSONResponse:
        token = request.cookies.get("conflua_lan_grant")
        if state._token_state(token) != "authorized":
            return JSONResponse(
                {"code": "grant_revoked", "error": "Grant revoked"}, status_code=401
            )
        state.room_fetch_count += 1
        return JSONResponse(state.rooms)

    @app.websocket("/api/channel/{channel_id}/event/stream")
    async def ws_event_stream(websocket: WebSocket, channel_id: str) -> None:
        del channel_id
        token = websocket.cookies.get("conflua_lan_grant")
        if state._token_state(token) != "authorized":
            await websocket.send_denial_response(
                JSONResponse({"code": "grant_revoked", "error": "Grant revoked"}, status_code=401)
            )
            return
        await websocket.accept()
        try:
            await websocket.send_json({"type": "ready"})
            while True:
                await websocket.receive_text()
        except WebSocketDisconnect:
            return

    return app


class _RunningMockPeer:
    def __init__(self, state: _MockLanPeerState) -> None:
        self.state = state
        self.port = _find_free_port()
        self.url = f"http://127.0.0.1:{self.port}"
        self._server: uvicorn.Server | None = None
        self._thread: threading.Thread | None = None

    def start(self) -> None:
        app = _build_mock_lan_peer_app(self.state)
        config = uvicorn.Config(app, host="127.0.0.1", port=self.port, log_level="error")
        self._server = uvicorn.Server(config)
        self._thread = threading.Thread(target=self._server.run, daemon=True)
        self._thread.start()
        deadline = time.monotonic() + 10.0
        while time.monotonic() < deadline:
            try:
                st, _h, _b = _http_call(f"{self.url}/lan/access", timeout=1.0)
                if st == 200:
                    return
            except (urllib.error.URLError, OSError, TimeoutError):
                time.sleep(0.05)
        raise AssertionError(f"Mock LAN peer failed to start on {self.url}")

    def stop(self) -> None:
        if self._server is not None:
            self._server.should_exit = True
        if self._thread is not None:
            self._thread.join(timeout=5.0)


async def _ws_connect_expect_close(ws_url: str) -> tuple[int, str]:
    async with websockets.connect(ws_url, open_timeout=5.0) as ws:
        try:
            await asyncio.wait_for(ws.recv(), timeout=5.0)
        except websockets.exceptions.ConnectionClosed as exc:
            code = exc.rcvd.code if exc.rcvd is not None else 0
            reason = exc.rcvd.reason if exc.rcvd is not None else ""
            return int(code), str(reason)
        raise AssertionError("Expected proxy WebSocket to close immediately with 4401")


def test_phase4_remote_peers_lifecycle_reconnect_cache_and_ws_4401_parity(tmp_path: Path) -> None:
    peer_state = _MockLanPeerState("peer-a-p4-0001", label="Peer A Workstation")
    peer_port1 = _RunningMockPeer(peer_state)
    peer_port2 = _RunningMockPeer(peer_state)

    with _run_server(tmp_path / "srv") as srv:
        base_url = srv["url"]

        # 1. Offline prepare returns 503 peer_offline and does NOT pollute /local/remote-peers.
        closed_port = _find_free_port()
        st, _h, b = _http_call(
            f"{base_url}/local/remote-peers/prepare",
            method="POST",
            json_body={"mode": "lan", "baseUrl": f"http://127.0.0.1:{closed_port}"},
        )
        assert st == 503, b
        assert json.loads(b)["code"] == "peer_offline"

        st, _h, b = _http_call(f"{base_url}/local/remote-peers")
        assert st == 200, b
        assert json.loads(b)["targets"] == []

        peer_port1.start()
        try:
            # 2. Explicit mismatched serverDeviceId -> 409 peer_device_changed, DB still empty.
            st, _h, b = _http_call(
                f"{base_url}/local/remote-peers/prepare",
                method="POST",
                json_body={
                    "mode": "lan",
                    "baseUrl": peer_port1.url,
                    "serverDeviceId": "other-device-99",
                },
            )
            assert st == 409, b
            assert json.loads(b)["code"] == "peer_device_changed"
            st, _h, b = _http_call(f"{base_url}/local/remote-peers")
            assert json.loads(b)["targets"] == []

            # 3. Unpaired prepare creates in-memory draft-* without writing to DB.
            st, _h, b = _http_call(
                f"{base_url}/local/remote-peers/prepare",
                method="POST",
                json_body={"mode": "lan", "baseUrl": peer_port1.url},
            )
            assert st == 200, b
            prep = json.loads(b)
            assert prep["state"] == "unpaired"
            draft_id = str(prep["target"]["targetId"])
            assert draft_id.startswith("draft-")
            assert prep["target"]["serverDeviceId"] == peer_state.server_device_id
            assert prep["target"]["label"] == peer_state.label

            st, _h, b = _http_call(f"{base_url}/local/remote-peers")
            assert json.loads(b)["targets"] == []

            # Unknown/expired draft-* returns 410 pairing_expired.
            st, _h, b = _http_call(f"{base_url}/local/remote-peers/draft-nonexistent/pairing/req-x")
            assert st == 410, b
            assert json.loads(b)["code"] == "pairing_expired"

            # Deleting draft removes it with 204.
            st, _h, b = _http_call(
                f"{base_url}/local/remote-peers/{draft_id}",
                method="DELETE",
            )
            assert st == 204, b

            # 4. Full draft-* pairing & claim promotes into persisted authorized target.
            st, _h, b = _http_call(
                f"{base_url}/local/remote-peers/prepare",
                method="POST",
                json_body={"mode": "lan", "baseUrl": peer_port1.url},
            )
            assert st == 200, b
            draft2_id = str(json.loads(b)["target"]["targetId"])
            assert draft2_id.startswith("draft-")

            st, _h, b = _http_call(
                f"{base_url}/local/remote-peers/{draft2_id}/pairing",
                method="POST",
                json_body={"deviceLabel": "Phase4 Client"},
            )
            assert st == 201, b
            ticket = json.loads(b)
            req_id = str(ticket["requestId"])
            assert ticket["status"] == "pending"

            peer_state.approve_pairing(req_id)
            st, _h, b = _http_call(f"{base_url}/local/remote-peers/{draft2_id}/pairing/{req_id}")
            assert st == 200, b
            assert json.loads(b)["status"] == "approved"

            st, _h, b = _http_call(
                f"{base_url}/local/remote-peers/{draft2_id}/pairing/{req_id}/claim",
                method="POST",
            )
            assert st == 200, b
            claimed = json.loads(b)
            assert claimed["status"] == "claimed"
            target1 = claimed["target"]
            target1_id = str(target1["targetId"])
            assert not target1_id.startswith("draft-")
            assert target1["status"] == "authorized"
            assert target1["hasGrant"] is True

            st, _h, b = _http_call(f"{base_url}/local/remote-peers")
            targets = json.loads(b)["targets"]
            assert len(targets) == 1 and targets[0]["targetId"] == target1_id

            # 5. /projects?refresh=false uses 15s cache; refresh=true re-fetches; offline keeps it.
            st, _h, b = _http_call(f"{base_url}/local/remote-peers/projects?refresh=false")
            assert st == 200, b
            proj1 = json.loads(b)
            assert len(proj1["peers"]) == 1
            assert proj1["peers"][0]["liveStatus"] == "online"
            assert len(proj1["peers"][0]["rooms"]) == 1
            synced_at = proj1["peers"][0]["syncedAt"]
            assert isinstance(synced_at, str) and synced_at
            assert peer_state.room_fetch_count == 1

            st, _h, b = _http_call(f"{base_url}/local/remote-peers/projects?refresh=false")
            assert st == 200, b
            assert peer_state.room_fetch_count == 1

            st, _h, b = _http_call(f"{base_url}/local/remote-peers/projects?refresh=true")
            assert st == 200, b
            assert peer_state.room_fetch_count == 2
            synced_at2 = json.loads(b)["peers"][0]["syncedAt"]
        finally:
            peer_port1.stop()

        # Peer port1 is now offline -> refresh=true reports offline while preserving cached rooms.
        st, _h, b = _http_call(f"{base_url}/local/remote-peers/projects?refresh=true")
        assert st == 200, b
        offline_proj = json.loads(b)
        assert offline_proj["peers"][0]["liveStatus"] == "offline"
        assert len(offline_proj["peers"][0]["rooms"]) == 1
        assert offline_proj["peers"][0]["syncedAt"] == synced_at2

        # 6. Peer A starts on a NEW LAN port -> silent device auth reconnects automatically!
        peer_port2.start()
        try:
            st, _h, b = _http_call(
                f"{base_url}/local/remote-peers/prepare",
                method="POST",
                json_body={"mode": "lan", "baseUrl": peer_port2.url},
            )
            assert st == 200, b
            reconn = json.loads(b)
            assert reconn["state"] == "authorized"
            target2 = reconn["target"]
            target2_id = str(target2["targetId"])
            assert not target2_id.startswith("draft-")
            assert target2["status"] == "authorized"
            assert target2["hasGrant"] is True
            assert target2["serverDeviceId"] == peer_state.server_device_id

            # 7. Revoke grant + untrust -> WebSocket proxy closes with 4401 peer_unauthorized.
            peer_state.revoke_all_grants(untrust=True)
            ws_base = base_url.replace("http://", "ws://", 1)
            ws_url = f"{ws_base}/local/remote-proxy/{target2_id}/api/channel/ch1/event/stream"
            close_code, close_reason = asyncio.run(_ws_connect_expect_close(ws_url))
            assert close_code == 4401, (close_code, close_reason)
            assert close_reason == "peer_unauthorized", (close_code, close_reason)

            # 8. Re-authorize via pairing on port2, then revoke & verify check_access persists.
            st, _h, b = _http_call(
                f"{base_url}/local/remote-peers/{target2_id}/pairing",
                method="POST",
                json_body={"deviceLabel": "Phase4 Client Re-pair"},
            )
            assert st == 201, b
            req2 = str(json.loads(b)["requestId"])
            peer_state.approve_pairing(req2)
            st, _h, b = _http_call(
                f"{base_url}/local/remote-peers/{target2_id}/pairing/{req2}/claim",
                method="POST",
            )
            assert st == 200, b
            assert json.loads(b)["target"]["status"] == "authorized"

            peer_state.revoke_all_grants(untrust=True)
            st, _h, b = _http_call(f"{base_url}/local/remote-peers/{target2_id}/access")
            assert st == 200, b
            acc = json.loads(b)
            assert acc["state"] == "revoked"
            assert acc["target"]["status"] == "revoked"
            assert acc["target"]["hasGrant"] is False

            # Confirm status="revoked" was persisted to DB.
            st, _h, b = _http_call(f"{base_url}/local/remote-peers")
            assert st == 200, b
            persisted = next(t for t in json.loads(b)["targets"] if t["targetId"] == target2_id)
            assert persisted["status"] == "revoked"
            assert persisted["hasGrant"] is False

            # Delete device scope removes all endpoints and clears projects cache.
            st, _h, b = _http_call(
                f"{base_url}/local/remote-peers/{target2_id}?scope=device",
                method="DELETE",
            )
            assert st == 204, b
            st, _h, b = _http_call(f"{base_url}/local/remote-peers/projects?refresh=false")
            assert st == 200, b
            assert json.loads(b)["peers"] == []
        finally:
            peer_port2.stop()
