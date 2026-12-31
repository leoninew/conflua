from __future__ import annotations

import base64
import contextlib
import hashlib
import json
import os
import socket
import struct
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path
from typing import Any
from uuid import uuid4

from contract.conftest import LiveServer

_WS_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"


def _raw_request(
    server: LiveServer,
    method: str,
    path: str,
    *,
    raw_body: bytes | None = None,
    headers: dict[str, str] | None = None,
    timeout: float = 10.0,
) -> tuple[int, dict[str, str], bytes]:
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    req_headers = dict(headers or {})
    request = urllib.request.Request(
        f"{server.url}{path}",
        data=raw_body,
        method=method,
        headers=req_headers,
    )
    try:
        with opener.open(request, timeout=timeout) as response:
            hdrs = {k.lower(): v for k, v in response.headers.items()}
            return int(response.status), hdrs, response.read()
    except urllib.error.HTTPError as exc:
        hdrs = {k.lower(): v for k, v in exc.headers.items()}
        return int(exc.code), hdrs, exc.read()


def _api_json(
    server: LiveServer,
    method: str,
    path: str,
    *,
    expected_status: int,
    body: dict[str, object] | None = None,
    headers: dict[str, str] | None = None,
) -> Any:
    req_headers = dict(headers or {})
    raw_body: bytes | None = None
    if body is not None:
        raw_body = json.dumps(body).encode("utf-8")
        req_headers.setdefault("Content-Type", "application/json")
    status, resp_hdrs, raw = _raw_request(
        server,
        method,
        path,
        raw_body=raw_body,
        headers=req_headers,
    )
    assert status == expected_status, (
        f"{method} {path}: expected {expected_status}, got {status}, body={raw!r}"
    )
    assert resp_hdrs.get("x-request-id"), f"missing X-Request-Id header on {method} {path}"
    return json.loads(raw.decode("utf-8")) if raw else None


def _assert_error(
    server: LiveServer,
    method: str,
    path: str,
    *,
    expected_status: int,
    expected_code: str,
    raw_body: bytes | None = None,
    headers: dict[str, str] | None = None,
) -> dict[str, Any]:
    status, resp_hdrs, raw = _raw_request(
        server,
        method,
        path,
        raw_body=raw_body,
        headers=headers,
    )
    assert status == expected_status, (
        f"{method} {path}: expected {expected_status}, got {status}, body={raw!r}"
    )
    assert resp_hdrs.get("x-request-id"), f"missing X-Request-Id header on {method} {path}"
    payload = json.loads(raw.decode("utf-8"))
    assert isinstance(payload, dict)
    assert payload.get("code") == expected_code, f"unexpected error payload: {payload!r}"
    assert isinstance(payload.get("error"), str) and payload["error"]
    assert isinstance(payload.get("requestId"), str) and payload["requestId"]
    return payload


