"""Multimodal image delivery & concurrent multi-agent delivery parity contract tests."""

from __future__ import annotations

import base64
import json
import time
import urllib.error
import urllib.request
from collections.abc import Mapping
from pathlib import Path
from typing import Any
from uuid import uuid4

from contract.conftest import (
    LiveServer,
    write_native_python_cli_stub,
    write_python_cli_stub,
)

# Valid 1x1 red PNG
_PNG_1X1_B64 = (
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQ"
    "DwAEhQGAhKmMIQAAAABJRU5ErkJggg=="
)
_PNG_1X1_BYTES = base64.b64decode(_PNG_1X1_B64)


def _api_request(
    server: LiveServer,
    method: str,
    path: str,
    *,
    body: Mapping[str, object] | None = None,
    raw_body: bytes | None = None,
    content_type: str | None = None,
    timeout: float = 15.0,
) -> tuple[int, bytes]:
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    headers: dict[str, str] = {}
    data: bytes | None = raw_body
    if body is not None:
        data = json.dumps(body).encode("utf-8")
        headers["Content-Type"] = "application/json"
    elif content_type is not None:
        headers["Content-Type"] = content_type
    req = urllib.request.Request(f"{server.url}{path}", data=data, method=method, headers=headers)
    try:
        with opener.open(req, timeout=timeout) as resp:
            return int(resp.status), resp.read()
    except urllib.error.HTTPError as exc:
        return int(exc.code), exc.read()


def _api_json(
    server: LiveServer,
    method: str,
    path: str,
    *,
    expected_status: int,
    body: Mapping[str, object] | None = None,
) -> Any:
    status, raw = _api_request(server, method, path, body=body)
    assert status == expected_status, (
        f"{method} {path} returned {status} (expected {expected_status}): "
        f"{raw.decode('utf-8', errors='replace')}"
    )
    return json.loads(raw.decode("utf-8")) if raw else None


def _upload_png(server: LiveServer, channel_id: str, filename: str = "shot.png") -> dict[str, Any]:
    boundary = f"----ConfluaBoundary{uuid4().hex}"
    body = (
        (
            f"--{boundary}\r\n"
            f'Content-Disposition: form-data; name="file"; filename="{filename}"\r\n'
            f"Content-Type: image/png\r\n\r\n"
        ).encode()
        + _PNG_1X1_BYTES
        + f"\r\n--{boundary}--\r\n".encode()
    )
    status, raw = _api_request(
        server,
        "POST",
        f"/api/channel/{channel_id}/image",
        raw_body=body,
        content_type=f"multipart/form-data; boundary={boundary}",
    )
    assert status == 201, f"image upload failed ({status}): {raw.decode('utf-8', errors='replace')}"
    payload = json.loads(raw.decode("utf-8"))
    assert isinstance(payload, dict)
    return payload


def _read_jsonl(path: Path) -> list[dict[str, Any]]:
    if not path.is_file():
        return []
    records: list[dict[str, Any]] = []
    for line in path.read_text(encoding="utf-8").splitlines():
        stripped = line.strip()
        if not stripped:
            continue
        try:
            obj = json.loads(stripped)
        except json.JSONDecodeError:
            return []
        if isinstance(obj, dict):
            records.append(obj)
    return records


def _wait_until(predicate: Any, *, timeout: float = 10.0, desc: str) -> Any:
    deadline = time.monotonic() + timeout
    last: Any = None
    while time.monotonic() < deadline:
        last = predicate()
        if last:
            return last
        time.sleep(0.05)
    raise AssertionError(f"Timed out after {timeout:.1f}s waiting for {desc}; last={last!r}")


def _write_recording_acp_stub(root: Path, log_file: Path) -> Path:
    return write_python_cli_stub(
        root / f"stub-agy-mm-{uuid4().hex[:6]}",
        f"""#!/usr/bin/env python3
import json, sys, uuid
from pathlib import Path

LOG_FILE = Path({str(log_file)!r})

if "--version" in sys.argv:
    print("agy 1.9.0")
    raise SystemExit(0)

def emit(obj):
    sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\\n")
    sys.stdout.flush()

def record(entry):
    with LOG_FILE.open("a", encoding="utf-8") as fh:
        fh.write(json.dumps(entry, ensure_ascii=False) + "\\n")
        fh.flush()

for raw in sys.stdin:
    raw = raw.strip()
    if not raw:
        continue
    msg = json.loads(raw)
    mid = msg.get("id")
    method = msg.get("method", "")
    params = msg.get("params") or {{}}
    if method == "initialize":
        emit({{
            "jsonrpc": "2.0",
            "id": mid,
            "result": {{"protocolVersion": 1, "agentCapabilities": {{}}}},
        }})
    elif method == "session/new":
        sid = str(uuid.uuid4())
        emit({{"jsonrpc": "2.0", "id": mid, "result": {{"sessionId": sid, "configOptions": []}}}})
    elif method == "session/load":
        emit({{"jsonrpc": "2.0", "id": mid, "result": {{"configOptions": []}}}})
    elif method == "session/prompt":
        record({{"method": method, "params": params}})
        sid = params.get("sessionId", "")
        emit({{
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {{
                "sessionId": sid,
                "update": {{
                    "sessionUpdate": "agent_message_chunk",
                    "content": {{"type": "text", "text": "ACP received image"}},
                }},
            }},
        }})
        emit({{"jsonrpc": "2.0", "id": mid, "result": {{"stopReason": "end_turn"}}}})
    elif mid is not None:
        emit({{"jsonrpc": "2.0", "id": mid, "result": {{}}}})
""",
    )


