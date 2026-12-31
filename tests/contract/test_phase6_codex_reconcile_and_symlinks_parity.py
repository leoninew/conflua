from __future__ import annotations

import json
import os
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any
from uuid import uuid4

import pytest

from contract.conftest import LiveServer, write_python_cli_stub


def _is_rust_target() -> bool:
    return bool(os.environ.get("CONFLUA_CONTRACT_SERVER_CMD", "").strip())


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


def _write_dual_stub_codex(
    root: Path,
    *,
    initial_threads: list[dict[str, Any]],
    start_unpersisted: bool = False,
) -> tuple[Path, Path]:
    """Create a local dual-protocol stub Codex CLI (Python WS proxy + Rust stdio JSON-RPC)."""
    state_file = root / f"stub_codex_p6_state_{uuid4().hex[:8]}.json"
    log_file = root / f"stub_codex_p6_calls_{uuid4().hex[:8]}.jsonl"
    state_file.write_text(
        json.dumps(
            {
                "threads": initial_threads,
                "startUnpersisted": start_unpersisted,
                "queueSeq": 0,
                "turnSeq": 0,
            }
        ),
        encoding="utf-8",
    )
    stub_path = write_python_cli_stub(
        root / f"stub-codex-phase6-{uuid4().hex[:6]}",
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
LOG_FILE = Path({str(log_file)!r})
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


def record(method, params):
    with LOG_FILE.open("a", encoding="utf-8") as fh:
        fh.write(json.dumps({{"method": method, "params": params}}) + "\\n")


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
    record(method, params)

    with file_lock(LOCK_FILE):
        state = json.loads(STATE_FILE.read_text(encoding="utf-8"))
        dirty = False
        error = None
        result = {{}}

        if method == "initialize":
            result = {{"serverInfo": {{"name": "stub-codex-phase6"}}}}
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
                        "supportedReasoningEfforts": [{{"reasoningEffort": "medium"}}],
                        "isDefault": True,
                    }}
                ],
                "nextCursor": None,
            }}
        elif method == "skills/list":
            cwds = params.get("cwds") or []
            entries = []
            for cwd in cwds:
                entries.append(
                    {{
                        "cwd": cwd,
                        "skills": [
                            {{
                                "name": "conflua:conflua",
                                "description": "Conflua",
                                "path": f"{{cwd.rstrip('/')}}/.conflua/skills/conflua/SKILL.md",
                                "scope": "user",
                                "pluginId": "conflua@conflua-local",
                                "enabled": True,
                            }}
                        ],
                        "errors": [],
                    }}
                )
            result = {{"data": entries}}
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
                "name": "Fresh Codex Thread",
                "preview": "Fresh Codex Thread",
                "model": model,
                "cwd": params.get("cwd"),
                "archived": False,
                "unpersisted": bool(state.get("startUnpersisted", False)),
                "queue": [],
                "items": [],
            }}
            if effort:
                th["reasoningEffort"] = effort
            state["threads"].append(th)
            dirty = True
            result = {{"thread": public_thread(th), "model": model}}
            if effort:
                result["reasoningEffort"] = effort
        elif method == "thread/name/set":
            tid = params.get("threadId", "")
            th = find_thread(state, tid)
            if th is None:
                error = {{"code": -32000, "message": "thread not found"}}
            else:
                th["name"] = params.get("name", th.get("name", ""))
                dirty = True
                result = {{}}
        elif method == "thread/resume":
            tid = params.get("threadId", "")
            th = find_thread(state, tid)
            if th is None:
                error = {{"code": -32000, "message": "thread not found"}}
            else:
                th["archived"] = False
                th["status"] = {{"type": "idle"}}
                dirty = True
                result = {{"thread": public_thread(th)}}
        elif method == "thread/queue/add":
            tid = params.get("threadId", "")
            cid = params.get("clientUserMessageId", "")
            th = find_thread(state, tid)
            if th is None:
                error = {{"code": -32000, "message": "thread not found"}}
            else:
                state["queueSeq"] = int(state.get("queueSeq", 0)) + 1
                sub_id = f"qs-p6-{{state['queueSeq']}}"
                entry = {{
                    "id": sub_id,
                    "clientUserMessageId": cid,
                }}
                th.setdefault("queue", []).append(entry)
                th["unpersisted"] = False
                dirty = True
                result = {{
                    "queuedSubmission": {{
                        "id": sub_id,
                        "clientUserMessageId": cid,
                        "input": params.get("input", []),
                    }}
                }}
        elif method == "thread/queue/list":
            tid = params.get("threadId", "")
            th = find_thread(state, tid)
            if th is None:
                error = {{"code": -32000, "message": "thread not found"}}
            else:
                limit = int(params.get("limit") or 100)
                rows = list(th.get("queue", []))[:limit]
                result = {{"data": rows, "nextCursor": None}}
        elif method == "thread/queue/start":
            tid = params.get("threadId", "")
            qsid = params.get("queuedSubmissionId", "")
            th = find_thread(state, tid)
            if th is None:
                error = {{"code": -32000, "message": "thread not found"}}
            else:
                queue = th.setdefault("queue", [])
                idx = next((i for i, row in enumerate(queue) if row.get("id") == qsid), None)
                if idx is None:
                    error = {{"code": -32600, "message": "queued submission not found"}}
                else:
                    popped = queue.pop(idx)
                    state["turnSeq"] = int(state.get("turnSeq", 0)) + 1
                    seq = state["turnSeq"]
                    turn_id = f"turn-p6-{{seq}}"
                    item_id = f"item-p6-{{seq}}"
                    th.setdefault("items", []).insert(
                        0,
                        {{
                            "turnId": turn_id,
                            "item": {{
                                "type": "userMessage",
                                "id": item_id,
                                "clientId": popped.get("clientUserMessageId"),
                            }},
                        }},
                    )
                    dirty = True
                    result = {{"turn": {{"id": turn_id}}}}
        elif method == "thread/items/list":
            tid = params.get("threadId", "")
            th = find_thread(state, tid)
            if th is None:
                error = {{"code": -32000, "message": "thread not found"}}
            else:
                result = {{"data": list(th.get("items", [])), "nextCursor": None}}
        elif method == "thread/turns/list":
            result = {{"data": [], "nextCursor": None}}
        elif method in ("thread/archive", "thread/unsubscribe"):
            tid = params.get("threadId", "")
            th = find_thread(state, tid)
            if th is not None:
                th["status"] = {{"type": "notLoaded"}}
                if method == "thread/archive":
                    th["archived"] = True
                dirty = True
            result = {{}}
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
    return stub_path, log_file


