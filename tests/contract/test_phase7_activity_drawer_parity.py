from __future__ import annotations

import base64
import hashlib
import json
import os
import socket
import time
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Mapping
from pathlib import Path
from typing import Any
from uuid import uuid4

from contract.conftest import LiveServer, write_native_python_cli_stub, write_python_cli_stub

_WS_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"


def _is_rust_target() -> bool:
    return bool(os.environ.get("CONFLUA_CONTRACT_SERVER_CMD", "").strip())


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


def _wait_until(predicate: Any, *, timeout: float, interval: float = 0.05, desc: str) -> Any:
    deadline = time.monotonic() + timeout
    last_val: Any = None
    while time.monotonic() < deadline:
        last_val = predicate()
        if last_val:
            return last_val
        time.sleep(interval)
    raise AssertionError(f"Timed out waiting for {desc} (last={last_val!r})")


def _recv_exact(sock: socket.socket, buf: bytearray, needed: int) -> None:
    while len(buf) < needed:
        chunk = sock.recv(65536)
        if not chunk:
            raise EOFError("WebSocket closed before expected bytes arrived")
        buf.extend(chunk)


def _ws_read_frames(
    server_url: str,
    path: str,
    *,
    max_frames: int,
    timeout: float = 5.0,
) -> list[tuple[int, bytes]]:
    parsed = urllib.parse.urlparse(server_url)
    host = parsed.hostname or "127.0.0.1"
    port = parsed.port or 80
    key = base64.b64encode(os.urandom(16)).decode("ascii")
    expected_accept = base64.b64encode(
        hashlib.sha1((key + _WS_GUID).encode("ascii")).digest()
    ).decode("ascii")
    with socket.create_connection((host, port), timeout=timeout) as sock:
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
        raw_buf = bytearray()
        while b"\r\n\r\n" not in raw_buf:
            chunk = sock.recv(4096)
            if not chunk:
                break
            raw_buf.extend(chunk)
        sep_idx = raw_buf.index(b"\r\n\r\n")
        header_text = bytes(raw_buf[:sep_idx]).decode("ascii", errors="replace")
        del raw_buf[: sep_idx + 4]
        assert "101 Switching Protocols" in header_text, header_text
        assert f"sec-websocket-accept: {expected_accept}".lower() in header_text.lower()

        frames: list[tuple[int, bytes]] = []
        while len(frames) < max_frames:
            try:
                _recv_exact(sock, raw_buf, 2)
            except (TimeoutError, EOFError):
                break
            b0 = raw_buf[0]
            b1 = raw_buf[1]
            opcode = b0 & 0x0F
            masked = (b1 & 0x80) != 0
            length = b1 & 0x7F
            offset = 2
            if length == 126:
                _recv_exact(sock, raw_buf, offset + 2)
                length = int.from_bytes(raw_buf[offset : offset + 2], "big")
                offset += 2
            elif length == 127:
                _recv_exact(sock, raw_buf, offset + 8)
                length = int.from_bytes(raw_buf[offset : offset + 8], "big")
                offset += 8
            mask_key = b""
            if masked:
                _recv_exact(sock, raw_buf, offset + 4)
                mask_key = bytes(raw_buf[offset : offset + 4])
                offset += 4
            _recv_exact(sock, raw_buf, offset + length)
            payload = bytearray(raw_buf[offset : offset + length])
            del raw_buf[: offset + length]
            if masked:
                for i in range(len(payload)):
                    payload[i] ^= mask_key[i % 4]
            if opcode == 0x8:  # Close
                break
            if opcode in (0x9, 0xA):  # Ping / Pong
                continue
            frames.append((opcode, bytes(payload)))
        return frames


def _ws_fetch_events_snapshot(
    server: LiveServer, channel_id: str, member_id: str
) -> tuple[dict[str, Any], list[dict[str, Any]]]:
    path = f"/api/channel/{channel_id}/member/{member_id}/terminal/stream?format=events"
    frames = _ws_read_frames(server.url, path, max_frames=2, timeout=2.0)
    assert frames, f"expected ready frame from {path}"
    ready = json.loads(frames[0][1].decode("utf-8"))
    assert ready["type"] == "ready"
    assert ready["protocol"] == "events"
    events: list[dict[str, Any]] = []
    for opcode, payload in frames[1:]:
        if opcode != 0x1:
            continue
        frame = json.loads(payload.decode("utf-8"))
        if frame.get("type") == "snapshot":
            events.extend(frame.get("events") or [])
        elif frame.get("type") == "event" and isinstance(frame.get("event"), dict):
            events.append(frame["event"])
    return ready, events


def _ws_fetch_ansi_snapshot(
    server: LiveServer, channel_id: str, member_id: str
) -> tuple[dict[str, Any], bytes]:
    path = f"/api/channel/{channel_id}/member/{member_id}/terminal/stream?format=ansi"
    frames = _ws_read_frames(server.url, path, max_frames=2, timeout=2.0)
    assert frames, f"expected ready frame from {path}"
    ready = json.loads(frames[0][1].decode("utf-8"))
    assert ready["type"] == "ready"
    assert ready["protocol"] == "ansi"
    ansi_bytes = b"".join(payload for opcode, payload in frames[1:] if opcode in (0x1, 0x2))
    return ready, ansi_bytes