def _write_recording_codex_stub(root: Path, log_file: Path) -> Path:
    return write_python_cli_stub(
        root / f"stub-codex-mm-{uuid4().hex[:6]}",
        f"""#!/usr/bin/env python3
import json, sys, uuid
from pathlib import Path

LOG_FILE = Path({str(log_file)!r})

if "--version" in sys.argv:
    print("codex-cli 0.99.0")
    raise SystemExit(0)

threads = {{}}

def emit(obj):
    sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\\n")
    sys.stdout.flush()

def record(entry):
    with LOG_FILE.open("a", encoding="utf-8") as fh:
        fh.write(json.dumps(entry, ensure_ascii=False) + "\\n")
        fh.flush()

for raw in sys.stdin:
    raw = raw.strip()
    if not raw:
        continue
    msg = json.loads(raw)
    mid = msg.get("id")
    method = msg.get("method", "")
    params = msg.get("params") or {{}}
    if method == "initialize":
        emit({{
            "jsonrpc": "2.0",
            "id": mid,
            "result": {{"serverInfo": {{"name": "stub-codex", "version": "0.99.0"}}}},
        }})
    elif method == "initialized":
        continue
    elif method == "model/list":
        model = {{
            "id": "gpt-5.4",
            "model": "gpt-5.4",
            "displayName": "GPT-5.4",
            "modelProvider": "openai",
            "isDefault": True,
            "supportedReasoningEfforts": [{{"reasoningEffort": "medium"}}],
        }}
        emit({{"jsonrpc": "2.0", "id": mid, "result": {{"data": [model], "nextCursor": None}}}})
    elif method == "skills/list":
        cwd = (params.get("cwds") or [""])[0]
        skill = {{
            "name": "conflua:conflua",
            "description": "Conflua",
            "shortDescription": "Conflua",
            "path": "conflua/SKILL.md",
            "scope": "user",
            "enabled": True,
            "pluginId": "conflua@conflua-local",
        }}
        res = {{"data": [{{"cwd": cwd, "skills": [skill], "errors": []}}]}}
        emit({{"jsonrpc": "2.0", "id": mid, "result": res}})
    elif method == "mcpServerStatus/list":
        emit({{"jsonrpc": "2.0", "id": mid, "result": {{"data": [], "nextCursor": None}}}})
    elif method == "thread/loaded/list":
        res = {{"data": list(threads.keys()), "nextCursor": None}}
        emit({{"jsonrpc": "2.0", "id": mid, "result": res}})
    elif method == "thread/list":
        res = {{"data": list(threads.values()), "nextCursor": None}}
        emit({{"jsonrpc": "2.0", "id": mid, "result": res}})
    elif method == "thread/start":
        tid = str(uuid.uuid4())
        eff = params.get("reasoningEffort") or "medium"
        t = {{
            "id": tid,
            "cwd": params.get("cwd", ""),
            "model": params.get("model") or "gpt-5.4",
            "modelProvider": "openai",
            "reasoningEffort": eff,
            "name": "CodexMM",
            "preview": "",
            "status": {{"type": "idle"}},
            "turns": [],
        }}
        threads[tid] = t
        res = {{
            "thread": t,
            "model": t["model"],
            "modelProvider": "openai",
            "reasoningEffort": eff,
        }}
        emit({{"jsonrpc": "2.0", "id": mid, "result": res}})
    elif method in ("thread/read", "thread/resume"):
        tid = params.get("threadId", "")
        t = threads.get(tid) or {{
            "id": tid,
            "cwd": params.get("cwd", ""),
            "model": "gpt-5.4",
            "modelProvider": "openai",
            "name": "CodexMM",
            "preview": "",
            "status": {{"type": "idle"}},
            "turns": [],
        }}
        threads[tid] = t
        res = {{"thread": t, "model": t["model"], "modelProvider": "openai"}}
        emit({{"jsonrpc": "2.0", "id": mid, "result": res}})
    elif method == "thread/queue/add":
        record({{"method": method, "params": params}})
        cid = params.get("clientUserMessageId", "")
        qs = {{"id": "qs-" + uuid.uuid4().hex[:8], "clientUserMessageId": cid, "status": "queued"}}
        emit({{"jsonrpc": "2.0", "id": mid, "result": {{"queuedSubmission": qs}}}})
    elif method == "thread/queue/start":
        res = {{"started": True, "turnId": "turn-" + uuid.uuid4().hex[:8]}}
        emit({{"jsonrpc": "2.0", "id": mid, "result": res}})
    elif method == "thread/items/list":
        emit({{"jsonrpc": "2.0", "id": mid, "result": {{"data": [], "nextCursor": None}}}})
    elif mid is not None:
        emit({{"jsonrpc": "2.0", "id": mid, "result": {{}}}})
""",
    )


