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
    headers: dict[str, str] | None = None,
    timeout: float = 15.0,
) -> tuple[int, dict[str, str], bytes]:
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    req_headers = dict(headers or {})
    data: bytes | None = None
    if body is not None:
        data = json.dumps(body).encode("utf-8")
        req_headers.setdefault("Content-Type", "application/json")
    req = urllib.request.Request(
        f"{server.url}{path}", data=data, method=method, headers=req_headers
    )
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
    headers: dict[str, str] | None = None,
) -> Any:
    status, _hdrs, raw = _api_request(server, method, path, body=body, headers=headers)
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
    headers: dict[str, str] | None = None,
) -> dict[str, Any]:
    payload = _api_json(
        server,
        method,
        path,
        expected_status=expected_status,
        body=body,
        headers=headers,
    )
    assert isinstance(payload, dict)
    assert payload.get("code") == expected_code, f"unexpected error payload: {payload!r}"
    assert isinstance(payload.get("error"), str) and payload["error"]
    assert isinstance(payload.get("requestId"), str) and payload["requestId"]
    return payload


def _create_room_and_channels(
    server: LiveServer, workspace: Path, extra_channels: tuple[str, ...] = ()
) -> tuple[str, str, list[str], str]:
    workspace.mkdir(parents=True, exist_ok=True)
    room = _api_json(
        server,
        "POST",
        "/api/room",
        expected_status=201,
        body={"name": f"a3-{uuid4().hex[:6]}", "workspacePath": str(workspace)},
    )
    room_id = str(room["id"])
    channels_payload = _api_json(
        server,
        "GET",
        f"/api/room/{room_id}/channel",
        expected_status=200,
    )
    channels = (
        channels_payload["channels"] if isinstance(channels_payload, dict) else channels_payload
    )
    default_ch = next(c for c in channels if c.get("isDefault"))
    default_channel_id = str(default_ch["id"])

    created_ids: list[str] = []
    for name in extra_channels:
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
                "description": f"channel {name}",
                "useWorktree": False,
            },
        )
        created_ids.append(str(ch["id"]))

    tree = _api_json(
        server,
        "GET",
        f"/api/channel/{default_channel_id}/member/tree",
        expected_status=200,
    )
    human = next(m for m in tree["members"] if m["kind"] == "human")
    return room_id, default_channel_id, created_ids, str(human["id"])


