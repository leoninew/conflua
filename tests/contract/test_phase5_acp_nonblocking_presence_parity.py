from __future__ import annotations

import json
import time
import urllib.error
import urllib.request
from collections.abc import Mapping
from pathlib import Path
from typing import Any
from uuid import uuid4

from contract.conftest import LiveServer, write_python_cli_stub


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


def _write_slow_stub_antigravity(root: Path) -> tuple[Path, Path]:
    """Create a local stub Antigravity ACP CLI supporting slow/cancellable prompts and isolation."""
    state_file = root / "stub_agy_sessions.json"
    state_file.write_text(json.dumps({"sessions": []}), encoding="utf-8")
    log_file = root / "stub_agy_prompts.jsonl"
    stub_path = write_python_cli_stub(
        root / "stub-agy-phase5",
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
LOG_FILE = Path({str(log_file)!r})
LOCK_FILE = STATE_FILE.with_suffix(".lock")

if "--version" in sys.argv:
    print("antigravity-cli 0.99.0")
    raise SystemExit(0)
if "models" in sys.argv and "acp" not in sys.argv:
    print("gemini-4-neon  Gemini 4 Neon")
    raise SystemExit(0)

out_lock = threading.Lock()
cancel_lock = threading.Lock()
active_cancels: dict[str, list[threading.Event]] = {{}}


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


def emit(obj: dict) -> None:
    with out_lock:
        sys.stdout.write(json.dumps(obj) + "\\n")
        sys.stdout.flush()


def append_log(entry: dict) -> None:
    with file_lock(LOCK_FILE):
        with LOG_FILE.open("a", encoding="utf-8") as fh:
            fh.write(json.dumps(entry) + "\\n")


def load_sessions() -> list[dict]:
    with file_lock(LOCK_FILE):
        return list(json.loads(STATE_FILE.read_text(encoding="utf-8")).get("sessions", []))


def add_session(cwd: str) -> dict:
    with file_lock(LOCK_FILE):
        doc = json.loads(STATE_FILE.read_text(encoding="utf-8"))
        sid = str(uuid.uuid4())
        rec = {{"sessionId": sid, "title": f"Agy {{sid[:6]}}", "cwd": cwd}}
        doc.setdefault("sessions", []).append(rec)
        STATE_FILE.write_text(json.dumps(doc), encoding="utf-8")
        return rec


def config_options(model: str = "gemini-4-neon", effort: str = "medium") -> list[dict]:
    return [
        {{
            "id": "model",
            "currentValue": model,
            "options": [
                {{"value": "gemini-4-neon", "name": "Gemini 4 Neon"}},
                {{"value": "gemini-4-carbon", "name": "Gemini 4 Carbon"}},
            ],
        }},
        {{
            "id": "thought_level",
            "currentValue": effort,
            "options": [{{"value": "low"}}, {{"value": "medium"}}, {{"value": "high"}}],
        }},
    ]


def extract_prompt_text(params: dict) -> str:
    blocks = params.get("prompt") or []
    parts = []
    for item in blocks:
        if isinstance(item, dict) and isinstance(item.get("text"), str):
            parts.append(item["text"])
    return "\\n".join(parts)


def run_prompt_worker(req_id, session_id: str, text: str) -> None:
    cancel_ev = threading.Event()
    with cancel_lock:
        active_cancels.setdefault(session_id, []).append(cancel_ev)
    append_log({{"sessionId": session_id, "event": "started", "text": text}})
    try:
        if "SLOW_CANCEL" in text:
            cancelled = cancel_ev.wait(timeout=15.0)
            reason = "cancelled" if cancelled else "end_turn"
        elif "SLOW_NATURAL" in text:
            cancelled = cancel_ev.wait(timeout=2.5)
            reason = "cancelled" if cancelled else "end_turn"
        else:
            cancelled = cancel_ev.wait(timeout=0.15)
            reason = "cancelled" if cancelled else "end_turn"
        append_log({{"sessionId": session_id, "event": reason, "text": text}})
        emit({{"jsonrpc": "2.0", "id": req_id, "result": {{"stopReason": reason}}}})
    finally:
        with cancel_lock:
            lst = active_cancels.get(session_id)
            if lst and cancel_ev in lst:
                lst.remove(cancel_ev)


cur_model = "gemini-4-neon"
cur_effort = "medium"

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
        rec = add_session(str(params.get("cwd") or ""))
        emit({{"jsonrpc": "2.0", "id": req_id, "result": {{"sessionId": rec["sessionId"]}}}})
    elif method == "session/list":
        cwd = params.get("cwd")
        items = load_sessions()
        if cwd:
            items = [item for item in items if not item.get("cwd") or item["cwd"] == cwd]
        emit({{"jsonrpc": "2.0", "id": req_id, "result": {{"sessions": items}}}})
    elif method == "session/resume":
        emit(
            {{
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {{"configOptions": config_options(cur_model, cur_effort)}},
            }}
        )
    elif method == "session/set_config_option":
        cid = params.get("configId")
        val = str(params.get("value") or "")
        if cid == "model" and val:
            cur_model = val
        elif cid == "thought_level" and val:
            cur_effort = val
        emit(
            {{
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {{"configOptions": config_options(cur_model, cur_effort)}},
            }}
        )
    elif method == "session/set_model":
        val = str(params.get("modelId") or "")
        if val:
            cur_model = val
        emit({{"jsonrpc": "2.0", "id": req_id, "result": {{}}}})
    elif method == "session/prompt":
        sid = str(params.get("sessionId") or "")
        text = extract_prompt_text(params)
        t = threading.Thread(target=run_prompt_worker, args=(req_id, sid, text), daemon=True)
        t.start()
    elif method == "session/cancel":
        sid = str(params.get("sessionId") or "")
        with cancel_lock:
            for ev in list(active_cancels.get(sid, [])):
                ev.set()
        if req_id is not None:
            emit({{"jsonrpc": "2.0", "id": req_id, "result": {{}}}})
    elif method == "session/close":
        if req_id is not None:
            emit({{"jsonrpc": "2.0", "id": req_id, "result": {{}}}})
    else:
        if req_id is not None:
            emit({{"jsonrpc": "2.0", "id": req_id, "result": {{}}}})
""",
    )
    return stub_path, log_file


def _member_presence(server: LiveServer, channel_id: str, member_id: str) -> str:
    tree = _api_json(server, "GET", f"/api/channel/{channel_id}/member/tree", expected_status=200)
    member = next(m for m in tree["members"] if m["id"] == member_id)
    return str(member["presence"])


def _delivery_status(server: LiveServer, channel_id: str, message_id: str) -> str:
    msg = _api_json(
        server, "GET", f"/api/channel/{channel_id}/message/{message_id}", expected_status=200
    )
    return str(msg["deliveries"][0]["status"])


def test_phase5_acp_nonblocking_cancel_presence_and_multi_session_isolation_parity(
    core_server: LiveServer, tmp_path: Path
) -> None:
    workspace = (core_server.root / f"ws-p5-acp-{uuid4().hex[:8]}").resolve()
    workspace.mkdir(parents=True, exist_ok=True)
    stub_agy, _log_file = _write_slow_stub_antigravity(tmp_path)

    _api_json(
        core_server,
        "PATCH",
        "/api/preferences",
        expected_status=200,
        body={"agents": {"antigravity": {"path": str(stub_agy)}}},
    )

    room = _api_json(
        core_server,
        "POST",
        "/api/room",
        expected_status=201,
        body={"name": f"p5-acp-{uuid4().hex[:6]}", "workspacePath": str(workspace)},
    )
    room_id = str(room["id"])
    issued = _api_json(
        core_server,
        "POST",
        f"/api/room/{room_id}/channel/issue-id",
        expected_status=200,
    )
    ch = _api_json(
        core_server,
        "POST",
        f"/api/room/{room_id}/channel",
        expected_status=201,
        body={
            "channelId": issued["channelId"],
            "name": "acp-nonblocking",
            "description": "",
            "useWorktree": False,
        },
    )
    channel_id = str(ch["id"])
    # Add two Antigravity members in the same channel
    agy_a = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/add",
        expected_status=201,
        body={
            "name": "AgyA",
            "session": {
                "kind": "new",
                "runtime": "antigravity",
                "model": "gemini-4-neon",
            },
        },
    )
    agy_b = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/add",
        expected_status=201,
        body={
            "name": "AgyB",
            "session": {
                "kind": "new",
                "runtime": "antigravity",
                "model": "gemini-4-neon",
            },
        },
    )
    agy_a_id = str(agy_a["id"])
    agy_b_id = str(agy_b["id"])
    assert agy_a["sessionId"] != agy_b["sessionId"]

    # 1 & 2 & 3: Slow cancellable prompt -> non-blocking received (< 2s), busy, then cancel -> idle
    t0 = time.monotonic()
    msg1 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/message",
        expected_status=201,
        body={
            "content": "@AgyA SLOW_CANCEL please hold",
            "mentionedMemberIds": [agy_a_id],
            "publicationId": f"pub-p5-cancel-{uuid4().hex[:8]}",
        },
    )
    msg1_id = str(msg1["id"])
    _wait_until(
        lambda: _delivery_status(core_server, channel_id, msg1_id) == "received",
        timeout=2.0,
        desc="msg1 non-blocking delivery received within 2s",
    )
    elapsed_cancel_delivery = time.monotonic() - t0
    assert elapsed_cancel_delivery < 2.0, f"delivery took too long: {elapsed_cancel_delivery:.2f}s"

    _wait_until(
        lambda: _member_presence(core_server, channel_id, agy_a_id) == "busy",
        timeout=3.0,
        desc="AgyA presence becomes busy while SLOW_CANCEL prompt runs",
    )

    interrupt_res = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/{agy_a_id}/interrupt",
        expected_status=200,
    )
    assert interrupt_res["status"] == "interrupted", interrupt_res

    _wait_until(
        lambda: _member_presence(core_server, channel_id, agy_a_id) == "available",
        timeout=3.0,
        desc="AgyA presence returns to available after session/cancel",
    )

    # 4: Normal slow prompt (2.5s) -> received < 2s, busy while running, auto-available on finish
    t1 = time.monotonic()
    msg2 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/message",
        expected_status=201,
        body={
            "content": "@AgyA SLOW_NATURAL complete naturally",
            "mentionedMemberIds": [agy_a_id],
            "publicationId": f"pub-p5-natural-{uuid4().hex[:8]}",
        },
    )
    msg2_id = str(msg2["id"])
    _wait_until(
        lambda: _delivery_status(core_server, channel_id, msg2_id) == "received",
        timeout=2.0,
        desc="msg2 non-blocking delivery received within 2s",
    )
    elapsed_natural_delivery = time.monotonic() - t1
    assert elapsed_natural_delivery < 2.0, (
        f"delivery took too long: {elapsed_natural_delivery:.2f}s"
    )

    _wait_until(
        lambda: _member_presence(core_server, channel_id, agy_a_id) == "busy",
        timeout=2.0,
        desc="AgyA presence becomes busy while SLOW_NATURAL prompt runs",
    )
    _wait_until(
        lambda: _member_presence(core_server, channel_id, agy_a_id) == "available",
        timeout=6.0,
        desc="AgyA presence automatically returns to available after 2.5s prompt completes",
    )

    # 5: Multi-session isolation — closing AgyA does not affect AgyB receiving deliveries
    closed_a = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/{agy_a_id}/close-session",
        expected_status=200,
    )
    assert closed_a["presence"] == "offline"

    msg3 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/message",
        expected_status=201,
        body={
            "content": "@AgyB FAST_CHECK still alive",
            "mentionedMemberIds": [agy_b_id],
            "publicationId": f"pub-p5-iso-{uuid4().hex[:8]}",
        },
    )
    msg3_id = str(msg3["id"])
    _wait_until(
        lambda: _delivery_status(core_server, channel_id, msg3_id) == "received",
        timeout=3.0,
        desc="AgyB receives delivery after AgyA session closed",
    )
    _wait_until(
        lambda: _member_presence(core_server, channel_id, agy_b_id) == "available",
        timeout=3.0,
        desc="AgyB returns to available after fast prompt",
    )
    assert _member_presence(core_server, channel_id, agy_a_id) == "offline"
