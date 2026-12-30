from __future__ import annotations

import base64
import concurrent.futures
import hashlib
import json
import os
import socket
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path
from typing import Any
from uuid import uuid4

from contract.conftest import LiveServer, write_python_cli_stub

_WS_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"


def _api_request(
    server: LiveServer,
    method: str,
    path: str,
    *,
    body: dict[str, object] | None = None,
    timeout: float = 15.0,
) -> tuple[int, dict[str, str], bytes]:
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    headers: dict[str, str] = {}
    data: bytes | None = None
    if body is not None:
        data = json.dumps(body).encode("utf-8")
        headers["Content-Type"] = "application/json"
    req = urllib.request.Request(f"{server.url}{path}", data=data, method=method, headers=headers)
    try:
        with opener.open(req, timeout=timeout) as resp:
            return int(resp.status), {k.lower(): v for k, v in resp.headers.items()}, resp.read()
    except urllib.error.HTTPError as exc:
        return int(exc.code), {k.lower(): v for k, v in exc.headers.items()}, exc.read()


def _api_json(
    server: LiveServer,
    method: str,
    path: str,
    *,
    expected_status: int,
    body: dict[str, object] | None = None,
) -> Any:
    status, _hdrs, raw = _api_request(server, method, path, body=body)
    assert status == expected_status, (
        f"{method} {path} returned {status} (expected {expected_status}): "
        f"{raw.decode('utf-8', errors='replace')}"
    )
    return json.loads(raw.decode("utf-8")) if raw else None