def _member_presence(server: LiveServer, channel_id: str, member_id: str) -> str:
    tree = _api_json(server, "GET", f"/api/channel/{channel_id}/member/tree", expected_status=200)
    member = next(m for m in tree["members"] if m["id"] == member_id)
    return str(member["presence"])


def _delivery_status(server: LiveServer, channel_id: str, message_id: str) -> str:
    msg = _api_json(
        server, "GET", f"/api/channel/{channel_id}/message/{message_id}", expected_status=200
    )
    return str(msg["deliveries"][0]["status"])


def _create_room_and_channel(server: LiveServer, workspace: Path, *, name: str) -> tuple[str, str]:
    workspace.mkdir(parents=True, exist_ok=True)
    room = _api_json(
        server,
        "POST",
        "/api/room",
        expected_status=201,
        body={"name": f"{name}-{uuid4().hex[:6]}", "workspacePath": str(workspace)},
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
            "name": name,
            "description": "",
            "useWorktree": False,
        },
    )
    return room_id, str(ch["id"])


def _write_stub_claude(root: Path, projects_dir: Path) -> Path:
    """Create a local stub Claude CLI implementing stream-json lifecycle & activity frames."""
    projects_dir.mkdir(parents=True, exist_ok=True)
    return write_native_python_cli_stub(
        root / f"stub-claude-p7-{uuid4().hex[:6]}",
        f"""#!/usr/bin/env python3
import json
import os
import sys
import time
from pathlib import Path

PROJECTS_DIR = Path({str(projects_dir)!r})

if "--version" in sys.argv:
    print("claude 1.0.99")
    raise SystemExit(0)

if len(sys.argv) >= 3 and sys.argv[1] == "auth" and sys.argv[2] == "status":
    print(json.dumps({{"loggedIn": True, "projectsDirectory": str(PROJECTS_DIR)}}))
    raise SystemExit(0)


def arg_value(flag: str) -> str | None:
    if flag in sys.argv:
        idx = sys.argv.index(flag)
        if idx + 1 < len(sys.argv):
            return sys.argv[idx + 1]
    return None


session_id = arg_value("--session-id") or arg_value("--resume") or ""
current_model = arg_value("--model") or "claude-sonnet-4-5"
current_effort = arg_value("--effort") or "medium"
cwd = os.getcwd()

# Persist a minimal Claude transcript under both projectsDirectory and ~/.claude/projects
# so both Python and Rust session stores can locate the session across close-session -> resume.
if session_id:
    transcript_lines = "\\n".join(
        [
            json.dumps(
                {{
                    "type": "user",
                    "sessionId": session_id,
                    "cwd": cwd,
                    "message": {{"role": "user", "content": "Claude Drawer Session"}},
                }}
            ),
            json.dumps(
                {{
                    "type": "assistant",
                    "sessionId": session_id,
                    "cwd": cwd,
                    "message": {{"model": current_model}},
                }}
            ),
        ]
    ) + "\\n"
    for base in (PROJECTS_DIR / "contract", Path.home() / ".claude" / "projects" / "contract"):
        base.mkdir(parents=True, exist_ok=True)
        (base / f"{{session_id}}.jsonl").write_text(transcript_lines, encoding="utf-8")


def emit(obj: dict) -> None:
    sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\\n")
    sys.stdout.flush()


def extract_user_text(frame: dict) -> str:
    content = (frame.get("message") or {{}}).get("content")
    if isinstance(content, str):
        return content
    if isinstance(content, list):
        return "\\n".join(
            str(b.get("text") or "")
            for b in content
            if isinstance(b, dict) and b.get("type") == "text"
        )
    return ""


for raw in sys.stdin:
    line = raw.strip()
    if not line:
        continue
    frame = json.loads(line)
    ftype = frame.get("type")
    if ftype == "control_request":
        req_id = frame.get("request_id")
        req = frame.get("request") or {{}}
        subtype = req.get("subtype")
        if subtype == "initialize":
            emit(
                {{
                    "type": "control_response",
                    "response": {{
                        "subtype": "success",
                        "request_id": req_id,
                        "response": {{
                            "account": {{"tokenSource": "oauth"}},
                            "models": [
                                {{
                                    "value": "claude-sonnet-4-5",
                                    "displayName": "Claude Sonnet 4.5",
                                    "description": "Balanced",
                                    "defaultEffortLevel": "medium",
                                    "supportedEffortLevels": ["low", "medium", "high"],
                                }},
                                {{
                                    "value": "claude-opus-4-6",
                                    "displayName": "Claude Opus 4.6",
                                    "description": "Deep reasoning",
                                    "defaultEffortLevel": "high",
                                    "supportedEffortLevels": ["medium", "high"],
                                }},
                            ],
                            "commands": [
                                {{"name": "review", "description": "Code review"}},
                            ],
                        }},
                    }},
                }}
            )
        elif subtype == "mcp_status":
            emit(
                {{
                    "type": "control_response",
                    "response": {{
                        "subtype": "success",
                        "request_id": req_id,
                        "response": {{
                            "mcpServers": [
                                {{
                                    "name": "conflua",
                                    "status": "connected",
                                    "tools": [
                                        {{"name": "task_create", "description": "Create task"}},
                                    ],
                                }},
                                {{
                                    "name": "github",
                                    "status": "connected",
                                    "tools": [
                                        {{"name": "list_issues", "description": "List issues"}},
                                    ],
                                }},
                            ]
                        }},
                    }},
                }}
            )
        elif subtype == "set_model":
            if isinstance(req.get("model"), str) and req["model"]:
                current_model = req["model"]
            emit(
                {{
                    "type": "control_response",
                    "response": {{"subtype": "success", "request_id": req_id, "response": {{}}}},
                }}
            )
        elif subtype == "apply_flag_settings":
            settings = req.get("settings") or {{}}
            if isinstance(settings.get("effortLevel"), str):
                current_effort = settings["effortLevel"]
            emit(
                {{
                    "type": "control_response",
                    "response": {{"subtype": "success", "request_id": req_id, "response": {{}}}},
                }}
            )
        elif subtype == "interrupt":
            emit(
                {{
                    "type": "control_response",
                    "response": {{"subtype": "success", "request_id": req_id, "response": {{}}}},
                }}
            )
        else:
            emit(
                {{
                    "type": "control_response",
                    "response": {{"subtype": "success", "request_id": req_id, "response": {{}}}},
                }}
            )
    elif ftype == "user":
        text = extract_user_text(frame)
        if "FULL_CLAUDE_TURN" in text:
            emit(
                {{
                    "type": "stream_event",
                    "event": {{
                        "type": "content_block_start",
                        "index": 0,
                        "content_block": {{"type": "thinking"}},
                    }},
                }}
            )
            emit(
                {{
                    "type": "stream_event",
                    "event": {{
                        "type": "content_block_delta",
                        "index": 0,
                        "delta": {{"type": "thinking_delta", "thinking": "Inspecting repo state"}},
                    }},
                }}
            )
            emit({{"type": "stream_event", "event": {{"type": "content_block_stop", "index": 0}}}})
            emit(
                {{
                    "type": "assistant",
                    "message": {{
                        "content": [
                            {{
                                "type": "tool_use",
                                "id": "tu_edit_1",
                                "name": "Edit",
                                "input": {{
                                    "file_path": "src/demo.py",
                                    "old_string": "count = 1\\n",
                                    "new_string": "count = 2\\n",
                                }},
                            }}
                        ]
                    }},
                }}
            )
            emit(
                {{
                    "type": "user",
                    "message": {{
                        "content": [
                            {{
                                "type": "tool_result",
                                "tool_use_id": "tu_edit_1",
                                "content": "Edited src/demo.py",
                            }}
                        ]
                    }},
                }}
            )
            emit(
                {{
                    "type": "assistant",
                    "message": {{
                        "content": [
                            {{
                                "type": "tool_use",
                                "id": "tu_mcp_1",
                                "name": "mcp__conflua__task_create",
                                "input": {{"title": "Verify drawer", "status": "in_progress"}},
                            }}
                        ]
                    }},
                }}
            )
            emit(
                {{
                    "type": "user",
                    "message": {{
                        "content": [
                            {{
                                "type": "tool_result",
                                "tool_use_id": "tu_mcp_1",
                                "content": [
                                    {{
                                        "type": "text",
                                        "text": json.dumps(
                                            {{
                                                "requestId": "req_c6_task",
                                                "data": {{
                                                    "seq": 42,
                                                    "title": "Verify drawer",
                                                    "status": "in_progress",
                                                }},
                                            }}
                                        ),
                                    }}
                                ],
                            }}
                        ]
                    }},
                }}
            )
            emit(
                {{
                    "type": "stream_event",
                    "event": {{
                        "type": "content_block_start",
                        "index": 1,
                        "content_block": {{"type": "text"}},
                    }},
                }}
            )
            emit(
                {{
                    "type": "stream_event",
                    "event": {{
                        "type": "content_block_delta",
                        "index": 1,
                        "delta": {{
                            "type": "text_delta",
                            "text": "Updated demo.py and created task #42.",
                        }},
                    }},
                }}
            )
            emit({{"type": "stream_event", "event": {{"type": "content_block_stop", "index": 1}}}})
            emit(
                {{
                    "type": "result",
                    "subtype": "success",
                    "is_error": False,
                    "duration_ms": 145,
                }}
            )
        elif "CRASH_CLAUDE_TURN" in text:
            emit(
                {{
                    "type": "stream_event",
                    "event": {{
                        "type": "content_block_start",
                        "index": 0,
                        "content_block": {{"type": "thinking"}},
                    }},
                }}
            )
            emit(
                {{
                    "type": "stream_event",
                    "event": {{
                        "type": "content_block_delta",
                        "index": 0,
                        "delta": {{"type": "thinking_delta", "thinking": "Running risky step"}},
                    }},
                }}
            )
            emit(
                {{
                    "type": "assistant",
                    "message": {{
                        "content": [
                            {{
                                "type": "tool_use",
                                "id": "tu_crash_1",
                                "name": "Bash",
                                "input": {{"command": "exit 1"}},
                            }}
                        ]
                    }},
                }}
            )
            time.sleep(0.05)
            os._exit(1)
        else:
            emit(
                {{
                    "type": "stream_event",
                    "event": {{
                        "type": "content_block_start",
                        "index": 0,
                        "content_block": {{"type": "text"}},
                    }},
                }}
            )
            emit(
                {{
                    "type": "stream_event",
                    "event": {{
                        "type": "content_block_delta",
                        "index": 0,
                        "delta": {{"type": "text_delta", "text": "Ack"}},
                    }},
                }}
            )
            emit({{"type": "stream_event", "event": {{"type": "content_block_stop", "index": 0}}}})
            emit({{"type": "result", "subtype": "success", "is_error": False, "duration_ms": 10}})
""",
    )


