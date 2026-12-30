from __future__ import annotations

import json
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any
from uuid import uuid4

from contract.conftest import LiveServer, write_python_cli_stub


def _api_request(
    server: LiveServer,
    method: str,
    path: str,
    *,
    body: dict[str, object] | None = None,
    raw_body: bytes | None = None,
    content_type: str | None = None,
    timeout: float = 15.0,
) -> tuple[int, dict[str, str], bytes]:
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    headers: dict[str, str] = {}
    data: bytes | None = raw_body
    if body is not None:
        data = json.dumps(body).encode("utf-8")
        headers["Content-Type"] = content_type or "application/json"
    elif content_type is not None:
        headers["Content-Type"] = content_type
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
    raw_body: bytes | None = None,
    content_type: str | None = None,
) -> Any:
    status, _hdrs, raw = _api_request(
        server,
        method,
        path,
        body=body,
        raw_body=raw_body,
        content_type=content_type,
    )
    assert status == expected_status, (
        f"{method} {path} returned {status} (expected {expected_status}): "
        f"{raw.decode('utf-8', errors='replace')}"
    )
    return json.loads(raw.decode("utf-8")) if raw else None


def _assert_error(
    server: LiveServer,
    method: str,
    path: str,
    *,
    expected_status: int,
    expected_code: str,
    body: dict[str, object] | None = None,
    raw_body: bytes | None = None,
    content_type: str | None = None,
) -> dict[str, Any]:
    payload = _api_json(
        server,
        method,
        path,
        expected_status=expected_status,
        body=body,
        raw_body=raw_body,
        content_type=content_type,
    )
    assert isinstance(payload, dict)
    assert payload.get("code") == expected_code, f"unexpected error payload: {payload!r}"
    assert isinstance(payload.get("error"), str) and payload["error"]
    assert isinstance(payload.get("requestId"), str) and payload["requestId"]
    return payload


