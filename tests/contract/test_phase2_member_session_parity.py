from __future__ import annotations

import json
import stat
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any
from uuid import uuid4

from contract.conftest import LiveServer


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


def _assert_error(
    server: LiveServer,
    method: str,
    path: str,
    *,
    expected_status: int,
    expected_code: str,
    body: dict[str, object] | None = None,
) -> dict[str, Any]:
    payload = _api_json(server, method, path, expected_status=expected_status, body=body)
    assert isinstance(payload, dict)
    assert payload.get("code") == expected_code, f"unexpected error payload: {payload!r}"
    assert isinstance(payload.get("error"), str) and payload["error"]
    assert isinstance(payload.get("requestId"), str) and payload["requestId"]
    return payload


def _write_dual_stub_codex(root: Path, *, initial_threads: list[dict[str, Any]]) -> Path:
    """Create a local stub Codex CLI supporting both Python WS proxy and Rust stdio JSON-RPC."""
    state_file = root / "stub_codex_state.json"
    state_file.write_text(json.dumps({"threads": initial_threads}), encoding="utf-8")
    stub_path = root / "stub-codex-phase2"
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
        result = {{"serverInfo": {{"name": "stub-codex-phase2"}}}}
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
        cfg = params.get("config") or {{}}
        effort = cfg.get("model_reasoning_effort")
        th = {{
            "id": tid,
            "modelProvider": "openai",
            "status": {{"type": "idle"}},
            "name": "Created Codex Thread",
            "preview": "Created Codex Thread",
            "model": model,
            "cwd": params.get("cwd"),
            "archived": False,
        }}
        if effort:
            th["reasoningEffort"] = effort
        state["threads"].append(th)
        save_state(state)
        result = {{"thread": th, "model": model}}
        if effort:
            result["reasoningEffort"] = effort
    elif method == "thread/name/set":
        tid = params.get("threadId", "")
        th = find_thread(state, tid)
        if th is None:
            err = {{"code": -32000, "message": "thread not found"}}
            return {{"jsonrpc": "2.0", "id": req_id, "error": err}}
        th["name"] = params.get("name", th.get("name", ""))
        save_state(state)
        result = {{}}
    elif method == "thread/resume":
        tid = params.get("threadId", "")
        th = find_thread(state, tid)
        if th is None:
            th = {{
                "id": tid,
                "modelProvider": "openai",
                "status": {{"type": "idle"}},
                "name": "Created Codex Thread",
                "preview": "Created Codex Thread",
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
        encoding="utf-8",
    )
    mode = stub_path.stat().st_mode
    stub_path.chmod(mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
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
        body={"name": f"p2-{uuid4().hex[:6]}", "workspacePath": str(workspace)},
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


def test_archived_channel_group_guards_and_member_add_bind_parity(
    core_server: LiveServer, tmp_path: Path
) -> None:
    workspace = (core_server.root / f"ws-p2-add-{uuid4().hex[:8]}").resolve()
    workspace.mkdir(parents=True, exist_ok=True)
    existing_sid = str(uuid4())
    stub_codex = _write_dual_stub_codex(
        tmp_path,
        initial_threads=[
            {
                "id": existing_sid,
                "modelProvider": "openai",
                "status": {"type": "idle"},
                "name": "Existing Codex Thread",
                "preview": "Existing Codex Thread",
                "model": "gpt-5.4",
                "cwd": str(workspace),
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

    _room_id, [ch1, ch2, ch_arch], _human_id = _create_room_with_channels(
        core_server, workspace, ("main-ch", "peer-ch", "arch-ch")
    )

    # Create a group in ch_arch before archiving, then archive ch_arch
    arch_grp = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch_arch}/member/group",
        expected_status=201,
        body={"name": "BeforeArchive"},
    )
    arch_gid = str(arch_grp["id"])
    _api_json(core_server, "POST", f"/api/channel/{ch_arch}/archive", expected_status=200)

    # Archived channel rejects POST & PATCH /member/group with 409 channel_archived
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch_arch}/member/group",
        expected_status=409,
        expected_code="channel_archived",
        body={"name": "BlockedGroup"},
    )
    _assert_error(
        core_server,
        "PATCH",
        f"/api/channel/{ch_arch}/member/group/{arch_gid}",
        expected_status=409,
        expected_code="channel_archived",
        body={"name": "BlockedRename"},
    )

    # POST /member/add with kind="new" -> 201 ChangedMember with new sessionId + metadata
    added_new = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/add",
        expected_status=201,
        body={
            "name": "codex-new",
            "session": {"kind": "new", "model": "gpt-5.4", "runtime": "codex"},
        },
    )
    assert added_new["name"] == "codex-new"
    assert isinstance(added_new["sessionId"], str) and added_new["sessionId"]
    assert isinstance(added_new.get("metadata"), dict)
    new_sid = str(added_new["sessionId"])

    # POST /member/add with kind="existing" -> 201 ChangedMember
    added_existing = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/add",
        expected_status=201,
        body={
            "name": "codex-existing",
            "session": {"kind": "existing", "id": existing_sid, "runtime": "codex"},
        },
    )
    assert added_existing["sessionId"] == existing_sid
    assert isinstance(added_existing.get("metadata"), dict)

    # Duplicate name -> 409 member_name_conflict
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/add",
        expected_status=409,
        expected_code="member_name_conflict",
        body={
            "name": "codex-existing",
            "session": {"kind": "existing", "id": new_sid, "runtime": "codex"},
        },
    )

    # Duplicate session in same channel -> 409 member_session_conflict
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/add",
        expected_status=409,
        expected_code="member_session_conflict",
        body={
            "name": "codex-dup-sess",
            "session": {"kind": "existing", "id": existing_sid, "runtime": "codex"},
        },
    )

    # POST /member/{id}/bind -> 201 Created, duplicate session -> 409, archived -> 409
    unbound_a = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch2}/member",
        expected_status=201,
        body={"name": "bind-a"},
    )
    unbound_b = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch2}/member",
        expected_status=201,
        body={"name": "bind-b"},
    )
    unbound_a_id = str(unbound_a["id"])
    unbound_b_id = str(unbound_b["id"])

    bound = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch2}/member/{unbound_a_id}/bind",
        expected_status=201,
        body={"sessionId": existing_sid, "runtime": "codex"},
    )
    assert bound["id"] == unbound_a_id
    assert bound["sessionId"] == existing_sid
    assert isinstance(bound.get("metadata"), dict)

    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch2}/member/{unbound_b_id}/bind",
        expected_status=409,
        expected_code="member_session_conflict",
        body={"sessionId": existing_sid, "runtime": "codex"},
    )

    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch_arch}/member/{unbound_b_id}/bind",
        expected_status=409,
        expected_code="channel_archived",
        body={"sessionId": existing_sid, "runtime": "codex"},
    )