def _write_dual_stub_codex(root: Path, *, initial_threads: list[dict[str, Any]]) -> Path:
    """Create a local stub Codex CLI supporting both Python WS proxy and Rust stdio JSON-RPC."""
    state_file = root / "stub_codex_a3_state.json"
    state_file.write_text(json.dumps({"threads": initial_threads}), encoding="utf-8")
    return write_python_cli_stub(
        root / "stub-codex-a3",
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


def rpc_error(req_id, message):
    return {{"jsonrpc": "2.0", "id": req_id, "error": {{"code": -32000, "message": message}}}}


def handle_rpc(msg):
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {{}}
    if method == "initialized" or req_id is None:
        return None

    state = load_state()
    if method == "initialize":
        result = {{"serverInfo": {{"name": "stub-codex-a3"}}}}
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
            return rpc_error(req_id, "thread not found")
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
            "turns": [],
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
            return rpc_error(req_id, "thread not found")
        th["name"] = params.get("name", th.get("name", ""))
        save_state(state)
        result = {{}}
    elif method == "thread/resume":
        tid = params.get("threadId", "")
        th = find_thread(state, tid)
        if th is None:
            return rpc_error(req_id, "thread not found")
        th["archived"] = False
        if (th.get("status") or {{}}).get("type") != "active":
            th["status"] = {{"type": "idle"}}
        if params.get("model"):
            th["model"] = params["model"]
        cfg = params.get("config") or {{}}
        if "model_reasoning_effort" in cfg:
            th["reasoningEffort"] = cfg["model_reasoning_effort"]
        save_state(state)
        result = {{
            "thread": th,
            "model": th.get("model"),
            "reasoningEffort": th.get("reasoningEffort"),
        }}
    elif method == "thread/unarchive":
        tid = params.get("threadId", "")
        th = find_thread(state, tid)
        if th is None:
            return rpc_error(req_id, "thread not found")
        th["archived"] = False
        save_state(state)
        result = {{}}
    elif method in ("thread/archive", "thread/unsubscribe"):
        tid = params.get("threadId", "")
        th = find_thread(state, tid)
        if th is None:
            return rpc_error(req_id, "no rollout found for thread")
        th["status"] = {{"type": "notLoaded"}}
        if method == "thread/archive":
            th["archived"] = True
        save_state(state)
        result = {{}}
    elif method == "thread/settings/update":
        tid = params.get("threadId", "")
        th = find_thread(state, tid)
        if th is None:
            return rpc_error(req_id, "thread not found")
        if params.get("model"):
            th["model"] = params["model"]
        if params.get("effort"):
            th["reasoningEffort"] = params["effort"]
        save_state(state)
        result = {{"thread": th}}
    elif method == "thread/turns/list":
        tid = params.get("threadId", "")
        th = find_thread(state, tid)
        if th is None:
            return rpc_error(req_id, "thread not found")
        result = {{"data": list(th.get("turns") or [])}}
    elif method == "turn/interrupt":
        tid = params.get("threadId", "")
        th = find_thread(state, tid)
        if th is None:
            return rpc_error(req_id, "thread not found")
        th["status"] = {{"type": "idle"}}
        for turn in th.get("turns") or []:
            if turn.get("id") == params.get("turnId"):
                turn["status"] = "interrupted"
        save_state(state)
        result = {{}}
    elif method == "model/list":
        result = {{
            "data": [
                {{
                    "id": "gpt-5.4",
                    "model": "gpt-5.4",
                    "displayName": "GPT 5.4",
                    "description": "Primary GPT 5.4 model",
                    "hidden": False,
                    "defaultReasoningEffort": "medium",
                    "supportedReasoningEfforts": [
                        {{"reasoningEffort": "low"}},
                        {{"reasoningEffort": "medium"}},
                        {{"reasoningEffort": "high"}},
                    ],
                }},
                {{
                    "id": "gpt-5.4-mini",
                    "model": "gpt-5.4-mini",
                    "displayName": "GPT 5.4 Mini",
                    "description": "Fast GPT 5.4 Mini model",
                    "hidden": False,
                    "defaultReasoningEffort": "low",
                    "supportedReasoningEfforts": [
                        {{"reasoningEffort": "low"}},
                        {{"reasoningEffort": "medium"}},
                    ],
                }},
            ],
            "nextCursor": None,
        }}
    elif method == "mcpServerStatus/list":
        result = {{
            "data": [
                {{
                    "name": "conflua",
                    "authStatus": "unsupported",
                    "tools": {{
                        "room_list": {{
                            "name": "room_list",
                            "description": "List rooms",
                            "inputSchema": {{}},
                        }}
                    }},
                    "resources": [],
                    "resourceTemplates": [],
                }}
            ],
            "nextCursor": None,
        }}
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
    )