class _SimpleWsClient:
    def __init__(self, sock: socket.socket, rest: bytes) -> None:
        self._sock = sock
        self._buf = bytearray(rest)

    @classmethod
    def connect(cls, server_url: str, path: str, timeout: float = 5.0) -> _SimpleWsClient:
        parsed = urllib.parse.urlparse(server_url)
        host = parsed.hostname or "127.0.0.1"
        port = parsed.port or 80
        key = base64.b64encode(os.urandom(16)).decode("ascii")
        expected_accept = base64.b64encode(
            hashlib.sha1((key + _WS_GUID).encode("ascii")).digest()
        ).decode("ascii")
        sock = socket.create_connection((host, port), timeout=timeout)
        sock.settimeout(timeout)
        req = (
            f"GET {path} HTTP/1.1\r\n"
            f"Host: {host}:{port}\r\n"
            "Upgrade: websocket\r\n"
            "Connection: Upgrade\r\n"
            f"Sec-WebSocket-Key: {key}\r\n"
            "Sec-WebSocket-Version: 13\r\n\r\n"
        )
        sock.sendall(req.encode("ascii"))
        buf = b""
        while b"\r\n\r\n" not in buf:
            chunk = sock.recv(4096)
            if not chunk:
                break
            buf += chunk
        header_bytes, rest = buf.split(b"\r\n\r\n", 1)
        header_text = header_bytes.decode("ascii", errors="replace")
        assert "101 Switching Protocols" in header_text, header_text
        assert f"sec-websocket-accept: {expected_accept}".lower() in header_text.lower()
        return cls(sock, rest)

    def _read_exact(self, n: int) -> bytes:
        while len(self._buf) < n:
            chunk = self._sock.recv(4096)
            if not chunk:
                raise EOFError("WebSocket closed unexpectedly")
            self._buf.extend(chunk)
        out = bytes(self._buf[:n])
        del self._buf[:n]
        return out

    def recv_frame(self) -> tuple[int, bytes]:
        hdr = self._read_exact(2)
        opcode = hdr[0] & 0x0F
        length = hdr[1] & 0x7F
        if length == 126:
            length = struct.unpack("!H", self._read_exact(2))[0]
        elif length == 127:
            length = struct.unpack("!Q", self._read_exact(8))[0]
        payload = self._read_exact(length) if length else b""
        return opcode, payload

    def send_text(self, text: str) -> None:
        payload = text.encode("utf-8")
        mask = os.urandom(4)
        header = bytearray([0x81])
        length = len(payload)
        if length < 126:
            header.append(0x80 | length)
        elif length < 65536:
            header.append(0x80 | 126)
            header.extend(struct.pack("!H", length))
        else:
            header.append(0x80 | 127)
            header.extend(struct.pack("!Q", length))
        masked = bytes(b ^ mask[i % 4] for i, b in enumerate(payload))
        self._sock.sendall(bytes(header) + mask + masked)

    def close(self) -> None:
        with contextlib.suppress(OSError):
            self._sock.close()


def _create_room_channel_members(
    server: LiveServer,
    workspace: Path,
) -> tuple[str, str, str, str, str, str, str]:
    workspace.mkdir(parents=True, exist_ok=True)
    room = _api_json(
        server,
        "POST",
        "/api/room",
        expected_status=201,
        body={"name": f"term-{uuid4().hex[:6]}", "workspacePath": str(workspace)},
    )
    room_id = str(room["id"])

    issued = _api_json(server, "POST", f"/api/room/{room_id}/channel/issue-id", expected_status=200)
    channel_id = str(issued["channelId"])
    _api_json(
        server,
        "POST",
        f"/api/room/{room_id}/channel",
        expected_status=201,
        body={
            "channelId": channel_id,
            "name": "active-term",
            "description": "",
            "useWorktree": False,
        },
    )

    issued_arch = _api_json(
        server, "POST", f"/api/room/{room_id}/channel/issue-id", expected_status=200
    )
    archived_channel_id = str(issued_arch["channelId"])
    _api_json(
        server,
        "POST",
        f"/api/room/{room_id}/channel",
        expected_status=201,
        body={
            "channelId": archived_channel_id,
            "name": "archived-term",
            "description": "",
            "useWorktree": False,
        },
    )
    _api_json(server, "POST", f"/api/channel/{archived_channel_id}/archive", expected_status=200)

    tree = _api_json(server, "GET", f"/api/channel/{channel_id}/member/tree", expected_status=200)
    human_id = str(next(m["id"] for m in tree["members"] if m["kind"] == "human"))

    unbound = _api_json(
        server,
        "POST",
        f"/api/channel/{channel_id}/member",
        expected_status=201,
        body={"name": "unbound-agent"},
    )
    unbound_id = str(unbound["id"])

    bound = _api_json(
        server,
        "POST",
        f"/api/channel/{channel_id}/member",
        expected_status=201,
        body={"name": "bound-agent"},
    )
    bound_id = str(bound["id"])
    session_id = str(uuid4())
    server.bind_test_session(
        room_id=room_id,
        channel_id=channel_id,
        member_id=bound_id,
        session_id=session_id,
        runtime="claude",
    )
    return room_id, channel_id, archived_channel_id, human_id, unbound_id, bound_id, session_id