def _make_stub_binaries(root: Path) -> tuple[dict[str, str], Path]:
    log_file = root / "codex_calls.jsonl"
    stub_codex = write_python_cli_stub(
        root / "stub-codex",
        f"""#!/usr/bin/env python3
import json, sys
from pathlib import Path
log = Path({str(log_file)!r})
def record(entry):
    with log.open("a", encoding="utf-8") as fh:
        fh.write(json.dumps(entry) + "\\n")
if "--version" in sys.argv:
    print("codex-cli 0.99.0")
    raise SystemExit(0)
loaded = {{"01960000-0000-7000-8000-000000000001"}}
archived = set()
active_turns = {{}}
thread_cwds = {{}}

def thread_obj(tid):
    status = "active" if tid in active_turns else "idle"
    return {{
        "id": tid,
        "modelProvider": "openai",
        "status": {{"type": status}},
        "name": "Stub Codex Thread",
        "preview": "Stub Codex Thread",
        "model": "gpt-5.4",
        "cwd": thread_cwds.get(tid, ""),
        "archived": tid in archived,
    }}

for raw in sys.stdin:
    line = raw.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {{}}
    record({{"method": method, "params": params}})
    if method == "initialize":
        result = {{"serverInfo": {{"name": "stub-codex"}}}}
    elif method == "initialized":
        continue
    elif method == "thread/list":
        want_archived = bool(params.get("archived"))
        req_cwd = params.get("cwd")
        if req_cwd:
            thread_cwds["01960000-0000-7000-8000-000000000001"] = req_cwd
        if want_archived:
            tids = sorted(archived)
        else:
            default_tid = "01960000-0000-7000-8000-000000000001"
            tids = [default_tid] if default_tid not in archived else []
        result = {{"data": [thread_obj(t) for t in tids]}}
    elif method == "thread/loaded/list":
        result = {{"data": sorted(loaded)}}
    elif method == "thread/read":
        tid = params.get("threadId", "01960000-0000-7000-8000-000000000001")
        result = {{"thread": thread_obj(tid)}}
    elif method == "thread/start":
        tid = "01960000-0000-7000-8000-000000000002"
        if params.get("cwd"):
            thread_cwds[tid] = params["cwd"]
        loaded.add(tid)
        archived.discard(tid)
        result = {{"thread": thread_obj(tid)}}
    elif method == "thread/resume":
        tid = params.get("threadId", "01960000-0000-7000-8000-000000000001")
        loaded.add(tid)
        archived.discard(tid)
        result = {{"thread": thread_obj(tid)}}
    elif method == "thread/unarchive":
        tid = params.get("threadId", "01960000-0000-7000-8000-000000000001")
        archived.discard(tid)
        result = {{}}
    elif method == "thread/archive":
        tid = params.get("threadId", "01960000-0000-7000-8000-000000000001")
        loaded.discard(tid)
        archived.add(tid)
        active_turns.pop(tid, None)
        result = {{}}
    elif method == "thread/queue/add":
        tid = params.get("threadId", "01960000-0000-7000-8000-000000000001")
        cid = params.get("clientUserMessageId", "")
        active_turns[tid] = "turn-stub-1"
        sys.stdout.write(
            json.dumps(
                {{
                    "jsonrpc": "2.0",
                    "method": "turn/started",
                    "params": {{
                        "threadId": tid,
                        "turn": {{"id": "turn-stub-1", "status": "inProgress"}},
                    }},
                }}
            )
            + "\\n"
        )
        result = {{"queuedSubmission": {{"id": "qs-stub-1", "clientUserMessageId": cid}}}}
    elif method == "thread/turns/list":
        tid = params.get("threadId", "01960000-0000-7000-8000-000000000001")
        turn_id = active_turns.get(tid)
        turn_rows = (
            [
                {{
                    "id": turn_id,
                    "status": "inProgress",
                    "items": [
                        {{
                            "type": "userMessage",
                            "id": "item-stub-1",
                            "content": [{{"type": "text", "text": "hello stub"}}],
                        }}
                    ],
                }}
            ]
            if turn_id
            else []
        )
        result = {{"data": turn_rows}}
    elif method == "turn/interrupt":
        tid = params.get("threadId", "01960000-0000-7000-8000-000000000001")
        active_turns.pop(tid, None)
        result = {{"interrupted": True}}
    elif method == "model/list":
        result = {{"data": [{{"id": "gpt-5.4", "displayName": "GPT 5.4", "isDefault": True}}]}}
    else:
        result = {{}}
    sys.stdout.write(json.dumps({{"jsonrpc": "2.0", "id": req_id, "result": result}}) + "\\n")
    sys.stdout.flush()
""",
    )
    stub_simple = """#!/usr/bin/env python3
import sys
if "--version" in sys.argv:
    print("stub-agent 1.2.3")
    raise SystemExit(0)
raise SystemExit(0)
"""
    stubs = {
        "codex": str(stub_codex),
        "claude": str(write_python_cli_stub(root / "stub-claude", stub_simple)),
        "agy": str(write_python_cli_stub(root / "stub-agy", stub_simple)),
        "grok": str(write_python_cli_stub(root / "stub-grok", stub_simple)),
    }
    return stubs, log_file


def _create_room_and_channel(server: LiveServer, workspace: Path) -> tuple[str, str, str]:
    workspace.mkdir(parents=True, exist_ok=True)
    room = _api_json(
        server,
        "POST",
        "/api/room",
        expected_status=201,
        body={"name": f"rt-{uuid4().hex[:6]}", "workspacePath": str(workspace)},
    )
    room_id = str(room["id"])
    issued = _api_json(
        server,
        "POST",
        f"/api/room/{room_id}/channel/issue-id",
        expected_status=200,
    )
    ch = _api_json(
        server,
        "POST",
        f"/api/room/{room_id}/channel",
        expected_status=201,
        body={
            "channelId": issued["channelId"],
            "name": "runtimes",
            "description": "",
            "useWorktree": False,
        },
    )
    channel_id = str(ch["id"])
    tree = _api_json(
        server,
        "GET",
        f"/api/channel/{channel_id}/member/tree",
        expected_status=200,
    )
    human_id = str(tree["members"][0]["id"])
    return room_id, channel_id, human_id