def _write_recording_claude_stub(root: Path, projects_dir: Path, log_file: Path) -> Path:
    projects_dir.mkdir(parents=True, exist_ok=True)
    return write_native_python_cli_stub(
        root / f"stub-claude-mm-{uuid4().hex[:6]}",
        f"""#!/usr/bin/env python3
import json, sys
from pathlib import Path

PROJECTS_DIR = Path({str(projects_dir)!r})
LOG_FILE = Path({str(log_file)!r})

if "--version" in sys.argv:
    print("claude 1.0.99")
    raise SystemExit(0)

if len(sys.argv) >= 3 and sys.argv[1] == "auth" and sys.argv[2] == "status":
    print(json.dumps({{"loggedIn": True, "projectsDirectory": str(PROJECTS_DIR)}}))
    raise SystemExit(0)

def emit(obj):
    sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\\n")
    sys.stdout.flush()

def record(entry):
    with LOG_FILE.open("a", encoding="utf-8") as fh:
        fh.write(json.dumps(entry, ensure_ascii=False) + "\\n")
        fh.flush()

sid = ""
if "--session-id" in sys.argv:
    sid = sys.argv[sys.argv.index("--session-id") + 1]
elif "--resume" in sys.argv:
    sid = sys.argv[sys.argv.index("--resume") + 1]

emit({{"type": "system", "subtype": "init", "session_id": sid, "model": "claude-sonnet-4-5"}})

for raw in sys.stdin:
    raw = raw.strip()
    if not raw:
        continue
    frame = json.loads(raw)
    if frame.get("type") == "control_request":
        emit({{
            "type": "control_response",
            "response": {{
                "subtype": "success",
                "request_id": frame.get("request_id"),
                "response": {{}},
            }},
        }})
    elif frame.get("type") == "user":
        record(frame)
        emit({{
            "type": "assistant",
            "message": {{"content": [{{"type": "text", "text": "Claude received image"}}]}},
        }})
        emit({{
            "type": "result",
            "subtype": "success",
            "is_error": False,
            "result": "Claude received image",
        }})
""",
    )


def test_multimodal_image_and_concurrent_multi_agent_delivery_parity(
    core_server: LiveServer, tmp_path: Path
) -> None:
    workspace = (core_server.root / f"ws-mm-{uuid4().hex[:8]}").resolve()
    workspace.mkdir(parents=True, exist_ok=True)
    ws_img = workspace / "diagram.png"
    ws_img.write_bytes(_PNG_1X1_BYTES)

    acp_log = tmp_path / "acp.jsonl"
    codex_log = tmp_path / "codex.jsonl"
    claude_log = tmp_path / "claude.jsonl"
    stub_agy = _write_recording_acp_stub(tmp_path, acp_log)
    stub_codex = _write_recording_codex_stub(tmp_path, codex_log)
    stub_claude = _write_recording_claude_stub(tmp_path, tmp_path / "claude-proj", claude_log)

    prev_prefs = _api_json(core_server, "GET", "/api/preferences", expected_status=200)
    prev_agents = prev_prefs.get("agents") or {}
    restore_agents = {
        rt: {"path": str((prev_agents.get(rt) or {}).get("path") or rt)}
        for rt in ("antigravity", "codex", "claude")
    }
    try:
        _run_multimodal_delivery_assertions(
            core_server,
            workspace,
            stub_agy,
            stub_codex,
            stub_claude,
            acp_log,
            codex_log,
            claude_log,
        )
    finally:
        _api_json(
            core_server,
            "PATCH",
            "/api/preferences",
            expected_status=200,
            body={"agents": restore_agents},
        )