def test_session_endpoints_uuid_query_and_body_validation(core_server: LiveServer) -> None:
    valid_uuid = str(uuid4())
    upper_uuid = valid_uuid.upper()

    # Non-canonical / invalid UUIDs -> 422 session_id_invalid
    for bad_id in ("not-a-uuid", upper_uuid):
        _assert_error(
            core_server,
            "GET",
            f"/api/session/{bad_id}",
            expected_status=422,
            expected_code="session_id_invalid",
        )
        _assert_error(
            core_server,
            "PATCH",
            f"/api/session/{bad_id}",
            expected_status=422,
            expected_code="session_id_invalid",
            body={"name": "Valid Name"},
        )
        _assert_error(
            core_server,
            "GET",
            f"/api/session/{bad_id}/bindings",
            expected_status=422,
            expected_code="session_id_invalid",
        )
        _assert_error(
            core_server,
            "POST",
            f"/api/session/{bad_id}/close",
            expected_status=422,
            expected_code="session_id_invalid",
        )

    # Query param validation -> 422 validation_error
    _assert_error(
        core_server,
        "GET",
        "/api/session/models?all=notabool",
        expected_status=422,
        expected_code="validation_error",
    )
    _assert_error(
        core_server,
        "GET",
        "/api/session/models?runtime=agy",
        expected_status=422,
        expected_code="validation_error",
    )
    _assert_error(
        core_server,
        "GET",
        f"/api/session/{valid_uuid}?runtime=agy",
        expected_status=422,
        expected_code="validation_error",
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/session/{valid_uuid}/close?force=true",
        expected_status=422,
        expected_code="validation_error",
    )

    # Valid UUID with no bindings -> 200 []
    bindings = _api_json(
        core_server,
        "GET",
        f"/api/session/{valid_uuid}/bindings",
        expected_status=200,
    )
    assert bindings == []

    # POST /api/session validation: missing model, relative cwd, unknown runtime
    _assert_error(
        core_server,
        "POST",
        "/api/session",
        expected_status=422,
        expected_code="validation_error",
        body={"runtime": "codex", "cwd": str(core_server.root)},
    )
    _assert_error(
        core_server,
        "POST",
        "/api/session",
        expected_status=422,
        expected_code="workspace_path_not_absolute",
        body={"runtime": "codex", "cwd": "relative/path", "model": "gpt-5.4"},
    )
    _assert_error(
        core_server,
        "POST",
        "/api/session",
        expected_status=422,
        expected_code="validation_error",
        body={"runtime": "agy", "cwd": str(core_server.root), "model": "gpt-5.4"},
    )

    # PATCH /api/session/{sid} body validation
    _assert_error(
        core_server,
        "PATCH",
        f"/api/session/{valid_uuid}",
        expected_status=422,
        expected_code="unprocessable_entity",
        body={"name": "   "},
    )
    _assert_error(
        core_server,
        "PATCH",
        f"/api/session/{valid_uuid}",
        expected_status=422,
        expected_code="validation_error",
        body={"name": "bad\x00name"},
    )
    _assert_error(
        core_server,
        "PATCH",
        f"/api/session/{valid_uuid}",
        expected_status=422,
        expected_code="session_name_too_long",
        body={"name": "x" * 200},
    )
    _assert_error(
        core_server,
        "PATCH",
        f"/api/session/{valid_uuid}",
        expected_status=422,
        expected_code="validation_error",
        body={"name": "ok", "unexpected": True},
    )