def _ws_read_text_frames(
    server_url: str, path: str, count: int = 1, timeout: float = 5.0
) -> list[str]:
    parsed = urllib.parse.urlparse(server_url)
    host = parsed.hostname or "127.0.0.1"
    port = parsed.port or 80
    key = base64.b64encode(os.urandom(16)).decode("ascii")
    expected_accept = base64.b64encode(
        hashlib.sha1((key + _WS_GUID).encode("ascii")).digest()
    ).decode("ascii")
    with socket.create_connection((host, port), timeout=timeout) as sock:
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

        frames: list[str] = []
        for _ in range(count):
            while len(rest) < 2:
                rest += sock.recv(4096)
            payload_len = rest[1] & 0x7F
            offset = 2
            if payload_len == 126:
                while len(rest) < 4:
                    rest += sock.recv(4096)
                payload_len = int.from_bytes(rest[2:4], "big")
                offset = 4
            elif payload_len == 127:
                while len(rest) < 10:
                    rest += sock.recv(4096)
                payload_len = int.from_bytes(rest[2:10], "big")
                offset = 10
            while len(rest) < offset + payload_len:
                chunk = sock.recv(4096)
                if not chunk:
                    break
                rest += chunk
            frames.append(rest[offset : offset + payload_len].decode("utf-8", errors="replace"))
            rest = rest[offset + payload_len :]
        return frames


def _read_sse_prefix(server: LiveServer, path: str, timeout: float = 5.0) -> str:
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    req = urllib.request.Request(f"{server.url}{path}", method="GET")
    with opener.open(req, timeout=timeout) as resp:
        assert resp.status == 200
        ctype = resp.headers.get("Content-Type", "")
        assert "text/event-stream" in ctype, ctype
        chunks: list[bytes] = []
        deadline = time.monotonic() + 1.0
        while time.monotonic() < deadline:
            line = resp.readline()
            if not line:
                break
            chunks.append(line)
            if b"data:" in line:
                break
        return b"".join(chunks).decode("utf-8", errors="replace")


def test_agent_setup_status_probes_stub_runtimes(core_server: LiveServer, tmp_path: Path) -> None:
    stubs, _log = _make_stub_binaries(tmp_path)
    _api_json(
        core_server,
        "PATCH",
        "/api/preferences",
        expected_status=200,
        body={
            "agents": {
                "codex": {"path": stubs["codex"]},
                "claude": {"path": stubs["claude"]},
                "antigravity": {"path": stubs["agy"]},
                "grok": {"path": stubs["grok"]},
            }
        },
    )

    setup = _api_json(
        core_server,
        "GET",
        "/api/preferences/agents/setup?refresh=true",
        expected_status=200,
    )
    assert "platform" in setup
    assert "agents" in setup
    agents = setup["agents"]
    for key in ("codex", "claude", "antigravity", "grok"):
        assert key in agents
        assert agents[key]["status"] == "installed", agents[key]
        assert agents[key]["version"], agents[key]

    # When running against Rust server, /api/agent-setup/status returns the identical shape.
    status_code, _hdrs, raw = _api_request(core_server, "GET", "/api/agent-setup/status")
    if status_code == 200:
        alias_payload = json.loads(raw.decode("utf-8"))
        assert set(alias_payload["agents"].keys()) == {"codex", "claude", "antigravity", "grok"}