def test_agent_setup_probe_validation_and_error_contracts_parity(
    core_server: LiveServer,
    tmp_path: Path,
) -> None:
    setup = _api_json(core_server, "GET", "/api/preferences/agents/setup", expected_status=200)
    assert setup["platform"] in {"windows", "macos", "linux"}
    assert isinstance(setup["canInstall"], bool)
    assert isinstance(setup["canOpenLoginTerminal"], bool)
    assert set(setup["agents"].keys()) == {"codex", "antigravity", "grok", "claude"}

    single = _api_json(
        core_server,
        "GET",
        "/api/preferences/agents/codex/setup?refresh=true",
        expected_status=200,
    )
    assert single["agent"]["runtime"] == "codex"
    assert "guide" in single["agent"]

    # GET /install returns empty job/agent before any install starts.
    empty_status = _api_json(
        core_server,
        "GET",
        "/api/preferences/agents/codex/install",
        expected_status=200,
    )
    assert empty_status == {"job": None, "agent": None}

    # Invalid query params & invalid runtime must return 422 validation_error JSON (never 400 text).
    for path in (
        "/api/preferences/agents/codex/install?after=-1",
        "/api/preferences/agents/codex/install?after=abc",
        "/api/preferences/agents/setup?refresh=notabool",
        "/api/preferences/agents/unknown/setup",
    ):
        _assert_error(
            core_server,
            "GET",
            path,
            expected_status=422,
            expected_code="validation_error",
        )

    # POST /install requires strict JSON {"confirmed": true} with no unknown fields.
    invalid_install_cases: list[tuple[bytes | None, dict[str, str]]] = [
        (None, {}),
        (b'{"confirmed":true}', {"Content-Type": "text/plain"}),
        (b"{}", {"Content-Type": "application/json"}),
        (b'{"confirmed":false}', {"Content-Type": "application/json"}),
        (b'{"confirmed":1}', {"Content-Type": "application/json"}),
        (b'{"confirmed":"true"}', {"Content-Type": "application/json"}),
        (b'{"confirmed":true,"extra":1}', {"Content-Type": "application/json"}),
    ]
    for raw_body, headers in invalid_install_cases:
        _assert_error(
            core_server,
            "POST",
            "/api/preferences/agents/codex/install",
            expected_status=422,
            expected_code="validation_error",
            raw_body=raw_body,
            headers=headers,
        )

    # POST /install/cancel without an active or prior job -> 404 agent_install_not_found.
    _assert_error(
        core_server,
        "POST",
        "/api/preferences/agents/codex/install/cancel",
        expected_status=404,
        expected_code="agent_install_not_found",
    )

    # Point grok to a guaranteed-missing explicit path so login-terminal returns 409.
    missing_path = str(tmp_path / "definitely-missing-grok-binary")
    _api_json(
        core_server,
        "PATCH",
        "/api/preferences",
        expected_status=200,
        body={"agents": {"grok": {"path": missing_path}}},
    )
    try:
        _assert_error(
            core_server,
            "POST",
            "/api/preferences/agents/grok/login-terminal",
            expected_status=409,
            expected_code="agent_not_installed",
        )
    finally:
        _api_json(
            core_server,
            "PATCH",
            "/api/preferences",
            expected_status=200,
            body={"agents": {"grok": {"path": "grok"}}},
        )


def test_agent_setup_origin_guard_parity(core_server: LiveServer) -> None:
    bad_origins = (
        "https://evil.example",
        "http://127.0.0.1.evil.example",
        "http://127.0.0.1:0",
        "http://127.0.0.1:65536",
    )
    for bad_origin in bad_origins:
        _assert_error(
            core_server,
            "POST",
            "/api/preferences/agents/codex/install",
            expected_status=403,
            expected_code="local_only_operation",
            raw_body=b'{"confirmed":true}',
            headers={"Content-Type": "application/json", "Origin": bad_origin},
        )
        _assert_error(
            core_server,
            "POST",
            "/api/preferences/agents/codex/install/cancel",
            expected_status=403,
            expected_code="local_only_operation",
            headers={"Origin": bad_origin},
        )
        _assert_error(
            core_server,
            "POST",
            "/api/preferences/agents/codex/login-terminal",
            expected_status=403,
            expected_code="local_only_operation",
            headers={"Origin": bad_origin},
        )
        downgraded = _api_json(
            core_server,
            "GET",
            "/api/preferences/agents/setup",
            expected_status=200,
            headers={"Origin": bad_origin},
        )
        assert downgraded["canInstall"] is False
        assert downgraded["canOpenLoginTerminal"] is False
        assert downgraded["agents"]["codex"]["installJob"] is None

        downgraded_install = _api_json(
            core_server,
            "GET",
            "/api/preferences/agents/codex/install",
            expected_status=200,
            headers={"Origin": bad_origin},
        )
        assert downgraded_install == {"job": None, "agent": None}

    # Valid loopback origins pass the local guard (404 from missing job rather than 403).
    for good_origin in (
        "http://127.0.0.1:9081",
        "https://localhost:5173",
        "http://[::1]:8080",
    ):
        _assert_error(
            core_server,
            "POST",
            "/api/preferences/agents/codex/install/cancel",
            expected_status=404,
            expected_code="agent_install_not_found",
            headers={"Origin": good_origin},
        )