def _write_dual_stub_codex(
    root: Path,
    *,
    start_unpersisted: bool = True,
) -> Path:
    """Create a local dual-protocol stub Codex CLI (Python WS proxy + Rust stdio JSON-RPC)."""
    state_file = root / f"stub_codex_p7_state_{uuid4().hex[:8]}.json"
    state_file.write_text(
        json.dumps(
            {
                "threads": [],
                "startUnpersisted": start_unpersisted,
            }
        ),
        encoding="utf-8",
    )
    return write_python_cli_stub(
        root / f"stub-codex-phase7-{uuid4().hex[:6]}",
        f"""#!/usr/bin/env python3
import base64
import contextlib
import hashlib
import json
import os
import struct
import sys
import time
import uuid
from pathlib import Path

STATE_FILE = Path({str(state_file)!r})
LOCK_FILE = Path({str(state_file) + ".lock"!r})
WS_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"

if "--version" in sys.argv:
    print("codex-cli 0.99.0")
    raise SystemExit(0)
if "daemon" in sys.argv:
    raise SystemExit(0)


@contextlib.contextmanager
def file_lock(lock_path: Path):
    lock_path.parent.mkdir(parents=True, exist_ok=True)
    with lock_path.open("a+b") as lf:
        if os.name == "nt":
            import msvcrt

            lf.seek(0)
            while True:
                try:
                    msvcrt.locking(lf.fileno(), msvcrt.LK_NBLCK, 1)
                    break
                except OSError:
                    time.sleep(0.01)
            try:
                yield
            finally:
                lf.seek(0)
                msvcrt.locking(lf.fileno(), msvcrt.LK_UNLCK, 1)
        else:
            import fcntl

            fcntl.flock(lf.fileno(), fcntl.LOCK_EX)
            try:
                yield
            finally:
                fcntl.flock(lf.fileno(), fcntl.LOCK_UN)


def find_thread(state, tid):
    for th in state["threads"]:
        if th["id"].lower() == tid.lower():
            return th
    return None


def public_thread(th):
    return {{
        "id": th["id"],
        "modelProvider": th.get("modelProvider", "openai"),
        "status": th.get("status", {{"type": "idle"}}),
        "name": th.get("name", ""),
        "preview": th.get("preview", th.get("name", "")),
        "model": th.get("model", "gpt-5.4"),
        "cwd": th.get("cwd"),
        "archived": bool(th.get("archived", False)),
        **(
            {{"reasoningEffort": th["reasoningEffort"]}}
            if th.get("reasoningEffort")
            else {{}}
        ),
    }}


def handle_rpc(msg):
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {{}}
    if method == "initialized" or req_id is None:
        return None

    with file_lock(LOCK_FILE):
        state = json.loads(STATE_FILE.read_text(encoding="utf-8"))
        dirty = False
        error = None
        result = {{}}

        if method == "initialize":
            result = {{"serverInfo": {{"name": "stub-codex-phase7"}}}}
        elif method == "model/list":
            result = {{
                "data": [
                    {{
                        "id": "gpt-5.4",
                        "model": "gpt-5.4",
                        "displayName": "GPT 5.4",
                        "description": "Stub model",
                        "hidden": False,
                        "defaultReasoningEffort": "medium",
                        "supportedReasoningEfforts": [
                            {{"reasoningEffort": "medium"}},
                            {{"reasoningEffort": "high"}},
                        ],
                        "isDefault": True,
                    }}
                ],
                "nextCursor": None,
            }}
        elif method == "thread/list":
            archived = params.get("archived")
            cwd_filter = params.get("cwd")
            data = []
            for th in state["threads"]:
                if th.get("unpersisted"):
                    continue
                if archived is not None and bool(th.get("archived", False)) != bool(archived):
                    continue
                if cwd_filter and th.get("cwd"):
                    if os.path.realpath(th["cwd"]) != os.path.realpath(cwd_filter) and (
                        th["cwd"] != cwd_filter
                    ):
                        continue
                data.append(public_thread(th))
            result = {{"data": data, "nextCursor": None}}
        elif method == "thread/loaded/list":
            offline_types = ("offline", "notLoaded", "unavailable")
            loaded = [
                th["id"]
                for th in state["threads"]
                if not th.get("archived", False)
                and (th.get("status") or {{}}).get("type") not in offline_types
            ]
            result = {{"data": loaded, "nextCursor": None}}
        elif method == "thread/read":
            tid = params.get("threadId", "")
            th = find_thread(state, tid)
            if th is None:
                error = {{"code": -32000, "message": "thread not found"}}
            elif th.get("unpersisted"):
                error = {{
                    "code": -32600,
                    "message": f"no rollout found for thread id {{tid}}",
                }}
            else:
                result = {{"thread": public_thread(th)}}
        elif method == "thread/start":
            tid = str(uuid.uuid4())
            model = params.get("model") or "gpt-5.4"
            cfg = params.get("config") or {{}}
            effort = cfg.get("model_reasoning_effort")
            th = {{
                "id": tid,
                "modelProvider": "openai",
                "status": {{"type": "idle"}},
                "name": "Fresh Phase7 Thread",
                "preview": "Fresh Phase7 Thread",
                "model": model,
                "cwd": params.get("cwd"),
                "archived": False,
                "unpersisted": bool(state.get("startUnpersisted", False)),
            }}
            if effort:
                th["reasoningEffort"] = effort
            state["threads"].append(th)
            dirty = True
            result = {{"thread": public_thread(th), "model": model}}
            if effort:
                result["reasoningEffort"] = effort
        else:
            result = {{}}

        if dirty:
            STATE_FILE.write_text(json.dumps(state), encoding="utf-8")

    if error is not None:
        return {{"jsonrpc": "2.0", "id": req_id, "error": error}}
    return {{"jsonrpc": "2.0", "id": req_id, "result": result}}


def read_exact(stream, n):
    buf = bytearray()
    while len(buf) < n:
        chunk = stream.read(n - len(buf))
        if not chunk:
            return None
        buf.extend(chunk)
    return bytes(buf)


def ws_send(stream, opcode, payload):
    header = bytearray([0x80 | opcode])
    length = len(payload)
    if length < 126:
        header.append(length)
    elif length < 65536:
        header.append(126)
        header.extend(struct.pack("!H", length))
    else:
        header.append(127)
        header.extend(struct.pack("!Q", length))
    stream.write(bytes(header) + payload)
    stream.flush()


def run_ws_proxy():
    inp = sys.stdin.buffer
    out = sys.stdout.buffer
    header_buf = bytearray()
    while b"\\r\\n\\r\\n" not in header_buf:
        ch = inp.read(1)
        if not ch:
            return
        header_buf.extend(ch)
    ws_key = ""
    for line in header_buf.decode("ascii", errors="replace").split("\\r\\n"):
        if line.lower().startswith("sec-websocket-key:"):
            ws_key = line.split(":", 1)[1].strip()
    digest = hashlib.sha1((ws_key + WS_GUID).encode("ascii")).digest()
    accept = base64.b64encode(digest).decode("ascii")
    out.write(
        (
            "HTTP/1.1 101 Switching Protocols\\r\\n"
            "Upgrade: websocket\\r\\n"
            "Connection: Upgrade\\r\\n"
            f"Sec-WebSocket-Accept: {{accept}}\\r\\n\\r\\n"
        ).encode("ascii")
    )
    out.flush()

    while True:
        hdr = read_exact(inp, 2)
        if not hdr:
            return
        opcode = hdr[0] & 0x0F
        masked = (hdr[1] & 0x80) != 0
        length = hdr[1] & 0x7F
        if length == 126:
            ext = read_exact(inp, 2)
            if not ext:
                return
            length = struct.unpack("!H", ext)[0]
        elif length == 127:
            ext = read_exact(inp, 8)
            if not ext:
                return
            length = struct.unpack("!Q", ext)[0]
        mask_key = read_exact(inp, 4) if masked else b""
        payload = read_exact(inp, length)
        if payload is None:
            return
        if masked:
            payload = bytes(b ^ mask_key[i % 4] for i, b in enumerate(payload))
        if opcode == 8:
            ws_send(out, 8, b"")
            return
        if opcode == 9:
            ws_send(out, 10, payload)
            continue
        if opcode in (1, 2):
            msg = json.loads(payload.decode("utf-8"))
            resp = handle_rpc(msg)
            if resp is not None:
                ws_send(out, 1, json.dumps(resp).encode("utf-8"))


def run_stdio():
    for raw in sys.stdin:
        line = raw.strip()
        if not line:
            continue
        msg = json.loads(line)
        resp = handle_rpc(msg)
        if resp is not None:
            sys.stdout.write(json.dumps(resp) + "\\n")
            sys.stdout.flush()


if "proxy" in sys.argv:
    run_ws_proxy()
else:
    run_stdio()
""",
    )


