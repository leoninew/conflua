from __future__ import annotations

import json
import stat
import urllib.error
import urllib.request
from collections.abc import Mapping
from pathlib import Path
from typing import Any
from uuid import uuid4

from contract.conftest import LiveServer


def _api_request(
    server: LiveServer,
    method: str,
    path: str,
    *,
    body: Mapping[str, object] | None = None,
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
    body: Mapping[str, object] | None = None,
) -> Any:
    status, _hdrs, raw = _api_request(server, method, path, body=body)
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
    body: Mapping[str, object] | None = None,
) -> dict[str, Any]:
    payload = _api_json(server, method, path, expected_status=expected_status, body=body)
    assert isinstance(payload, dict)
    assert payload.get("code") == expected_code, f"unexpected error payload: {payload!r}"
    assert isinstance(payload.get("error"), str) and payload["error"]
    assert isinstance(payload.get("requestId"), str) and payload["requestId"]
    return payload


def _write_dual_stub_codex(root: Path, *, initial_threads: list[dict[str, Any]]) -> Path:
    """Create a local stub Codex CLI supporting Python WS proxy, Rust stdio RPC, and daemon cmd."""
    state_file = root / "stub_codex_phase3_state.json"
    state_file.write_text(json.dumps({"threads": initial_threads}), encoding="utf-8")
    stub_path = root / "stub-codex-phase3"
    stub_path.write_text(
        f"""#!/usr/bin/env python3
import base64
import hashlib
import json
import struct
import sys
import uuid
from pathlib import Path

STATE_FILE = Path({str(state_file)!r})
WS_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"

if "--version" in sys.argv:
    print("codex-cli 0.99.0")
    raise SystemExit(0)
if "daemon" in sys.argv:
    raise SystemExit(0)


def load_state():
    return json.loads(STATE_FILE.read_text(encoding="utf-8"))


def save_state(state):
    STATE_FILE.write_text(json.dumps(state), encoding="utf-8")


def find_thread(state, tid):
    for th in state["threads"]:
        if th["id"].lower() == tid.lower():
            return th
    return None


def handle_rpc(msg):
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {{}}
    if method == "initialized" or req_id is None:
        return None

    state = load_state()
    if method == "initialize":
        result = {{"serverInfo": {{"name": "stub-codex-phase3"}}}}
    elif method == "thread/list":
        archived = params.get("archived")
        cwd_filter = params.get("cwd")
        data = []
        for th in state["threads"]:
            if archived is not None and bool(th.get("archived", False)) != bool(archived):
                continue
            if cwd_filter and th.get("cwd") and th["cwd"] != cwd_filter:
                continue
            data.append(th)
        result = {{"data": data}}
    elif method == "thread/loaded/list":
        offline_types = ("offline", "notLoaded", "unavailable")
        loaded = [
            th["id"]
            for th in state["threads"]
            if not th.get("archived", False)
            and (th.get("status") or {{}}).get("type") not in offline_types
        ]
        result = {{"data": loaded}}
    elif method == "thread/read":
        tid = params.get("threadId", "")
        th = find_thread(state, tid)
        if th is None:
            err = {{"code": -32000, "message": "thread not found"}}
            return {{"jsonrpc": "2.0", "id": req_id, "error": err}}
        result = {{"thread": th}}
    elif method == "thread/start":
        tid = str(uuid.uuid4())
        model = params.get("model") or "gpt-5.4"
        th = {{
            "id": tid,
            "modelProvider": "openai",
            "status": {{"type": "idle"}},
            "name": "Phase3 Thread",
            "preview": "Phase3 Thread",
            "model": model,
            "cwd": params.get("cwd"),
            "archived": False,
        }}
        state["threads"].append(th)
        save_state(state)
        result = {{"thread": th, "model": model}}
    elif method == "thread/resume":
        tid = params.get("threadId", "")
        th = find_thread(state, tid)
        if th is None:
            th = {{
                "id": tid,
                "modelProvider": "openai",
                "status": {{"type": "idle"}},
                "name": "Phase3 Thread",
                "preview": "Phase3 Thread",
                "model": params.get("model") or "gpt-5.4",
                "cwd": params.get("cwd"),
                "archived": False,
            }}
            state["threads"].append(th)
        th["archived"] = False
        th["status"] = {{"type": "idle"}}
        save_state(state)
        result = {{"thread": th}}
    elif method == "thread/unarchive":
        tid = params.get("threadId", "")
        th = find_thread(state, tid)
        if th is not None:
            th["archived"] = False
            save_state(state)
        result = {{}}
    elif method in ("thread/archive", "thread/unsubscribe"):
        tid = params.get("threadId", "")
        th = find_thread(state, tid)
        if th is not None:
            th["status"] = {{"type": "notLoaded"}}
            if method == "thread/archive":
                th["archived"] = True
            save_state(state)
        result = {{}}
    elif method == "model/list":
        result = {{"data": [{{"id": "gpt-5.4", "displayName": "GPT 5.4", "isDefault": True}}]}}
    else:
        result = {{}}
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
        if hdr is None:
            break
        opcode = hdr[0] & 0x0F
        masked = bool(hdr[1] & 0x80)
        length = hdr[1] & 0x7F
        if length == 126:
            ext = read_exact(inp, 2)
            if ext is None:
                break
            length = struct.unpack("!H", ext)[0]
        elif length == 127:
            ext = read_exact(inp, 8)
            if ext is None:
                break
            length = struct.unpack("!Q", ext)[0]
        mask_key = read_exact(inp, 4) if masked else b""
        payload = read_exact(inp, length) if length else b""
        if payload is None:
            break
        if masked:
            payload = bytes(b ^ mask_key[i % 4] for i, b in enumerate(payload))
        if opcode == 8:
            break
        if opcode == 9:
            ws_send(out, 10, payload)
            continue
        if opcode != 1:
            continue
        try:
            msg = json.loads(payload.decode("utf-8"))
        except Exception:
            continue
        reply = handle_rpc(msg)
        if reply is not None:
            ws_send(out, 1, json.dumps(reply).encode("utf-8"))


def run_stdio_rpc():
    for raw in sys.stdin:
        raw = raw.strip()
        if not raw:
            continue
        try:
            msg = json.loads(raw)
        except Exception:
            continue
        reply = handle_rpc(msg)
        if reply is not None:
            sys.stdout.write(json.dumps(reply) + "\\n")
            sys.stdout.flush()


if "proxy" in sys.argv:
    run_ws_proxy()
else:
    run_stdio_rpc()
""",
        encoding="utf-8",
    )
    stub_path.chmod(stub_path.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
    return stub_path


def _create_room_with_channels(
    server: LiveServer, workspace: Path, names: tuple[str, ...]
) -> tuple[str, list[str], str]:
    workspace.mkdir(parents=True, exist_ok=True)
    room = _api_json(
        server,
        "POST",
        "/api/room",
        expected_status=201,
        body={"name": f"p3-{uuid4().hex[:6]}", "workspacePath": str(workspace)},
    )
    room_id = str(room["id"])
    channel_ids: list[str] = []
    for name in names:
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
                "name": name,
                "description": "",
                "useWorktree": False,
            },
        )
        channel_ids.append(str(ch["id"]))
    tree = _api_json(
        server,
        "GET",
        f"/api/channel/{channel_ids[0]}/member/tree",
        expected_status=200,
    )
    human = next(m for m in tree["members"] if m["kind"] == "human")
    return room_id, channel_ids, str(human["id"])