def test_channel_session_and_member_control_guards(core_server: LiveServer) -> None:
    workspace = core_server.root / f"ws-a3-guards-{uuid4().hex[:8]}"
    _room_id, default_ch, extra_chs, human_id = _create_room_and_channels(
        core_server, workspace, extra_channels=("to-archive",)
    )
    archived_ch = extra_chs[0]
    archived_tree = _api_json(
        core_server,
        "GET",
        f"/api/channel/{archived_ch}/member/tree",
        expected_status=200,
    )
    archived_human_id = str(next(m["id"] for m in archived_tree["members"] if m["kind"] == "human"))
    _api_json(
        core_server,
        "POST",
        f"/api/channel/{archived_ch}/archive",
        expected_status=200,
    )

    # Unbound agent member in active channel
    unbound_agent = _api_json(
        core_server,
        "POST",
        f"/api/channel/{default_ch}/member",
        expected_status=201,
        body={"name": "unbound-bot"},
    )
    unbound_agent_id = str(unbound_agent["id"])
    valid_uuid = str(uuid4())

    # Channel session candidates validation & archived guard
    _assert_error(
        core_server,
        "GET",
        f"/api/channel/{default_ch}/session?runtime=agy",
        expected_status=422,
        expected_code="validation_error",
    )
    _assert_error(
        core_server,
        "GET",
        f"/api/channel/{archived_ch}/session?runtime=codex",
        expected_status=409,
        expected_code="channel_archived",
    )

    # Session member lookup & caller session header guard
    _assert_error(
        core_server,
        "GET",
        f"/api/channel/{default_ch}/session/{valid_uuid}/member",
        expected_status=404,
        expected_code="session_not_joined",
    )
    _assert_error(
        core_server,
        "GET",
        f"/api/channel/{default_ch}/session/{valid_uuid}/member",
        expected_status=404,
        expected_code="session_not_joined",
        headers={"X-Conflua-Session-Id": str(uuid4())},
    )

    # Human & unbound agent control guards
    for mid in (human_id, unbound_agent_id):
        _assert_error(
            core_server,
            "POST",
            f"/api/channel/{default_ch}/member/{mid}/interrupt",
            expected_status=409,
            expected_code="member_interrupt_unsupported",
        )
        resume_err = _assert_error(
            core_server,
            "POST",
            f"/api/channel/{default_ch}/member/{mid}/resume",
            expected_status=409,
            expected_code="member_resume_unsupported",
        )
        assert resume_err.get("outcome") == "rejected"
        assert resume_err.get("phase") == "resolve_member"

        _assert_error(
            core_server,
            "POST",
            f"/api/channel/{default_ch}/member/{mid}/close-session",
            expected_status=409,
            expected_code="member_close_session_unsupported",
        )
        _assert_error(
            core_server,
            "GET",
            f"/api/channel/{default_ch}/member/{mid}/model",
            expected_status=409,
            expected_code="member_model_unsupported",
        )
        _assert_error(
            core_server,
            "PATCH",
            f"/api/channel/{default_ch}/member/{mid}/model",
            expected_status=409,
            expected_code="member_model_unsupported",
            body={"sessionId": valid_uuid, "model": "gpt-5.4"},
        )
        _assert_error(
            core_server,
            "GET",
            f"/api/channel/{default_ch}/member/{mid}/mcp",
            expected_status=422,
            expected_code="member_mcp_unsupported",
        )

    # PATCH /model body validation (422 validation_error)
    _assert_error(
        core_server,
        "PATCH",
        f"/api/channel/{default_ch}/member/{human_id}/model",
        expected_status=422,
        expected_code="validation_error",
        body={"sessionId": valid_uuid},
    )
    _assert_error(
        core_server,
        "PATCH",
        f"/api/channel/{default_ch}/member/{human_id}/model",
        expected_status=422,
        expected_code="validation_error",
        body={"sessionId": "   ", "model": "gpt-5.4"},
    )
    _assert_error(
        core_server,
        "PATCH",
        f"/api/channel/{default_ch}/member/{human_id}/model",
        expected_status=422,
        expected_code="validation_error",
        body={"sessionId": valid_uuid, "model": "gpt-5.4", "extraField": 1},
    )

    # Archived channel guards across mutating / active-only member control endpoints
    archived_cases: tuple[tuple[str, str, dict[str, object] | None], ...] = (
        ("POST", "interrupt", None),
        ("POST", "resume", None),
        ("POST", "close-session", None),
        ("GET", "model", None),
        ("PATCH", "model", {"sessionId": valid_uuid, "model": "gpt-5.4"}),
    )
    for method, suffix, body in archived_cases:
        _assert_error(
            core_server,
            method,
            f"/api/channel/{archived_ch}/member/{archived_human_id}/{suffix}",
            expected_status=409,
            expected_code="channel_archived",
            body=body,
        )
    # GET /mcp is read-only (resolve_channel), so human member on archived channel -> 422
    _assert_error(
        core_server,
        "GET",
        f"/api/channel/{archived_ch}/member/{archived_human_id}/mcp",
        expected_status=422,
        expected_code="member_mcp_unsupported",
    )