def _create_room_and_channel(server: LiveServer, workspace: Path) -> tuple[str, str]:
    room = _api_json(
        server,
        "POST",
        "/api/room",
        expected_status=201,
        body={"name": f"p7-{uuid4().hex[:6]}", "workspacePath": str(workspace)},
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
            "name": "phase7",
            "description": "",
            "useWorktree": False,
        },
    )
    return room_id, str(ch["id"])


def test_session_create_and_immediate_get_status_parity(
    core_server: LiveServer, tmp_path: Path
) -> None:
    workspace = (core_server.root / f"ws-p7-session-{uuid4().hex[:8]}").resolve()
    workspace.mkdir(parents=True, exist_ok=True)
    stub_codex = _write_dual_stub_codex(tmp_path, start_unpersisted=False)
    _api_json(
        core_server,
        "PATCH",
        "/api/preferences",
        expected_status=200,
        body={"agents": {"codex": {"path": str(stub_codex)}}},
    )

    # 1. Create a brand-new unbound Codex session (omitting runtime defaults to "codex").
    created = _api_json(
        core_server,
        "POST",
        "/api/session",
        expected_status=201,
        body={
            "model": "gpt-5.4",
            "cwd": str(workspace),
            "reasoningEffort": "high",
        },
    )
    sid = str(created["id"])
    assert sid
    assert created["runtime"] == "codex"
    assert created["status"] == "idle"
    assert created["archived"] is False

    # 2. Immediately GET /api/session/{sid} (unbound, unpersisted) -> 200 SessionSnapshot.
    snap = _api_json(core_server, "GET", f"/api/session/{sid}", expected_status=200)
    assert snap["id"] == sid
    assert snap["runtime"] == "codex"
    assert isinstance(snap["provider"], str) and snap["provider"]
    assert isinstance(snap["name"], str) and snap["name"]
    assert snap["status"] == "idle"
    assert snap["archived"] is False
    assert snap["usable"] is True
    assert snap["canRename"] is True

    # 3. Explicit matching ?runtime=codex -> 200 OK.
    snap_codex = _api_json(
        core_server,
        "GET",
        f"/api/session/{sid}?runtime=codex",
        expected_status=200,
    )
    assert snap_codex["id"] == sid
    assert snap_codex["runtime"] == "codex"
    assert snap_codex["usable"] is True

    # 4. Wrong ?runtime=claude -> 404 session_not_found.
    _assert_error(
        core_server,
        "GET",
        f"/api/session/{sid}?runtime=claude",
        expected_status=404,
        expected_code="session_not_found",
    )

    # 5. Invalid ?runtime=bogus -> 422 validation_error.
    _assert_error(
        core_server,
        "GET",
        f"/api/session/{sid}?runtime=bogus",
        expected_status=422,
        expected_code="validation_error",
    )

    # 6. Nonexistent session UUID -> 404 session_not_found.
    missing_sid = str(uuid4())
    _assert_error(
        core_server,
        "GET",
        f"/api/session/{missing_sid}?runtime=codex",
        expected_status=404,
        expected_code="session_not_found",
    )

    # 7. POST /api/session rejects unknown fields with 422 validation_error.
    _assert_error(
        core_server,
        "POST",
        "/api/session",
        expected_status=422,
        expected_code="validation_error",
        body={
            "model": "gpt-5.4",
            "cwd": str(workspace),
            "unknownField": True,
        },
    )