def _run_multimodal_delivery_assertions(
    core_server: LiveServer,
    workspace: Path,
    stub_agy: Path,
    stub_codex: Path,
    stub_claude: Path,
    acp_log: Path,
    codex_log: Path,
    claude_log: Path,
) -> None:
    _api_json(
        core_server,
        "PATCH",
        "/api/preferences",
        expected_status=200,
        body={
            "agents": {
                "antigravity": {"path": str(stub_agy)},
                "codex": {"path": str(stub_codex)},
                "claude": {"path": str(stub_claude)},
            }
        },
    )

    room = _api_json(
        core_server,
        "POST",
        "/api/room",
        expected_status=201,
        body={"name": f"mm-room-{uuid4().hex[:6]}", "workspacePath": str(workspace)},
    )
    room_id = str(room["id"])
    issued = _api_json(
        core_server, "POST", f"/api/room/{room_id}/channel/issue-id", expected_status=200
    )
    channel = _api_json(
        core_server,
        "POST",
        f"/api/room/{room_id}/channel",
        expected_status=201,
        body={
            "channelId": issued["channelId"],
            "name": "mm-concurrent",
            "description": "",
            "useWorktree": False,
        },
    )
    channel_id = str(channel["id"])

    agy_member = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/add",
        expected_status=201,
        body={
            "name": "AgyMM",
            "session": {"kind": "new", "runtime": "antigravity", "model": "gemini-3-pro"},
        },
    )
    codex_member = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/add",
        expected_status=201,
        body={
            "name": "CodexMM",
            "session": {
                "kind": "new",
                "runtime": "codex",
                "model": "gpt-5.4",
                "reasoningEffort": "medium",
            },
        },
    )
    claude_member = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/add",
        expected_status=201,
        body={
            "name": "ClaudeMM",
            "session": {"kind": "new", "runtime": "claude", "model": "claude-sonnet-4-5"},
        },
    )

    uploaded = _upload_png(core_server, channel_id)
    image_url = str(uploaded["url"])
    image_id = str(uploaded["id"])

    # Single message mentioning all 3 runtimes concurrently with uploaded + workspace images.
    msg = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/message",
        expected_status=201,
        body={
            "content": (
                f"@AgyMM @CodexMM @ClaudeMM review ![upload]({image_url}) and ![ws](diagram.png)"
            ),
            "mentionedMemberIds": [
                str(agy_member["id"]),
                str(codex_member["id"]),
                str(claude_member["id"]),
            ],
            "publicationId": f"pub-mm-{uuid4().hex[:8]}",
        },
    )
    msg_id = str(msg["id"])

    def _all_three_delivered() -> (
        tuple[list[dict[str, Any]], list[dict[str, Any]], list[dict[str, Any]]] | None
    ):
        detail = _api_json(
            core_server,
            "GET",
            f"/api/channel/{channel_id}/message/{msg_id}",
            expected_status=200,
        )
        for_msg = detail.get("deliveries") or []
        acp_records = _read_jsonl(acp_log)
        codex_records = _read_jsonl(codex_log)
        claude_records = _read_jsonl(claude_log)
        if (
            len(for_msg) == 3
            and all(d.get("status") in {"queued", "received"} for d in for_msg)
            and acp_records
            and codex_records
            and claude_records
        ):
            return acp_records, codex_records, claude_records
        return None

    acp_calls, codex_calls, claude_frames = _wait_until(
        _all_three_delivered, timeout=12.0, desc="all 3 concurrent deliveries"
    )

    # 1. Antigravity ACP received base64 image blocks (upload + workspace) & POSIX local path.
    acp_prompt = acp_calls[-1]["params"]["prompt"]
    acp_text = acp_prompt[0]["text"]
    assert image_url not in acp_text, f"Managed image URL not rewritten: {acp_text}"
    assert f"/{image_id}.png" in acp_text and "\\\\?\\" not in acp_text
    acp_images = [b for b in acp_prompt if b.get("type") == "image"]
    assert len(acp_images) == 2, f"Expected 2 ACP image blocks, got {acp_images}"
    assert all(b["mimeType"] == "image/png" and b["data"] == _PNG_1X1_B64 for b in acp_images)

    # 2. Claude received Anthropic base64 image blocks & rewritten POSIX local path.
    claude_content = claude_frames[-1]["message"]["content"]
    claude_text = claude_content[0]["text"]
    assert image_url not in claude_text, f"Claude managed image URL not rewritten: {claude_text}"
    assert f"/{image_id}.png" in claude_text and "\\\\?\\" not in claude_text
    claude_images = [b for b in claude_content if b.get("type") == "image"]
    assert len(claude_images) == 2, f"Expected 2 Claude image blocks, got {claude_images}"
    assert all(
        b["source"] == {"type": "base64", "media_type": "image/png", "data": _PNG_1X1_B64}
        for b in claude_images
    )

    # 3. Codex received rewritten clean POSIX local path (no /api/channel/... URL, no \\?\).
    codex_input = codex_calls[-1]["params"]["input"]
    codex_text = codex_input[0]["text"]
    assert image_url not in codex_text, f"Codex managed image URL not rewritten: {codex_text}"
    assert f"/{image_id}.png" in codex_text and "\\\\?\\" not in codex_text