def test_codex_session_controls_lifecycle_parity(core_server: LiveServer) -> None:
    workspace = core_server.root / f"ws-a3-live-{uuid4().hex[:8]}"
    _room_id, default_ch, extra_chs, _human_id = _create_room_and_channels(
        core_server, workspace, extra_channels=("beta",)
    )
    beta_ch = extra_chs[0]

    archived_sid = str(uuid4())
    active_no_turn_sid = str(uuid4())
    stub_codex = _write_dual_stub_codex(
        workspace,
        initial_threads=[
            {
                "id": archived_sid,
                "modelProvider": "openai",
                "status": {"type": "idle"},
                "name": "Archived Thread",
                "preview": "Archived Thread",
                "model": "gpt-5.4",
                "cwd": str(workspace),
                "archived": True,
                "turns": [],
            },
            {
                "id": active_no_turn_sid,
                "modelProvider": "openai",
                "status": {"type": "active"},
                "name": "Active Without Turn",
                "preview": "Active Without Turn",
                "model": "gpt-5.4",
                "cwd": str(workspace),
                "archived": False,
                "turns": [],
            },
        ],
    )

    prev_prefs = _api_json(core_server, "GET", "/api/preferences", expected_status=200)
    prev_codex = (prev_prefs.get("agents") or {}).get("codex") or {}
    try:
        _api_json(
            core_server,
            "PATCH",
            "/api/preferences",
            expected_status=200,
            body={"agents": {"codex": {"path": str(stub_codex)}}},
        )

        # 1. GET /api/session/models
        models = _api_json(
            core_server,
            "GET",
            "/api/session/models?runtime=codex&all=true",
            expected_status=200,
        )
        assert isinstance(models, list)
        assert any(m["id"] == "gpt-5.4" for m in models)

        # 2. POST /api/session -> exact 12-field CreatedSession contract
        created = _api_json(
            core_server,
            "POST",
            "/api/session",
            expected_status=201,
            body={
                "runtime": "codex",
                "cwd": str(workspace),
                "model": "gpt-5.4",
                "reasoningEffort": "medium",
            },
        )
        expected_created_keys = {
            "id",
            "provider",
            "runtime",
            "name",
            "status",
            "archived",
            "model",
            "reasoningEffort",
            "cwd",
            "requestedModel",
            "usable",
            "canRename",
        }
        assert set(created.keys()) == expected_created_keys
        assert created["runtime"] == "codex"
        assert created["requestedModel"] == "gpt-5.4"
        assert created["usable"] is None
        assert created["canRename"] is True
        sid = str(created["id"])

        # 3. Bind same session in beta first, then default channel (verify joinedChannels sort)
        beta_member = _api_json(
            core_server,
            "POST",
            f"/api/channel/{beta_ch}/member",
            expected_status=201,
            body={"name": "codex-beta"},
        )
        _api_json(
            core_server,
            "POST",
            f"/api/channel/{beta_ch}/member/{beta_member['id']}/bind",
            expected_status=201,
            body={"sessionId": sid, "runtime": "codex"},
        )
        default_member = _api_json(
            core_server,
            "POST",
            f"/api/channel/{default_ch}/member",
            expected_status=201,
            body={"name": "codex-default"},
        )
        default_member_id = str(default_member["id"])
        _api_json(
            core_server,
            "POST",
            f"/api/channel/{default_ch}/member/{default_member_id}/bind",
            expected_status=201,
            body={"sessionId": sid, "runtime": "codex"},
        )

        # 4. GET /api/channel/{id}/session: filter archived, sort joinedChannels, 14 keys
        candidates = _api_json(
            core_server,
            "GET",
            f"/api/channel/{default_ch}/session?runtime=codex",
            expected_status=200,
        )
        assert not any(c["id"] == archived_sid for c in candidates), (
            f"archived session must be filtered out: {candidates!r}"
        )
        cand = next(c for c in candidates if c["id"] == sid)
        expected_cand_keys = {
            "id",
            "name",
            "provider",
            "runtime",
            "model",
            "presence",
            "observedAt",
            "canRename",
            "archived",
            "memberId",
            "joinedChannels",
            "usable",
            "unavailableReason",
            "unavailableReasonCode",
        }
        assert set(cand.keys()) == expected_cand_keys
        assert cand["memberId"] == default_member_id
        assert isinstance(cand["observedAt"], str) and cand["observedAt"]
        joined = cand["joinedChannels"]
        assert len(joined) == 2
        assert joined[0]["id"] == default_ch
        assert joined[0]["isDefault"] is True
        assert set(joined[0].keys()) == {"id", "name", "isDefault", "workspaceKind"}
        assert joined[1]["id"] == beta_ch
        assert joined[1]["isDefault"] is False

        # 5. GET /api/channel/{id}/session/{sid}/member
        member_meta = _api_json(
            core_server,
            "GET",
            f"/api/channel/{default_ch}/session/{sid}/member",
            expected_status=200,
            headers={"X-Conflua-Session-Id": sid},
        )
        assert member_meta["id"] == default_member_id
        _assert_error(
            core_server,
            "GET",
            f"/api/channel/{default_ch}/session/{sid}/member",
            expected_status=404,
            expected_code="session_not_joined",
            headers={"X-Conflua-Session-Id": str(uuid4())},
        )

        # 6. GET /api/session/{sid}/bindings & POST /api/session/{sid}/close while bound
        bindings = _api_json(
            core_server,
            "GET",
            f"/api/session/{sid}/bindings",
            expected_status=200,
        )
        assert len(bindings) == 2
        bound_err = _assert_error(
            core_server,
            "POST",
            f"/api/session/{sid}/close",
            expected_status=409,
            expected_code="session_bound_elsewhere",
        )
        assert bound_err.get("outcome") == "rejected"
        assert bound_err.get("sessionId") == sid
        assert isinstance(bound_err.get("bindings"), list) and len(bound_err["bindings"]) == 2

        # 7. PATCH /api/session/{sid}
        renamed = _api_json(
            core_server,
            "PATCH",
            f"/api/session/{sid}",
            expected_status=200,
            body={"name": "Renamed Parity Thread"},
        )
        assert renamed["id"] == sid
        assert renamed["name"] == "Renamed Parity Thread"
        assert renamed["canRename"] is True

        # 8. POST /member/{mid}/interrupt -> strict 2-field {status, turnId}
        interrupt_res = _api_json(
            core_server,
            "POST",
            f"/api/channel/{default_ch}/member/{default_member_id}/interrupt",
            expected_status=200,
        )
        assert set(interrupt_res.keys()) == {"status", "turnId"}
        assert interrupt_res["status"] == "not_running"
        assert interrupt_res["turnId"] is None

        # Active thread without active turn -> 409 session_interrupt_turn_unavailable
        no_turn_member = _api_json(
            core_server,
            "POST",
            f"/api/channel/{default_ch}/member",
            expected_status=201,
            body={"name": "active-no-turn"},
        )
        _api_json(
            core_server,
            "POST",
            f"/api/channel/{default_ch}/member/{no_turn_member['id']}/bind",
            expected_status=201,
            body={"sessionId": active_no_turn_sid, "runtime": "codex"},
        )
        _assert_error(
            core_server,
            "POST",
            f"/api/channel/{default_ch}/member/{no_turn_member['id']}/interrupt",
            expected_status=409,
            expected_code="session_interrupt_turn_unavailable",
        )

        # 9. GET & PATCH /member/{mid}/model (including invalid model & snake_case)
        catalog = _api_json(
            core_server,
            "GET",
            f"/api/channel/{default_ch}/member/{default_member_id}/model",
            expected_status=200,
        )
        assert catalog["sessionId"] == sid
        assert catalog["currentModel"] == "gpt-5.4"
        assert any(m["id"] == "gpt-5.4-mini" for m in catalog["models"])

        _assert_error(
            core_server,
            "PATCH",
            f"/api/channel/{default_ch}/member/{default_member_id}/model",
            expected_status=409,
            expected_code="session_model_not_available",
            body={"sessionId": sid, "model": "nonexistent-model"},
        )
        updated_catalog = _api_json(
            core_server,
            "PATCH",
            f"/api/channel/{default_ch}/member/{default_member_id}/model",
            expected_status=200,
            body={"session_id": sid, "model": "gpt-5.4-mini", "reasoning_effort": "low"},
        )
        assert updated_catalog["currentModel"] == "gpt-5.4-mini"
        assert updated_catalog["currentReasoningEffort"] == "low"

        # 10. GET /member/{mid}/mcp
        mcp = _api_json(
            core_server,
            "GET",
            f"/api/channel/{default_ch}/member/{default_member_id}/mcp",
            expected_status=200,
        )
        assert isinstance(mcp.get("servers"), list)
        assert any(s["name"] == "conflua" for s in mcp["servers"])

        # 11. POST /member/{mid}/resume
        resumed = _api_json(
            core_server,
            "POST",
            f"/api/channel/{default_ch}/member/{default_member_id}/resume",
            expected_status=200,
        )
        assert resumed["id"] == default_member_id

        # 12. Unbind beta, then close via POST /member/{mid}/close-session
        _api_json(
            core_server,
            "POST",
            f"/api/channel/{beta_ch}/member/{beta_member['id']}/unbind",
            expected_status=200,
        )
        closed_member = _api_json(
            core_server,
            "POST",
            f"/api/channel/{default_ch}/member/{default_member_id}/close-session",
            expected_status=200,
        )
        assert closed_member["id"] == default_member_id
        assert closed_member["sessionId"] == sid
        assert closed_member["presence"] in ("offline", "unknown")

        # Unbind default member -> bindings now empty, standalone close works
        _api_json(
            core_server,
            "POST",
            f"/api/channel/{default_ch}/member/{default_member_id}/unbind",
            expected_status=200,
        )
        assert (
            _api_json(
                core_server,
                "GET",
                f"/api/session/{sid}/bindings",
                expected_status=200,
            )
            == []
        )
        closed_receipt = _api_json(
            core_server,
            "POST",
            f"/api/session/{sid}/close",
            expected_status=200,
        )
        assert closed_receipt["sessionId"] == sid
        assert closed_receipt["status"] in ("closed", "not_found")
    finally:
        _api_json(
            core_server,
            "PATCH",
            "/api/preferences",
            expected_status=200,
            body={"agents": {"codex": {"path": prev_codex.get("path")}}},
        )