def test_phase3_unbind_guards_and_apply_codex_proxy_parity(
    core_server: LiveServer, tmp_path: Path
) -> None:
    workspace = (core_server.root / f"ws-phase3-{uuid4().hex[:8]}").resolve()
    workspace.mkdir(parents=True, exist_ok=True)
    workspace_str = str(workspace)

    existing_sid = str(uuid4())
    stub_codex = _write_dual_stub_codex(
        tmp_path,
        initial_threads=[
            {
                "id": existing_sid,
                "modelProvider": "openai",
                "status": {"type": "idle"},
                "name": "Existing Phase3 Session",
                "preview": "Existing Phase3 Session",
                "model": "gpt-5.4",
                "cwd": workspace_str,
                "archived": False,
            }
        ],
    )
    _api_json(
        core_server,
        "PATCH",
        "/api/preferences",
        expected_status=200,
        body={"agents": {"codex": {"path": str(stub_codex)}}},
    )

    room_id, [active_ch, archived_ch], human_id = _create_room_with_channels(
        core_server, workspace, ("active-guards", "archived-guards")
    )

    # Bind a member in archived_ch before archiving it
    arch_added = _api_json(
        core_server,
        "POST",
        f"/api/channel/{archived_ch}/member/add",
        expected_status=201,
        body={
            "name": "ArchBound",
            "session": {"kind": "existing", "id": existing_sid, "runtime": "codex"},
        },
    )
    arch_member_id = arch_added["id"]
    _api_json(
        core_server,
        "POST",
        f"/api/channel/{archived_ch}/archive",
        expected_status=200,
    )

    # Create unbound + bound agent members in active channel
    unbound_created = _api_json(
        core_server,
        "POST",
        f"/api/channel/{active_ch}/member",
        expected_status=201,
        body={"name": "UnboundBot"},
    )
    unbound_id = unbound_created["id"]

    bound_added = _api_json(
        core_server,
        "POST",
        f"/api/channel/{active_ch}/member/add",
        expected_status=201,
        body={
            "name": "BoundBot",
            "session": {"kind": "new", "model": "gpt-5.4", "runtime": "codex"},
        },
    )
    bound_id = bound_added["id"]
    assert isinstance(bound_added.get("sessionId"), str) and bound_added["sessionId"]

    # 1. POST /member/{id}/unbind: archived / human / unbound guards + ChangedMember payload
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{archived_ch}/member/{arch_member_id}/unbind",
        expected_status=409,
        expected_code="channel_archived",
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{active_ch}/member/{human_id}/unbind",
        expected_status=409,
        expected_code="human_member_unbind_forbidden",
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{active_ch}/member/{unbound_id}/unbind",
        expected_status=409,
        expected_code="member_not_bound",
    )

    unbound_resp = _api_json(
        core_server,
        "POST",
        f"/api/channel/{active_ch}/member/{bound_id}/unbind",
        expected_status=200,
    )
    assert unbound_resp["id"] == bound_id
    assert unbound_resp["sessionId"] is None
    assert unbound_resp["presence"] == "unknown"
    assert unbound_resp["activitySource"] == "member"
    assert isinstance(unbound_resp.get("activity"), str) and "未绑定" in unbound_resp["activity"]
    assert isinstance(unbound_resp.get("observedAt"), str) and unbound_resp["observedAt"]
    assert isinstance(unbound_resp.get("metadata"), dict)
    assert unbound_resp["metadata"]["room"]["id"] == room_id
    meta_members = unbound_resp["metadata"]["members"]
    assert isinstance(meta_members, list)
    meta_bound = next(m for m in meta_members if m["id"] == bound_id)
    assert meta_bound["sessionId"] is None

    # Second unbind on the now-unbound member must fail with 409 member_not_bound
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{active_ch}/member/{bound_id}/unbind",
        expected_status=409,
        expected_code="member_not_bound",
    )

    # 2. Archived channel guards on interrupt, GET/PATCH model, delete/remove/resume/close-session
    archived_checks: list[tuple[str, str, Mapping[str, object] | None]] = [
        ("POST", f"/api/channel/{archived_ch}/member/{arch_member_id}/interrupt", None),
        ("GET", f"/api/channel/{archived_ch}/member/{arch_member_id}/model", None),
        (
            "PATCH",
            f"/api/channel/{archived_ch}/member/{arch_member_id}/model",
            {"sessionId": existing_sid, "model": "gpt-5.4"},
        ),
        ("DELETE", f"/api/channel/{archived_ch}/member/{arch_member_id}", None),
        ("POST", f"/api/channel/{archived_ch}/member/{arch_member_id}/remove", {}),
        ("POST", f"/api/channel/{archived_ch}/member/{arch_member_id}/resume", None),
        ("POST", f"/api/channel/{archived_ch}/member/{arch_member_id}/close-session", None),
    ]
    for method, path, body in archived_checks:
        _assert_error(
            core_server,
            method,
            path,
            expected_status=409,
            expected_code="channel_archived",
            body=body,
        )

    # Human & unbound agent guards on interrupt and GET/PATCH model
    for member_id in (human_id, unbound_id):
        _assert_error(
            core_server,
            "POST",
            f"/api/channel/{active_ch}/member/{member_id}/interrupt",
            expected_status=409,
            expected_code="member_interrupt_unsupported",
        )
        _assert_error(
            core_server,
            "GET",
            f"/api/channel/{active_ch}/member/{member_id}/model",
            expected_status=409,
            expected_code="member_model_unsupported",
        )
        _assert_error(
            core_server,
            "PATCH",
            f"/api/channel/{active_ch}/member/{member_id}/model",
            expected_status=409,
            expected_code="member_model_unsupported",
            body={"sessionId": existing_sid, "model": "gpt-5.4"},
        )

    # 3. POST /api/preferences/codex-proxy/apply strict confirmation body
    bad_bodies: tuple[Mapping[str, object] | None, ...] = (
        None,
        {},
        {"confirmed": False},
        {"confirmed": None},
    )
    for bad_body in bad_bodies:
        _assert_error(
            core_server,
            "POST",
            "/api/preferences/codex-proxy/apply",
            expected_status=422,
            expected_code="validation_error",
            body=bad_body,
        )

    status, _hdrs, raw = _api_request(
        core_server,
        "POST",
        "/api/preferences/codex-proxy/apply",
        body={"confirmed": True},
    )
    assert status == 204, f"expected 204, got {status}: {raw.decode('utf-8', errors='replace')}"
    assert raw == b""