def _write_stub_acp_drawer(root: Path) -> tuple[Path, Path]:
    """Create a stateful local stub ACP CLI supporting both Antigravity and Grok."""
    state_file = root / f"stub_acp_p7_state_{uuid4().hex[:6]}.json"
    log_file = root / f"stub_acp_p7_prompts_{uuid4().hex[:6]}.jsonl"
    state_file.write_text(json.dumps({"sessions": {}}), encoding="utf-8")
    stub_path = write_python_cli_stub(
        root / f"stub-acp-p7-{uuid4().hex[:6]}",
        f"""#!/usr/bin/env python3
import contextlib
import json
import os
import sys
import threading
import time
import uuid
from pathlib import Path

STATE_FILE = Path({str(state_file)!r})
LOCK_FILE = Path({str(state_file) + ".lock"!r})
LOG_FILE = Path({str(log_file)!r})

is_grok = "agent" in sys.argv or "--no-auto-update" in sys.argv
thought_key = "reasoning_effort" if is_grok else "thought_level"
default_model = "grok-4" if is_grok else "gemini-4-neon"

if "--version" in sys.argv:
    print("grok-cli 0.99.0" if is_grok else "antigravity-cli 0.99.0")
    raise SystemExit(0)

if "models" in sys.argv and "acp" not in sys.argv and "agent" not in sys.argv:
    if is_grok:
        print("Available models:\\n  - grok-4 (default)\\n  - grok-3-mini")
    else:
        print("gemini-4-neon-high\\tGemini 4 Neon (High)")
        print("gemini-4-neon-low\\tGemini 4 Neon (Low)")
    raise SystemExit(0)

out_lock = threading.Lock()


def emit(obj: dict) -> None:
    with out_lock:
        sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\\n")
        sys.stdout.flush()


def notify_update(sid: str, update: dict) -> None:
    emit(
        {{
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {{"sessionId": sid, "update": update}},
        }}
    )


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


def append_log(entry: dict) -> None:
    with file_lock(LOCK_FILE):
        with LOG_FILE.open("a", encoding="utf-8") as fh:
            fh.write(json.dumps(entry) + "\\n")


def update_state(fn):
    with file_lock(LOCK_FILE):
        doc = json.loads(STATE_FILE.read_text(encoding="utf-8"))
        res = fn(doc)
        STATE_FILE.write_text(json.dumps(doc), encoding="utf-8")
        return res


def config_options(rec: dict) -> list[dict]:
    models = (
        [{{"value": "grok-4", "name": "Grok 4"}}, {{"value": "grok-3-mini", "name": "Grok 3 Mini"}}]
        if is_grok
        else [{{"value": "gemini-4-neon", "name": "Gemini 4 Neon"}}]
    )
    return [
        {{"id": "model", "currentValue": rec["model"], "options": models}},
        {{
            "id": thought_key,
            "currentValue": rec["effort"],
            "options": [{{"value": "low"}}, {{"value": "medium"}}, {{"value": "high"}}],
        }},
    ]


def extract_prompt_text(params: dict) -> str:
    blocks = params.get("prompt") or []
    return "\\n".join(
        str(b.get("text") or "")
        for b in blocks
        if isinstance(b, dict) and isinstance(b.get("text"), str)
    )


def handle_prompt(req_id, sid: str, text: str) -> None:
    append_log({{"sessionId": sid, "event": "started", "text": text}})
    if "FULL_ACP_TURN" in text:
        notify_update(
            sid,
            {{
                "sessionUpdate": "agent_thought_chunk",
                "content": {{"type": "text", "text": "Analyzing ACP task"}},
            }},
        )
        notify_update(
            sid,
            {{
                "sessionUpdate": "tool_call",
                "toolCallId": "tc-diff-1",
                "kind": "edit",
                "title": "Edit src/acp_demo.rs",
                "rawInput": {{"path": "src/acp_demo.rs"}},
            }},
        )
        notify_update(
            sid,
            {{
                "sessionUpdate": "tool_call_update",
                "toolCallId": "tc-diff-1",
                "status": "in_progress",
                "rawOutput": "applying edit",
            }},
        )
        notify_update(
            sid,
            {{
                "sessionUpdate": "tool_call_update",
                "toolCallId": "tc-diff-1",
                "status": "completed",
                "content": [
                    {{
                        "type": "diff",
                        "path": "src/acp_demo.rs",
                        "oldText": "fn old() {{}}\\n",
                        "newText": "fn new() {{}}\\n",
                    }}
                ],
            }},
        )
        notify_update(
            sid,
            {{
                "sessionUpdate": "tool_call",
                "toolCallId": "tc-mcp-1",
                "title": "MCP Tool message_publish",
                "rawInput": {{"content": "ACP finished", "mentioned_member_ids": ["u1"]}},
            }},
        )
        notify_update(
            sid,
            {{
                "sessionUpdate": "tool_call_update",
                "toolCallId": "tc-mcp-1",
                "status": "completed",
                "rawOutput": json.dumps(
                    {{"requestId": "req_acp_c6", "data": {{"seq": 77, "recipientIds": ["u1"]}}}}
                ),
            }},
        )
        notify_update(
            sid,
            {{
                "sessionUpdate": "plan",
                "entries": [
                    {{"content": "Apply patch", "status": "completed"}},
                    {{"content": "Publish summary", "status": "completed"}},
                ],
            }},
        )
        notify_update(
            sid,
            {{
                "sessionUpdate": "agent_message_chunk",
                "content": {{"type": "text", "text": "ACP turn complete."}},
            }},
        )
        emit({{"jsonrpc": "2.0", "id": req_id, "result": {{"stopReason": "end_turn"}}}})
    elif "GROK_SLOW_FIRST" in text:
        notify_update(
            sid,
            {{
                "sessionUpdate": "agent_thought_chunk",
                "content": {{"type": "text", "text": "First Grok turn working"}},
            }},
        )
        time.sleep(1.4)
        notify_update(
            sid,
            {{
                "sessionUpdate": "agent_message_chunk",
                "content": {{"type": "text", "text": "First Grok reply"}},
            }},
        )
        emit({{"jsonrpc": "2.0", "id": req_id, "result": {{"stopReason": "end_turn"}}}})
    elif "GROK_SECOND_QUEUED" in text:
        notify_update(
            sid,
            {{
                "sessionUpdate": "agent_message_chunk",
                "content": {{"type": "text", "text": "Second Grok reply"}},
            }},
        )
        emit({{"jsonrpc": "2.0", "id": req_id, "result": {{"stopReason": "end_turn"}}}})
    else:
        notify_update(
            sid,
            {{
                "sessionUpdate": "agent_message_chunk",
                "content": {{"type": "text", "text": "Quick ACP ack"}},
            }},
        )
        emit({{"jsonrpc": "2.0", "id": req_id, "result": {{"stopReason": "end_turn"}}}})
    append_log({{"sessionId": sid, "event": "finished", "text": text}})


for raw in sys.stdin:
    line = raw.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {{}}
    if method == "initialize":
        emit({{"jsonrpc": "2.0", "id": req_id, "result": {{"protocolVersion": 1}}}})
    elif method == "session/new":
        def _create(doc):
            sid = str(uuid.uuid4())
            doc["sessions"][sid] = {{
                "cwd": str(params.get("cwd") or ""),
                "model": default_model,
                "effort": "high",
            }}
            return sid
        sid = update_state(_create)
        emit({{"jsonrpc": "2.0", "id": req_id, "result": {{"sessionId": sid}}}})
    elif method == "session/list":
        cwd = params.get("cwd")
        def _list(doc):
            out = []
            for sid, rec in doc["sessions"].items():
                if not cwd or not rec.get("cwd") or rec["cwd"] == cwd:
                    out.append(
                        {{
                            "sessionId": sid,
                            "title": f"Session {{sid[:6]}}",
                            "cwd": rec.get("cwd"),
                        }}
                    )
            return out
        emit({{"jsonrpc": "2.0", "id": req_id, "result": {{"sessions": update_state(_list)}}}})
    elif method == "session/resume":
        sid = str(params.get("sessionId") or "")
        def _lookup(doc):
            return dict(doc["sessions"][sid]) if sid in doc["sessions"] else None
        rec = update_state(_lookup)
        if rec is None:
            err_msg = f"Failed to read session {{sid}}; retry, or load it with session/load"
            emit(
                {{
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "error": {{
                        "code": -32000,
                        "message": err_msg,
                    }},
                }}
            )
        else:
            emit(
                {{
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": {{"configOptions": config_options(rec)}},
                }}
            )
    elif method == "session/set_config_option":
        sid = str(params.get("sessionId") or "")
        cid = params.get("configId")
        val = str(params.get("value") or "")
        def _set_opt(doc):
            rec = doc["sessions"][sid]
            if cid == "model" and val:
                rec["model"] = val
            elif cid == thought_key and val:
                rec["effort"] = val
            return dict(rec)
        rec = update_state(_set_opt)
        emit({{"jsonrpc": "2.0", "id": req_id, "result": {{"configOptions": config_options(rec)}}}})
    elif method == "session/prompt":
        sid = str(params.get("sessionId") or "")
        text = extract_prompt_text(params)
        threading.Thread(target=handle_prompt, args=(req_id, sid, text), daemon=True).start()
    elif method in ("session/close", "session/cancel"):
        if req_id is not None:
            emit({{"jsonrpc": "2.0", "id": req_id, "result": {{}}}})
    else:
        if req_id is not None:
            emit({{"jsonrpc": "2.0", "id": req_id, "result": {{}}}})
""",
    )
    return stub_path, log_file