def test_group_dto_unknown_fields_and_parent_cycle_parity(core_server: LiveServer) -> None:
    workspace = (core_server.root / f"ws-p7-dto-{uuid4().hex[:8]}").resolve()
    workspace.mkdir(parents=True, exist_ok=True)
    _room_id, channel_id = _create_room_and_channel(core_server, workspace)

    group_a = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/group",
        expected_status=201,
        body={"name": "GroupA"},
    )
    group_a_id = str(group_a["id"])
    group_b = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/group",
        expected_status=201,
        body={"name": "GroupB", "parentGroupId": group_a_id},
    )
    group_b_id = str(group_b["id"])

    member = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member",
        expected_status=201,
        body={"name": "StrictDtoBot"},
    )
    member_id = str(member["id"])

    # Unknown fields on group/member/context DTOs must return 422 validation_error.
    _assert_error(
        core_server,
        "PATCH",
        f"/api/channel/{channel_id}/member/group/{group_a_id}",
        expected_status=422,
        expected_code="validation_error",
        body={"parentId": group_b_id},
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/group",
        expected_status=422,
        expected_code="validation_error",
        body={"name": "GroupC", "parentId": group_a_id},
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member",
        expected_status=422,
        expected_code="validation_error",
        body={"name": "AnotherBot", "unknownField": "nope"},
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/{member_id}/context",
        expected_status=422,
        expected_code="validation_error",
        body={"limit": 10, "unknownCursor": 1},
    )

    # Cycle via parentGroupId (A -> B -> A and self-parent A -> A) -> 409 member_group_cycle.
    _assert_error(
        core_server,
        "PATCH",
        f"/api/channel/{channel_id}/member/group/{group_a_id}",
        expected_status=409,
        expected_code="member_group_cycle",
        body={"parentGroupId": group_b_id},
    )
    _assert_error(
        core_server,
        "PATCH",
        f"/api/channel/{channel_id}/member/group/{group_a_id}",
        expected_status=409,
        expected_code="member_group_cycle",
        body={"parentGroupId": group_a_id},
    )


def test_global_nul_byte_and_text_plain_boundary_parity(core_server: LiveServer) -> None:
    workspace = (core_server.root / f"ws-p7-boundary-{uuid4().hex[:8]}").resolve()
    workspace.mkdir(parents=True, exist_ok=True)
    _room_id, channel_id = _create_room_and_channel(core_server, workspace)
    group = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/group",
        expected_status=201,
        body={"name": "BoundaryGroup"},
    )
    group_id = str(group["id"])

    # NUL byte (%00) in path or query -> 422 validation_error.
    _assert_error(
        core_server,
        "GET",
        "/api/room/bad%00id/channel",
        expected_status=422,
        expected_code="validation_error",
    )
    _assert_error(
        core_server,
        "GET",
        "/api/channel/bad%00id/member/tree",
        expected_status=422,
        expected_code="validation_error",
    )
    _assert_error(
        core_server,
        "GET",
        f"/api/channel/{channel_id}/member/tree?foo=bar%00baz",
        expected_status=422,
        expected_code="validation_error",
    )
    _assert_error(
        core_server,
        "GET",
        f"/api/session/{uuid4()}?runtime=codex%00",
        expected_status=422,
        expected_code="validation_error",
    )

    # Non-JSON Content-Type (text/plain) on JSON endpoints -> 422 validation_error.
    _assert_error(
        core_server,
        "POST",
        "/api/room",
        expected_status=422,
        expected_code="validation_error",
        raw_body=b'{"name":"plain","workspacePath":"/tmp"}',
        content_type="text/plain",
    )
    _assert_error(
        core_server,
        "PATCH",
        f"/api/channel/{channel_id}/member/group/{group_id}",
        expected_status=422,
        expected_code="validation_error",
        raw_body=b"plain text body",
        content_type="text/plain",
    )