def _create_room_and_channel(server: LiveServer, workspace: Path) -> tuple[str, str]:
    room = _api_json(
        server,
        "POST",
        "/api/room",
        expected_status=201,
        body={"name": f"p6-{uuid4().hex[:6]}", "workspacePath": str(workspace)},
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
            "name": "codex-p6",
            "description": "",
            "useWorktree": False,
        },
    )
    return room_id, str(ch["id"])


def test_codex_unpersisted_session_rename_parity(core_server: LiveServer, tmp_path: Path) -> None:
    workspace = (core_server.root / f"ws-p6-rename-{uuid4().hex[:8]}").resolve()
    workspace.mkdir(parents=True, exist_ok=True)
    persisted_sid = str(uuid4())
    stub_codex, _log_file = _write_dual_stub_codex(
        tmp_path,
        initial_threads=[
            {
                "id": persisted_sid,
                "modelProvider": "openai",
                "status": {"type": "idle"},
                "name": "Persisted Thread",
                "preview": "Persisted Thread",
                "model": "gpt-5.4",
                "cwd": str(workspace),
                "archived": False,
                "unpersisted": False,
                "queue": [],
                "items": [],
            }
        ],
        start_unpersisted=True,
    )
    _api_json(
        core_server,
        "PATCH",
        "/api/preferences",
        expected_status=200,
        body={"agents": {"codex": {"path": str(stub_codex)}}},
    )
    _room_id, channel_id = _create_room_and_channel(core_server, workspace)

    # Persisted session rename works on both Python reference and Rust backends.
    _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/add",
        expected_status=201,
        body={
            "name": "persisted-bot",
            "session": {"kind": "existing", "id": persisted_sid, "runtime": "codex"},
        },
    )
    renamed_persisted = _api_json(
        core_server,
        "PATCH",
        f"/api/session/{persisted_sid}",
        expected_status=200,
        body={"name": "Persisted Renamed"},
    )
    assert renamed_persisted["id"] == persisted_sid
    assert renamed_persisted["name"] == "Persisted Renamed"

    # Fresh Codex thread created via thread/start has no rollout yet (thread/read returns
    # "no rollout found") while present in thread/loaded/list.
    added_fresh = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/add",
        expected_status=201,
        body={
            "name": "fresh-bot",
            "session": {"kind": "new", "model": "gpt-5.4", "runtime": "codex"},
        },
    )
    fresh_sid = str(added_fresh["sessionId"])
    assert fresh_sid and fresh_sid != persisted_sid

    if _is_rust_target():
        renamed_fresh = _api_json(
            core_server,
            "PATCH",
            f"/api/session/{fresh_sid}",
            expected_status=200,
            body={"name": "Fresh Unpersisted Renamed"},
        )
        assert renamed_fresh["id"] == fresh_sid
        assert renamed_fresh["name"] == "Fresh Unpersisted Renamed"
        assert renamed_fresh["runtime"] == "codex"
        assert renamed_fresh["canRename"] is True

        metadata = _api_json(
            core_server,
            "GET",
            f"/api/channel/{channel_id}/metadata",
            expected_status=200,
        )
        fresh_session = next(s for s in metadata["sessions"] if s.get("id") == fresh_sid)
        assert fresh_session.get("name") == "Fresh Unpersisted Renamed"
    else:
        # Legacy Python reference calls read_thread_summary() without a thread/loaded/list
        # fallback when thread/read returns "no rollout found".
        _assert_error(
            core_server,
            "PATCH",
            f"/api/session/{fresh_sid}",
            expected_status=404,
            expected_code="session_not_found",
            body={"name": "Fresh Unpersisted Renamed"},
        )


