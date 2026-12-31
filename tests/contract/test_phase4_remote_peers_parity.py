from __future__ import annotations

import base64
import contextlib
import hashlib
import json
import socket
import subprocess
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Iterator
from datetime import UTC, datetime, timedelta
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any
from uuid import uuid4

from contract.conftest import (
    _prepare_isolated_dirs,
    default_server_command,
    read_json_line,
    terminate_process,
)
from contract.support import verify_device_auth_signature, ws_read_first_text_and_close

_WS_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"


def _find_free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
        sock.bind(("127.0.0.1", 0))
        return int(sock.getsockname()[1])


def _target_server_command() -> tuple[str, ...]:
    return default_server_command()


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


def _extract_cookie(header_value: str | None, name: str) -> str | None:
    if not header_value:
        return None
    for part in header_value.split(";"):
        key, sep, val = part.strip().partition("=")
        if sep and key == name:
            return val
    return None


def _make_mock_lan_peer_handler(state: _MockLanPeerState) -> type[BaseHTTPRequestHandler]:
    class Handler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def log_message(self, format: str, *args: Any) -> None:  # noqa: A002
            return

        def _send_json(self, payload: Any, status: int = 200) -> None:
            raw = json.dumps(payload).encode("utf-8")
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(raw)))
            self.send_header("Connection", "close")
            self.end_headers()
            self.wfile.write(raw)

        def _read_json(self) -> dict[str, Any]:
            length = int(self.headers.get("Content-Length") or "0")
            raw = self.rfile.read(length) if length > 0 else b"{}"
            data = json.loads(raw.decode("utf-8"))
            return data if isinstance(data, dict) else {}

        def do_GET(self) -> None:  # noqa: N802
            path = urllib.parse.urlsplit(self.path).path
            if path == "/lan/access":
                auth = self.headers.get("Authorization")
                token = auth[7:].strip() if auth and auth.lower().startswith("bearer ") else None
                self._send_json(
                    {
                        "state": state._token_state(token),
                        "serverDeviceId": state.server_device_id,
                        "label": state.label,
                    }
                )
                return
            if path.startswith("/lan/pairing/"):
                request_id = path.removeprefix("/lan/pairing/")
                claim = self.headers.get("X-Conflua-Pairing-Claim")
                rec = state.pairings.get(request_id)
                if rec is None or (rec["claimSecret"] and rec["claimSecret"] != claim):
                    self._send_json({"code": "pairing_expired"}, status=410)
                    return
                self._send_json(
                    {
                        "requestId": rec["requestId"],
                        "confirmCode": rec["confirmCode"],
                        "status": rec["status"],
                        "expiresAt": rec["expiresAt"],
                        "serverDeviceId": state.server_device_id,
                    }
                )
                return
            if path == "/api/room":
                token = _extract_cookie(self.headers.get("Cookie"), "conflua_lan_grant")
                if state._token_state(token) != "authorized":
                    self._send_json({"code": "grant_revoked", "error": "Grant revoked"}, status=401)
                    return
                state.room_fetch_count += 1
                self._send_json(state.rooms)
                return
            if path.startswith("/api/channel/") and path.endswith("/event/stream"):
                token = _extract_cookie(self.headers.get("Cookie"), "conflua_lan_grant")
                if state._token_state(token) != "authorized":
                    self._send_json({"code": "grant_revoked", "error": "Grant revoked"}, status=401)
                    return
                ws_key = self.headers.get("Sec-WebSocket-Key", "")
                accept = base64.b64encode(
                    hashlib.sha1(f"{ws_key}{_WS_GUID}".encode("ascii")).digest()
                ).decode("ascii")
                self.send_response(101, "Switching Protocols")
                self.send_header("Upgrade", "websocket")
                self.send_header("Connection", "Upgrade")
                self.send_header("Sec-WebSocket-Accept", accept)
                self.end_headers()
                ready_bytes = json.dumps({"type": "ready"}).encode("utf-8")
                self.wfile.write(bytes([0x81, len(ready_bytes)]) + ready_bytes)
                self.wfile.flush()
                with contextlib.suppress(OSError):
                    self.connection.settimeout(5.0)
                    self.connection.recv(1024)
                return
            self._send_json({"code": "not_found"}, status=404)

        def do_POST(self) -> None:  # noqa: N802
            path = urllib.parse.urlsplit(self.path).path
            if path == "/lan/pairing":
                body = self._read_json()
                claim = self.headers.get("X-Conflua-Pairing-Claim") or ""
                req_id = f"pair_{uuid4().hex[:12]}"
                expires_at = (datetime.now(UTC) + timedelta(seconds=120)).isoformat()
                state.pairings[req_id] = {
                    "requestId": req_id,
                    "confirmCode": "123456",
                    "status": "pending",
                    "expiresAt": expires_at,
                    "serverDeviceId": state.server_device_id,
                    "claimSecret": claim,
                    "clientDeviceId": body.get("clientDeviceId"),
                    "clientPublicKey": body.get("clientPublicKey"),
                }
                self._send_json(
                    {
                        "requestId": req_id,
                        "confirmCode": "123456",
                        "status": "pending",
                        "expiresAt": expires_at,
                        "serverDeviceId": state.server_device_id,
                    },
                    status=200,
                )
                return
            if path.startswith("/lan/pairing/") and path.endswith("/claim"):
                request_id = path.removeprefix("/lan/pairing/").removesuffix("/claim")
                claim = self.headers.get("X-Conflua-Pairing-Claim")
                rec = state.pairings.get(request_id)
                if rec is None or rec["status"] != "approved":
                    self._send_json({"code": "pairing_not_approved"}, status=409)
                    return
                if rec["claimSecret"] and rec["claimSecret"] != claim:
                    self._send_json({"code": "pairing_claim_mismatch"}, status=403)
                    return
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
                self._send_json(
                    {
                        "status": "claimed",
                        "serverDeviceId": state.server_device_id,
                        "grantId": grant_id,
                        "grantToken": token,
                    }
                )
                return
            if path == "/lan/auth/challenge":
                body = self._read_json()
                cid = str(body.get("clientDeviceId") or "")
                dev = state.trusted_devices.get(cid)
                if dev is None or dev["revoked"]:
                    self._send_json({"code": "device_not_trusted"}, status=401)
                    return
                chl_id = f"chl_{uuid4().hex[:12]}"
                nonce = uuid4().hex
                expires_at = (datetime.now(UTC) + timedelta(seconds=30)).isoformat()
                state.challenges[chl_id] = {
                    "challengeId": chl_id,
                    "nonce": nonce,
                    "clientDeviceId": cid,
                    "expiresAt": expires_at,
                }
                self._send_json(
                    {
                        "challengeId": chl_id,
                        "nonce": nonce,
                        "serverDeviceId": state.server_device_id,
                        "expiresAt": expires_at,
                    }
                )
                return
            if path == "/lan/auth/exchange":
                body = self._read_json()
                chl_id = str(body.get("challengeId") or "")
                cid = str(body.get("clientDeviceId") or "")
                sig = str(body.get("signature") or "")
                chl = state.challenges.pop(chl_id, None)
                dev = state.trusted_devices.get(cid)
                if chl is None or dev is None or dev["revoked"] or chl["clientDeviceId"] != cid:
                    self._send_json({"code": "device_not_trusted"}, status=401)
                    return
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
                    self._send_json({"code": "invalid_device_signature"}, status=401)
                    return
                grant_id = f"grt_{uuid4().hex[:12]}"
                token = f"tok_{uuid4().hex}"
                state.grants[token] = {
                    "grantId": grant_id,
                    "clientDeviceId": cid,
                    "revoked": False,
                }
                self._send_json(
                    {
                        "status": "authorized",
                        "serverDeviceId": state.server_device_id,
                        "grantId": grant_id,
                        "grantToken": token,
                    }
                )
                return
            self._send_json({"code": "not_found"}, status=404)

    return Handler


class _RunningMockPeer:
    def __init__(self, state: _MockLanPeerState) -> None:
        self.state = state
        self.port = _find_free_port()
        self.url = f"http://127.0.0.1:{self.port}"
        self._server: ThreadingHTTPServer | None = None
        self._thread: threading.Thread | None = None

    def start(self) -> None:
        handler_cls = _make_mock_lan_peer_handler(self.state)
        self._server = ThreadingHTTPServer(("127.0.0.1", self.port), handler_cls)
        self._thread = threading.Thread(target=self._server.serve_forever, daemon=True)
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
            self._server.shutdown()
            self._server.server_close()
        if self._thread is not None:
            self._thread.join(timeout=5.0)


def _ws_connect_expect_close(ws_url: str) -> tuple[int, str]:
    _first_text, close_code, close_reason = ws_read_first_text_and_close(ws_url, timeout=5.0)
    if close_code is None:
        raise AssertionError("Expected proxy WebSocket to close immediately with 4401")
    return close_code, close_reason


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
            close_code, close_reason = _ws_connect_expect_close(ws_url)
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