def test_phase7_claude_activity_drawer_and_lifecycle_parity(
    core_server: LiveServer, tmp_path: Path
) -> None:
    workspace = (core_server.root / f"ws-p7-claude-{uuid4().hex[:8]}").resolve()
    projects_dir = tmp_path / "claude-projects"
    stub_claude = _write_stub_claude(tmp_path, projects_dir)

    _api_json(
        core_server,
        "PATCH",
        "/api/preferences",
        expected_status=200,
        body={"agents": {"claude": {"path": str(stub_claude)}}},
    )

    _room_id, channel_id = _create_room_and_channel(core_server, workspace, name="p7-claude")
    claude_member = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/add",
        expected_status=201,
        body={
            "name": "ClaudeDrawer",
            "session": {
                "kind": "new",
                "runtime": "claude",
                "model": "claude-sonnet-4-5",
            },
        },
    )
    member_id = str(claude_member["id"])
    session_id = str(claude_member["sessionId"])

    # 1. Full Claude turn: thinking + Edit diff + conflua MCP task_create + text_delta + result.
    msg = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/message",
        expected_status=201,
        body={
            "content": "@ClaudeDrawer FULL_CLAUDE_TURN",
            "mentionedMemberIds": [member_id],
            "publicationId": f"pub-p7-claude-full-{uuid4().hex[:8]}",
        },
    )
    _wait_until(
        lambda: _delivery_status(core_server, channel_id, str(msg["id"])) == "received",
        timeout=5.0,
        desc="Claude full turn delivery received",
    )

    def _turn1_finished() -> list[dict[str, Any]] | None:
        ready, evs = _ws_fetch_events_snapshot(core_server, channel_id, member_id)
        if ready.get("sessionId") != session_id:
            return None
        if any(e.get("type") == "turn_finished" for e in evs):
            return evs
        return None

    events: list[dict[str, Any]] = _wait_until(
        _turn1_finished,
        timeout=5.0,
        desc="Claude turn_finished recorded on WS events stream",
    )

    # Every event in turn 1 belongs to single claude-turn-1.
    turn_ids = {e.get("turnId") for e in events if e.get("turnId") is not None}
    assert turn_ids == {"claude-turn-1"}, f"unexpected turnIds: {turn_ids}, events={events}"
    assert events[0]["type"] == "turn_started"
    assert events[-1]["type"] == "turn_finished"
    assert events[-1]["status"] == "completed"

    # Reasoning delta + completed present.
    assert any(
        e.get("type") == "reasoning_delta" and "Inspecting repo state" in str(e.get("delta", ""))
        for e in events
    )
    assert any(e.get("type") == "reasoning_completed" for e in events)

    # Balanced step_started / step_finished for Edit + mcp__conflua__task_create.
    started_ids = [e["itemId"] for e in events if e.get("type") == "step_started"]
    finished_ids = [e["itemId"] for e in events if e.get("type") == "step_finished"]
    assert started_ids == ["tu_edit_1", "tu_mcp_1"]
    assert finished_ids == ["tu_edit_1", "tu_mcp_1"]

    edit_done = next(
        e for e in events if e.get("type") == "step_finished" and e.get("itemId") == "tu_edit_1"
    )
    assert edit_done["kind"] == "file_change"
    assert edit_done["status"] == "completed"
    files = edit_done.get("files") or []
    assert len(files) == 1
    assert files[0]["path"] == "src/demo.py"
    diff_text = str(files[0].get("diff") or "")
    assert "-count = 1" in diff_text and "+count = 2" in diff_text, diff_text

    mcp_done = next(
        e for e in events if e.get("type") == "step_finished" and e.get("itemId") == "tu_mcp_1"
    )
    assert mcp_done["kind"] == "mcp"
    summary = mcp_done.get("confluaSummary")
    assert isinstance(summary, dict), mcp_done
    assert summary["tool"] == "task_create"
    assert summary["actionKey"] == "task_create"
    assert summary["fields"]["taskSeq"] == 42
    assert summary["fields"]["title"] == "Verify drawer"

    assert any(
        e.get("type") == "assistant_delta"
        and "Updated demo.py and created task #42." in str(e.get("delta", ""))
        for e in events
    )
    assert any(e.get("type") == "assistant_completed" for e in events)

    # 2. ANSI history replay over WS ?format=ansi.
    ansi_ready, ansi_bytes = _ws_fetch_ansi_snapshot(core_server, channel_id, member_id)
    assert ansi_ready["hasHistory"] is True
    ansi_text = ansi_bytes.decode("utf-8", errors="replace")
    assert "Inspecting repo state" in ansi_text
    assert "src/demo.py" in ansi_text
    assert "Updated demo.py and created task #42." in ansi_text
    assert "completed" in ansi_text

    # 3. Lifecycle APIs: GET/PATCH model, GET mcp, close-session -> offline, resume -> available.
    catalog = _api_json(
        core_server,
        "GET",
        f"/api/channel/{channel_id}/member/{member_id}/model",
        expected_status=200,
    )
    assert catalog["currentModel"] == "claude-sonnet-4-5"
    model_ids = [m["model"] for m in catalog["models"]]
    assert "claude-sonnet-4-5" in model_ids and "claude-opus-4-6" in model_ids

    updated_catalog = _api_json(
        core_server,
        "PATCH",
        f"/api/channel/{channel_id}/member/{member_id}/model",
        expected_status=200,
        body={
            "sessionId": session_id,
            "model": "claude-opus-4-6",
            "reasoningEffort": "high",
        },
    )
    assert updated_catalog["currentModel"] == "claude-opus-4-6"
    assert updated_catalog["currentReasoningEffort"] == "high"

    mcp_catalog = _api_json(
        core_server,
        "GET",
        f"/api/channel/{channel_id}/member/{member_id}/mcp",
        expected_status=200,
    )
    github_server = next(
        (s for s in mcp_catalog.get("servers", []) if s.get("name") == "github"), None
    )
    assert github_server is not None, mcp_catalog
    assert github_server["status"] == "ready"
    assert any(t.get("name") == "list_issues" for t in github_server.get("tools", []))

    closed = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/{member_id}/close-session",
        expected_status=200,
    )
    assert closed["presence"] == "offline"
    assert _member_presence(core_server, channel_id, member_id) == "offline"

    resumed = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/{member_id}/resume",
        expected_status=200,
    )
    assert resumed["presence"] == "available"
    assert _member_presence(core_server, channel_id, member_id) == "available"

    # 4. Mid-turn subprocess crash: presence transitions offline and (on Rust) converges to failed.
    crash_msg = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/message",
        expected_status=201,
        body={
            "content": "@ClaudeDrawer CRASH_CLAUDE_TURN",
            "mentionedMemberIds": [member_id],
            "publicationId": f"pub-p7-claude-crash-{uuid4().hex[:8]}",
        },
    )
    _wait_until(
        lambda: _delivery_status(core_server, channel_id, str(crash_msg["id"])) == "received",
        timeout=5.0,
        desc="Claude crash turn delivery accepted",
    )
    _wait_until(
        lambda: _member_presence(core_server, channel_id, member_id) == "offline",
        timeout=5.0,
        desc="Claude presence becomes offline after mid-turn crash",
    )

    if _is_rust_target():

        def _turn2_failed() -> list[dict[str, Any]] | None:
            _r, evs = _ws_fetch_events_snapshot(core_server, channel_id, member_id)
            turn2 = [e for e in evs if e.get("turnId") == "claude-turn-2"]
            if any(e.get("type") == "turn_finished" for e in turn2):
                return turn2
            return None

        turn2_events: list[dict[str, Any]] = _wait_until(
            _turn2_failed,
            timeout=5.0,
            desc="Claude crash turn claude-turn-2 converges to turn_finished(failed)",
        )
        assert turn2_events[0]["type"] == "turn_started"
        assert turn2_events[-1]["type"] == "turn_finished"
        assert turn2_events[-1]["status"] == "failed"
        assert any(
            e.get("type") == "step_finished"
            and e.get("itemId") == "tu_crash_1"
            and e.get("status") == "failed"
            for e in turn2_events
        )