def test_session_rename_close_protection_and_member_resume_close_parity(
    core_server: LiveServer, tmp_path: Path
) -> None:
    workspace = (core_server.root / f"ws-p2-sess-{uuid4().hex[:8]}").resolve()
    workspace.mkdir(parents=True, exist_ok=True)
    codex_sid = str(uuid4())
    stub_codex = _write_dual_stub_codex(
        tmp_path,
        initial_threads=[
            {
                "id": codex_sid,
                "modelProvider": "openai",
                "status": {"type": "idle"},
                "name": "Initial Thread Title",
                "preview": "Initial Thread Title",
                "model": "gpt-5.4",
                "cwd": str(workspace),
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

    room_id, [ch1, ch2], _human_id = _create_room_with_channels(
        core_server, workspace, ("sess-ch1", "sess-ch2")
    )

    # Add codex_sid into ch1 and ch2 (shared across two active channels)
    m1 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/add",
        expected_status=201,
        body={
            "name": "codex-1",
            "session": {"kind": "existing", "id": codex_sid, "runtime": "codex"},
        },
    )
    m2 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch2}/member/add",
        expected_status=201,
        body={
            "name": "codex-2",
            "session": {"kind": "existing", "id": codex_sid, "runtime": "codex"},
        },
    )
    m1_id = str(m1["id"])
    m2_id = str(m2["id"])

    # PATCH /api/session/{sid} renames Codex session and returns SessionSnapshot
    renamed = _api_json(
        core_server,
        "PATCH",
        f"/api/session/{codex_sid}",
        expected_status=200,
        body={"name": "Renamed Thread Title"},
    )
    assert renamed["id"] == codex_sid
    assert renamed["name"] == "Renamed Thread Title"
    assert renamed["runtime"] == "codex"
    assert renamed["canRename"] is True

    # Non-Codex session rename -> 400 session_rename_unsupported
    agy_m = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member",
        expected_status=201,
        body={"name": "agy-bot"},
    )
    agy_sid = str(uuid4())
    core_server.bind_test_session(
        room_id=room_id,
        channel_id=ch1,
        member_id=str(agy_m["id"]),
        session_id=agy_sid,
        runtime="antigravity",
    )
    _assert_error(
        core_server,
        "PATCH",
        f"/api/session/{agy_sid}",
        expected_status=400,
        expected_code="session_rename_unsupported",
        body={"name": "CannotRenameAgy"},
    )

    # POST /api/session/{sid}/close rejects query params with 422 validation_error
    _assert_error(
        core_server,
        "POST",
        f"/api/session/{codex_sid}/close?force=true",
        expected_status=422,
        expected_code="validation_error",
    )

    # POST /api/session/{sid}/close while bound -> 409 session_bound_elsewhere with bindings
    bound_err = _assert_error(
        core_server,
        "POST",
        f"/api/session/{codex_sid}/close",
        expected_status=409,
        expected_code="session_bound_elsewhere",
    )
    assert bound_err.get("sessionId") == codex_sid
    assert isinstance(bound_err.get("bindings"), list) and len(bound_err["bindings"]) == 2

    # POST /member/{id}/close-session returns 200 ChangedMember (offline) and marks peer offline
    closed_member = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/{m1_id}/close-session",
        expected_status=200,
    )
    assert closed_member["id"] == m1_id
    assert closed_member["presence"] == "offline"
    assert isinstance(closed_member.get("metadata"), dict)

    ch2_tree = _api_json(core_server, "GET", f"/api/channel/{ch2}/member/tree", expected_status=200)
    peer_after_close = next(item for item in ch2_tree["members"] if item["id"] == m2_id)
    assert peer_after_close["presence"] == "offline"

    # POST /member/{id}/resume returns 200 ChangedMember (available) with metadata
    resumed_member = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/{m1_id}/resume",
        expected_status=200,
    )
    assert resumed_member["id"] == m1_id
    assert resumed_member["presence"] == "available"
    assert isinstance(resumed_member.get("metadata"), dict)

    # Unbind both members, then POST /api/session/{sid}/close succeeds with 200 closed
    _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/{m1_id}/unbind",
        expected_status=200,
    )
    _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch2}/member/{m2_id}/unbind",
        expected_status=200,
    )
    closed_session = _api_json(
        core_server,
        "POST",
        f"/api/session/{codex_sid}/close",
        expected_status=200,
    )
    assert closed_session["sessionId"] == codex_sid
    assert closed_session["status"] in {"closed", "not_found"}