def test_member_terminal_ws_validation_handshake_ping_and_global_limit_parity(
    core_server: LiveServer,
) -> None:
    workspace = core_server.root / f"ws-term-parity-{uuid4().hex[:8]}"
    (
        _room_id,
        channel_id,
        archived_channel_id,
        human_id,
        unbound_id,
        bound_id,
        session_id,
    ) = _create_room_channel_members(core_server, workspace)

    # 1. Channel/member validation errors: 4404 / 4409 / 4404 / 4400.
    error_cases = [
        (f"/api/channel/missing-ch/member/{bound_id}/terminal/stream?format=events", 4404, None),
        (
            f"/api/channel/{archived_channel_id}/member/{bound_id}/terminal/stream?format=events",
            4409,
            "channel_archived",
        ),
        (
            f"/api/channel/{channel_id}/member/missing-member/terminal/stream?format=events",
            4404,
            "member_not_found",
        ),
        (
            f"/api/channel/{channel_id}/member/{human_id}/terminal/stream?format=events",
            4400,
            "member_terminal_unsupported",
        ),
        (
            f"/api/channel/{channel_id}/member/{unbound_id}/terminal/stream?format=events",
            4400,
            "member_terminal_unsupported",
        ),
    ]
    for path, expected_close, expected_code in error_cases:
        ws = _SimpleWsClient.connect(core_server.url, path)
        try:
            op1, payload1 = ws.recv_frame()
            assert op1 == 1
            err_frame = json.loads(payload1.decode("utf-8"))
            assert err_frame["type"] == "error"
            if expected_code is not None:
                assert err_frame["code"] == expected_code
            op2, close_payload = ws.recv_frame()
            assert op2 == 8
            assert struct.unpack("!H", close_payload[:2])[0] == expected_close
        finally:
            ws.close()

    # 2. NUL byte in path -> rejected at handshake (HTTP 403 on Uvicorn) or WS Close 1008 (Rust)
    parsed = urllib.parse.urlparse(core_server.url)
    host = parsed.hostname or "127.0.0.1"
    port = parsed.port or 80
    key = base64.b64encode(os.urandom(16)).decode("ascii")
    with socket.create_connection((host, port), timeout=5.0) as sock:
        sock.settimeout(5.0)
        nul_path = f"/api/channel/bad%00ch/member/{bound_id}/terminal/stream?format=events"
        req = (
            f"GET {nul_path} HTTP/1.1\r\n"
            f"Host: {host}:{port}\r\n"
            "Upgrade: websocket\r\n"
            "Connection: Upgrade\r\n"
            f"Sec-WebSocket-Key: {key}\r\n"
            "Sec-WebSocket-Version: 13\r\n\r\n"
        )
        sock.sendall(req.encode("ascii"))
        buf = b""
        while b"\r\n\r\n" not in buf:
            chunk = sock.recv(4096)
            if not chunk:
                break
            buf += chunk
        header_bytes, rest = buf.split(b"\r\n\r\n", 1)
        header_text = header_bytes.decode("ascii", errors="replace")
        if "101 Switching Protocols" in header_text:
            nul_ws = _SimpleWsClient(sock, rest)
            op, close_payload = nul_ws.recv_frame()
            assert op == 8
            assert struct.unpack("!H", close_payload[:2])[0] == 1008
        else:
            assert "403" in header_text or "422" in header_text, header_text

    # 3. Valid bound member (events & ansi) -> ready + ping/pong
    for fmt in ("events", "ansi"):
        ws = _SimpleWsClient.connect(
            core_server.url,
            f"/api/channel/{channel_id}/member/{bound_id}/terminal/stream?format={fmt}",
        )
        try:
            op, raw = ws.recv_frame()
            assert op == 1
            ready = json.loads(raw.decode("utf-8"))
            assert ready["type"] == "ready"
            assert ready["protocol"] == fmt
            assert ready["runtime"] == "claude"
            assert ready["sessionId"] == session_id
            assert isinstance(ready["hasHistory"], bool)

            ws.send_text(json.dumps({"type": "ping", "nonce": f"nonce-{fmt}"}))
            pong_op, pong_raw = ws.recv_frame()
            assert pong_op == 1
            assert json.loads(pong_raw.decode("utf-8")) == {
                "type": "pong",
                "nonce": f"nonce-{fmt}",
            }
        finally:
            ws.close()

    # 4. Global max_subscriptions=16 enforced on same session; 17th gets 4429.
    open_clients: list[_SimpleWsClient] = []
    try:
        for _ in range(16):
            client = _SimpleWsClient.connect(
                core_server.url,
                f"/api/channel/{channel_id}/member/{bound_id}/terminal/stream?format=events",
            )
            op, raw = client.recv_frame()
            assert op == 1
            assert json.loads(raw.decode("utf-8"))["type"] == "ready"
            open_clients.append(client)

        overflow = _SimpleWsClient.connect(
            core_server.url,
            f"/api/channel/{channel_id}/member/{bound_id}/terminal/stream?format=events",
        )
        try:
            op1, payload1 = overflow.recv_frame()
            assert op1 == 1
            err_frame = json.loads(payload1.decode("utf-8"))
            assert err_frame["type"] == "error"
            assert err_frame["code"] == "terminal_limit_reached"
            op2, close_payload = overflow.recv_frame()
            assert op2 == 8
            assert struct.unpack("!H", close_payload[:2])[0] == 4429
        finally:
            overflow.close()
    finally:
        for client in open_clients:
            client.close()