def test_codex_delivery_queue_activate_and_reconcile_to_received_parity(
    core_server: LiveServer, tmp_path: Path
) -> None:
    workspace = (core_server.root / f"ws-p6-reconcile-{uuid4().hex[:8]}").resolve()
    workspace.mkdir(parents=True, exist_ok=True)
    codex_sid = str(uuid4())
    stub_codex, log_file = _write_dual_stub_codex(
        tmp_path,
        initial_threads=[
            {
                "id": codex_sid,
                "modelProvider": "openai",
                "status": {"type": "idle"},
                "name": "Reconcile Thread",
                "preview": "Reconcile Thread",
                "model": "gpt-5.4",
                "cwd": str(workspace),
                "archived": False,
                "unpersisted": False,
                "queue": [],
                "items": [],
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
    _room_id, channel_id = _create_room_and_channel(core_server, workspace)

    member = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/add",
        expected_status=201,
        body={
            "name": "reconcile-bot",
            "session": {"kind": "existing", "id": codex_sid, "runtime": "codex"},
        },
    )
    member_id = str(member["id"])

    published = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/message",
        expected_status=201,
        body={
            "publicationId": f"pub-p6-{uuid4().hex[:8]}",
            "content": "Please reconcile delivery to received",
            "mentionedMemberIds": [member_id],
        },
    )
    msg_id = str(published["id"])

    deadline = time.monotonic() + 15.0
    delivery: dict[str, Any] | None = None
    while time.monotonic() < deadline:
        current = _api_json(
            core_server,
            "GET",
            f"/api/channel/{channel_id}/message/{msg_id}",
            expected_status=200,
        )
        deliveries = current.get("deliveries") or []
        if deliveries:
            delivery = deliveries[0]
            if delivery.get("status") == "received":
                break
        time.sleep(0.25)

    assert delivery is not None, "message must carry a delivery record"
    assert delivery.get("status") == "received", f"delivery did not reconcile: {delivery!r}"
    assert isinstance(delivery.get("receivedAt"), str) and delivery["receivedAt"]
    assert delivery.get("receivedItemId") == "item-p6-1"
    assert delivery.get("receivedTurnId") == "turn-p6-1"
    assert delivery.get("queuedSubmissionId") == "qs-p6-1"

    assert log_file.is_file()
    methods = [
        json.loads(line).get("method")
        for line in log_file.read_text(encoding="utf-8").splitlines()
        if line.strip()
    ]
    assert "thread/queue/add" in methods, methods
    assert "thread/queue/start" in methods, methods
    assert "thread/items/list" in methods, methods


@pytest.mark.skipif(sys.platform == "win32", reason="POSIX symlink workspace matching test")
def test_codex_symlink_workspace_bind_and_add_existing_parity(
    core_server: LiveServer, tmp_path: Path
) -> None:
    real_ws = (core_server.root / f"ws-p6-real-{uuid4().hex[:8]}").resolve()
    other_ws = (core_server.root / f"ws-p6-other-{uuid4().hex[:8]}").resolve()
    real_ws.mkdir(parents=True, exist_ok=True)
    other_ws.mkdir(parents=True, exist_ok=True)
    link_ws = core_server.root / f"ws-p6-link-{uuid4().hex[:8]}"
    link_ws.symlink_to(real_ws)

    codex_sid = str(uuid4())
    foreign_sid = str(uuid4())
    stub_codex, _log_file = _write_dual_stub_codex(
        tmp_path,
        initial_threads=[
            {
                "id": codex_sid,
                "modelProvider": "openai",
                "status": {"type": "idle"},
                "name": "Symlink Thread",
                "preview": "Symlink Thread",
                "model": "gpt-5.4",
                "cwd": str(real_ws),
                "archived": False,
                "unpersisted": False,
                "queue": [],
                "items": [],
            },
            {
                "id": foreign_sid,
                "modelProvider": "openai",
                "status": {"type": "idle"},
                "name": "Foreign Thread",
                "preview": "Foreign Thread",
                "model": "gpt-5.4",
                "cwd": str(other_ws),
                "archived": False,
                "unpersisted": False,
                "queue": [],
                "items": [],
            },
        ],
    )
    _api_json(
        core_server,
        "PATCH",
        "/api/preferences",
        expected_status=200,
        body={"agents": {"codex": {"path": str(stub_codex)}}},
    )
    _room_id, channel_id = _create_room_and_channel(core_server, link_ws)

    # Truly mismatched directory must always fail with 409 session_directory_mismatch.
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/add",
        expected_status=409,
        expected_code="session_directory_mismatch",
        body={
            "name": "foreign-bot",
            "session": {"kind": "existing", "id": foreign_sid, "runtime": "codex"},
        },
    )

    if not _is_rust_target():
        pytest.skip(
            "Python baseline validates workspace paths lexically; Rust canonicalizes POSIX symlinks"
        )

    # Candidate listing must accept canonical real_ws for symlink link_ws without mismatch.
    candidates = _api_json(
        core_server,
        "GET",
        f"/api/channel/{channel_id}/session?runtime=codex",
        expected_status=200,
    )
    match = next((row for row in candidates if row.get("id") == codex_sid), None)
    assert match is not None, f"expected {codex_sid} in candidates: {candidates!r}"
    assert match.get("usable") is True
    assert match.get("unavailableReasonCode") != "directory_mismatch"

    # POST /member/add (existing) must succeed with 201 Created.
    added = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/add",
        expected_status=201,
        body={
            "name": "symlink-bot",
            "session": {"kind": "existing", "id": codex_sid, "runtime": "codex"},
        },
    )
    member_id = str(added["id"])
    assert added["sessionId"] == codex_sid

    # POST /member/unbind -> POST /member/bind must succeed with 201 Created.
    _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/{member_id}/unbind",
        expected_status=200,
    )
    rebound = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/{member_id}/bind",
        expected_status=201,
        body={"sessionId": codex_sid, "runtime": "codex"},
    )
    assert rebound["id"] == member_id
    assert rebound["sessionId"] == codex_sid