def test_phase7_acp_antigravity_and_grok_activity_drawer_parity(
    core_server: LiveServer, tmp_path: Path
) -> None:
    workspace = (core_server.root / f"ws-p7-acp-{uuid4().hex[:8]}").resolve()
    stub_acp, prompt_log = _write_stub_acp_drawer(tmp_path)

    _api_json(
        core_server,
        "PATCH",
        "/api/preferences",
        expected_status=200,
        body={
            "agents": {
                "antigravity": {"path": str(stub_acp)},
                "grok": {"path": str(stub_acp)},
            }
        },
    )

    _room_id, channel_id = _create_room_and_channel(core_server, workspace, name="p7-acp")
    agy_member = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/add",
        expected_status=201,
        body={
            "name": "AgyDrawer",
            "session": {
                "kind": "new",
                "runtime": "antigravity",
                "model": "gemini-4-neon",
                "reasoningEffort": "low",
            },
        },
    )
    grok_member = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/add",
        expected_status=201,
        body={
            "name": "GrokDrawer",
            "session": {
                "kind": "new",
                "runtime": "grok",
                "model": "grok-4",
            },
        },
    )
    agy_id = str(agy_member["id"])
    grok_id = str(grok_member["id"])

    # 1. Antigravity full activity drawer turn.
    agy_msg = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/message",
        expected_status=201,
        body={
            "content": "@AgyDrawer FULL_ACP_TURN",
            "mentionedMemberIds": [agy_id],
            "publicationId": f"pub-p7-agy-full-{uuid4().hex[:8]}",
        },
    )
    _wait_until(
        lambda: _delivery_status(core_server, channel_id, str(agy_msg["id"])) == "received",
        timeout=5.0,
        desc="Antigravity full turn delivery received",
    )

    def _agy_finished() -> list[dict[str, Any]] | None:
        _r, evs = _ws_fetch_events_snapshot(core_server, channel_id, agy_id)
        if any(e.get("type") == "turn_finished" for e in evs):
            return evs
        return None

    agy_events: list[dict[str, Any]] = _wait_until(
        _agy_finished,
        timeout=5.0,
        desc="Antigravity turn_finished recorded on WS events stream",
    )

    # Single acp-turn-1 across all events (never an implicit "session/update" turn).
    agy_turn_ids = {e.get("turnId") for e in agy_events if e.get("turnId") is not None}
    assert agy_turn_ids == {"acp-turn-1"}, f"unexpected ACP turnIds: {agy_turn_ids}"
    assert "session/update" not in agy_turn_ids
    assert agy_events[0]["type"] == "turn_started"
    assert agy_events[-1]["type"] == "turn_finished"
    assert agy_events[-1]["status"] == "completed"

    assert any(
        e.get("type") == "reasoning_delta" and "Analyzing ACP task" in str(e.get("delta", ""))
        for e in agy_events
    )
    assert any(e.get("type") == "reasoning_completed" for e in agy_events)

    step_starts = [e["itemId"] for e in agy_events if e.get("type") == "step_started"]
    step_finishes = [e["itemId"] for e in agy_events if e.get("type") == "step_finished"]
    assert step_starts == ["tc-diff-1", "tc-mcp-1"]
    assert step_finishes == ["tc-diff-1", "tc-mcp-1"]

    diff_done = next(
        e for e in agy_events if e.get("type") == "step_finished" and e.get("itemId") == "tc-diff-1"
    )
    assert diff_done["kind"] == "file_change"
    diff_files = diff_done.get("files") or []
    assert len(diff_files) == 1
    assert diff_files[0]["path"] == "src/acp_demo.rs"
    assert "-fn old() {}" in str(diff_files[0].get("diff") or "")
    assert "+fn new() {}" in str(diff_files[0].get("diff") or "")

    mcp_done = next(
        e for e in agy_events if e.get("type") == "step_finished" and e.get("itemId") == "tc-mcp-1"
    )
    assert mcp_done["kind"] == "mcp"
    acp_summary = mcp_done.get("confluaSummary")
    assert isinstance(acp_summary, dict), mcp_done
    assert acp_summary["actionKey"] == "message_publish"
    assert acp_summary["fields"]["seq"] == 77
    assert acp_summary["fields"]["recipientCount"] == 1

    plan_ev = next(e for e in agy_events if e.get("type") == "plan_updated")
    assert len(plan_ev["entries"]) == 2
    assert plan_ev["entries"][0]["text"] == "Apply patch"
    assert plan_ev["entries"][0]["status"] == "completed"

    assert any(
        e.get("type") == "assistant_delta" and "ACP turn complete." in str(e.get("delta", ""))
        for e in agy_events
    )
    assert any(e.get("type") == "assistant_completed" for e in agy_events)

    ansi_ready, ansi_bytes = _ws_fetch_ansi_snapshot(core_server, channel_id, agy_id)
    assert ansi_ready["hasHistory"] is True
    ansi_text = ansi_bytes.decode("utf-8", errors="replace")
    assert "Analyzing ACP task" in ansi_text
    assert "src/acp_demo.rs" in ansi_text
    assert "ACP turn complete." in ansi_text

    # 2. Grok busy DeliveryDeferred retry: second message retries cleanly without drawer pollution.
    grok_msg1 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/message",
        expected_status=201,
        body={
            "content": "@GrokDrawer GROK_SLOW_FIRST",
            "mentionedMemberIds": [grok_id],
            "publicationId": f"pub-p7-grok-1-{uuid4().hex[:8]}",
        },
    )
    _wait_until(
        lambda: _delivery_status(core_server, channel_id, str(grok_msg1["id"])) == "received",
        timeout=5.0,
        desc="Grok first slow turn received",
    )
    _wait_until(
        lambda: _member_presence(core_server, channel_id, grok_id) == "busy",
        timeout=3.0,
        desc="Grok presence becomes busy during GROK_SLOW_FIRST",
    )

    grok_msg2 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/message",
        expected_status=201,
        body={
            "content": "@GrokDrawer GROK_SECOND_QUEUED",
            "mentionedMemberIds": [grok_id],
            "publicationId": f"pub-p7-grok-2-{uuid4().hex[:8]}",
        },
    )

    # Second message is deferred while Grok is busy, then retried and received once turn 1 ends.
    _wait_until(
        lambda: _delivery_status(core_server, channel_id, str(grok_msg2["id"])) == "received",
        timeout=12.0,
        desc="Grok deferred second message retried and received after turn 1 completes",
    )
    _wait_until(
        lambda: _member_presence(core_server, channel_id, grok_id) == "available",
        timeout=5.0,
        desc="Grok returns to available after both turns complete",
    )

    def _grok_two_turns_finished() -> list[dict[str, Any]] | None:
        _r, evs = _ws_fetch_events_snapshot(core_server, channel_id, grok_id)
        finished = [e for e in evs if e.get("type") == "turn_finished"]
        if len(finished) >= 2:
            return evs
        return None

    grok_events: list[dict[str, Any]] = _wait_until(
        _grok_two_turns_finished,
        timeout=5.0,
        desc="Grok records both completed turns on WS events stream",
    )

    started_turns = [e["turnId"] for e in grok_events if e.get("type") == "turn_started"]
    finished_turns = [e["turnId"] for e in grok_events if e.get("type") == "turn_finished"]
    # Deferred retry must NOT create spurious turn_started / turn_finished entries.
    assert started_turns == ["acp-turn-1", "acp-turn-2"], started_turns
    assert finished_turns == ["acp-turn-1", "acp-turn-2"], finished_turns
    assert all(
        e.get("status") == "completed" for e in grok_events if e.get("type") == "turn_finished"
    )
    assert any(
        e.get("type") == "assistant_delta" and "First Grok reply" in str(e.get("delta", ""))
        for e in grok_events
    )
    assert any(
        e.get("type") == "assistant_delta" and "Second Grok reply" in str(e.get("delta", ""))
        for e in grok_events
    )

    # Confirm both prompts genuinely executed in sequence in the stub log.
    log_entries = [
        json.loads(line)
        for line in prompt_log.read_text(encoding="utf-8").splitlines()
        if line.strip()
    ]
    grok_finished_texts = [
        str(entry["text"]) for entry in log_entries if entry.get("event") == "finished"
    ]
    assert any("GROK_SLOW_FIRST" in t for t in grok_finished_texts)
    assert any("GROK_SECOND_QUEUED" in t for t in grok_finished_texts)