def test_rust_extensions_agent_setup_alias_and_terminal_sse_contracts(
    core_server: LiveServer,
) -> None:
    status, _hdrs, raw = _raw_request(core_server, "GET", "/api/agent-setup/status")
    if status == 404:
        return  # Python baseline does not expose Rust-only aliases / SSE routes.

    assert status == 200
    alias_data = json.loads(raw.decode("utf-8"))
    assert set(alias_data["agents"].keys()) == {"codex", "antigravity", "grok", "claude"}

    # Alias routes inherit identical body validation and local origin guard.
    _assert_error(
        core_server,
        "POST",
        "/api/agent-setup/codex/install",
        expected_status=422,
        expected_code="validation_error",
        raw_body=b'{"confirmed":false}',
        headers={"Content-Type": "application/json"},
    )
    _assert_error(
        core_server,
        "POST",
        "/api/agent-setup/codex/install",
        expected_status=403,
        expected_code="local_only_operation",
        raw_body=b'{"confirmed":true}',
        headers={"Content-Type": "application/json", "Origin": "https://evil.example"},
    )

    # SSE endpoint enforces global max_subscriptions=16 and returns 429 with requestId.
    sid = str(uuid4())
    open_ws: list[_SimpleWsClient] = []
    try:
        for _ in range(16):
            ws = _SimpleWsClient.connect(core_server.url, f"/api/terminal/{sid}/ws?format=events")
            op, raw_frame = ws.recv_frame()
            assert op == 1
            assert json.loads(raw_frame.decode("utf-8"))["type"] == "ready"
            open_ws.append(ws)

        _assert_error(
            core_server,
            "GET",
            f"/api/terminal/{sid}/events",
            expected_status=429,
            expected_code="terminal_limit_reached",
        )
    finally:
        for ws in open_ws:
            ws.close()