def test_session_lifecycle_delivery_and_terminal_streams(
    core_server: LiveServer, tmp_path: Path
) -> None:
    stubs, codex_log = _make_stub_binaries(tmp_path)
    _api_json(
        core_server,
        "PATCH",
        "/api/preferences",
        expected_status=200,
        body={"agents": {"codex": {"path": stubs["codex"]}}},
    )
    workspace = core_server.root / f"ws-rt-{uuid4().hex[:8]}"
    _room_id, channel_id, _human_id = _create_room_and_channel(core_server, workspace)

    # Probe Rust-only runtime routes cleanly (keeps suite compatible with Python baseline).
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    probe_req = urllib.request.Request(
        f"{core_server.url}/api/terminal/nonexistent-check/events", method="GET"
    )
    try:
        with opener.open(probe_req, timeout=2.0) as probe_resp:
            assert probe_resp.status == 200
            assert "text/event-stream" in probe_resp.headers.get("Content-Type", "")
    except urllib.error.HTTPError as exc:
        if exc.code == 404:
            return
        raise

    sessions = _api_json(
        core_server,
        "GET",
        f"/api/channel/{channel_id}/session?runtime=codex",
        expected_status=200,
    )
    assert len(sessions) == 1
    session_id = str(sessions[0]["id"])
    assert session_id == "01960000-0000-7000-8000-000000000001"

    member = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member",
        expected_status=201,
        body={"name": "codex-bot"},
    )
    member_id = str(member["id"])
    _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/{member_id}/bind",
        expected_status=201,
        body={"sessionId": session_id},
    )

    # Publish a message mentioning the bound agent to trigger background DeliveryRunner.
    _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/message",
        expected_status=201,
        body={
            "publicationId": f"pub-rt-{uuid4().hex[:8]}",
            "content": "Run stub turn",
            "mentionedMemberIds": [member_id],
        },
    )

    deadline = time.monotonic() + 8.0
    queued_called = False
    while time.monotonic() < deadline:
        if codex_log.is_file():
            entries = [
                json.loads(line)
                for line in codex_log.read_text(encoding="utf-8").splitlines()
                if line.strip()
            ]
            if any(e.get("method") == "thread/queue/add" for e in entries):
                queued_called = True
                break
        time.sleep(0.1)
    assert queued_called, "Background DeliveryRunner must invoke stub Codex thread/queue/add"

    # Terminal SSE replays TurnStarted / TurnFinished activity frames.
    sse_body = _read_sse_prefix(core_server, f"/api/terminal/{session_id}/events")
    assert "event: terminal" in sse_body, sse_body

    # Terminal WebSocket sends ready handshake followed by initial snapshot frame.
    ws_frames = _ws_read_text_frames(
        core_server.url,
        f"/api/channel/{channel_id}/member/{member_id}/terminal/stream?format=events",
        count=2,
    )
    ready_payload = json.loads(ws_frames[0])
    assert ready_payload["type"] == "ready"
    assert ready_payload["protocol"] == "events"
    assert ready_payload["sessionId"] == session_id
    ws_payload = json.loads(ws_frames[1])
    assert ws_payload["type"] == "snapshot"
    assert len(ws_payload["events"]) >= 1

    # Interrupt & verify session close is protected while still bound, then unbind & close cleanly.
    intr = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/{member_id}/interrupt",
        expected_status=200,
    )
    assert intr["status"] == "interrupted"
    bound_err = _api_json(
        core_server,
        "POST",
        f"/api/session/{session_id}/close",
        expected_status=409,
    )
    assert bound_err["code"] == "session_bound_elsewhere"
    _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/{member_id}/unbind",
        expected_status=200,
    )
    closed = _api_json(
        core_server,
        "POST",
        f"/api/session/{session_id}/close",
        expected_status=200,
    )
    assert closed["status"] == "closed"


def test_concurrent_message_publish_assigns_unique_contiguous_seqs(
    core_server: LiveServer,
) -> None:
    workspace = core_server.root / f"ws-seq-{uuid4().hex[:8]}"
    room_id, channel_id, _human_id = _create_room_and_channel(core_server, workspace)
    member = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member",
        expected_status=201,
        body={"name": "target-bot"},
    )
    member_id = str(member["id"])

    # Unbound agent cannot receive messages on either Python or Rust backends.
    unbound_err = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/message",
        expected_status=422,
        body={
            "publicationId": f"pub-unbound-{uuid4().hex[:6]}",
            "content": "no session yet",
            "mentionedMemberIds": [member_id],
        },
    )
    assert unbound_err["code"] == "no_recipients"

    core_server.bind_test_session(
        room_id=room_id,
        channel_id=channel_id,
        member_id=member_id,
        session_id=str(uuid4()),
    )

    count = 12

    def publish_one(idx: int) -> int:
        msg = _api_json(
            core_server,
            "POST",
            f"/api/channel/{channel_id}/message",
            expected_status=201,
            body={
                "publicationId": f"pub-conc-{idx}-{uuid4().hex[:6]}",
                "content": f"concurrent-{idx}",
                "mentionedMemberIds": [member_id],
            },
        )
        return int(msg["seq"])

    with concurrent.futures.ThreadPoolExecutor(max_workers=6) as pool:
        seqs = sorted(pool.map(publish_one, range(count)))

    assert seqs == list(range(1, count + 1)), seqs
