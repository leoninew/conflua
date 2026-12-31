from __future__ import annotations

import base64
import contextlib
import json
import os
import shlex
import sqlite3
import subprocess
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from datetime import UTC, datetime, timedelta
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any
from uuid import uuid4

from contract.conftest import (
    DESKTOP_TOKEN_HEADER,
    LiveServer,
    _prepare_isolated_dirs,
    default_python_cli_command,
    http_request,
    read_json_line,
    terminate_process,
)

_PNG_1X1 = base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="
)
_INTERRUPTED_ERROR = "提交中断，发送结果未知；不会自动重发"


def _server_command() -> tuple[str, ...]:
    raw = os.environ.get("CONFLUA_CONTRACT_SERVER_CMD", "").strip()
    if raw:
        command = tuple(shlex.split(raw))
        if not command:
            raise RuntimeError("CONFLUA_CONTRACT_SERVER_CMD must not be empty")
        return command
    return (
        *default_python_cli_command(),
        "desktop-host",
        "--shell",
        "tauri",
        "--parent-pid",
        str(os.getpid()),
    )


def _api_request(
    base_url: str,
    method: str,
    path: str,
    *,
    body: dict[str, object] | None = None,
    raw_body: bytes | None = None,
    headers: dict[str, str] | None = None,
    timeout: float = 15.0,
) -> tuple[int, dict[str, str], bytes]:
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    req_headers = dict(headers or {})
    data: bytes | None = raw_body
    if body is not None:
        data = json.dumps(body).encode("utf-8")
        req_headers.setdefault("Content-Type", "application/json")
    request = urllib.request.Request(
        f"{base_url}{path}",
        data=data,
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
) -> Any:
    status, _hdrs, raw = _api_request(server.url, method, path, body=body)
    assert status == expected_status, (
        f"{method} {path}: expected {expected_status}, got {status}, body={raw!r}"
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


def _create_room_and_channel(
    server: LiveServer,
    workspace: Path,
    *,
    channel_name: str = "dev",
) -> tuple[str, str, str]:
    workspace.mkdir(parents=True, exist_ok=True)
    room = _api_json(
        server,
        "POST",
        "/api/room",
        expected_status=201,
        body={"name": f"room-{uuid4().hex[:6]}", "workspacePath": str(workspace)},
    )
    room_id = str(room["id"])
    issued = _api_json(
        server,
        "POST",
        f"/api/room/{room_id}/channel/issue-id",
        expected_status=200,
    )
    channel_id = str(issued["channelId"])
    _api_json(
        server,
        "POST",
        f"/api/room/{room_id}/channel",
        expected_status=201,
        body={
            "channelId": channel_id,
            "name": channel_name,
            "description": "phase2 contract channel",
            "useWorktree": False,
        },
    )
    tree = _api_json(
        server,
        "GET",
        f"/api/channel/{channel_id}/member/tree",
        expected_status=200,
    )
    human = next(item for item in tree["members"] if item["kind"] == "human")
    return room_id, channel_id, str(human["id"])


def _start_isolated_instance(
    root: Path, env: dict[str, str]
) -> tuple[subprocess.Popen[str], str, str]:
    process = subprocess.Popen(
        list(_server_command()),
        env=env,
        cwd=root,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf-8",
        bufsize=1,
    )
    ready = read_json_line(process, timeout=30.0, label="isolated instance ready")
    assert ready.get("event") == "ready", f"failed to reach ready: {ready!r}"
    return process, str(ready["url"]), str(ready.get("desktopToken") or "")


def _stop_isolated_instance(process: subprocess.Popen[str], url: str, token: str) -> None:
    try:
        if token:
            with contextlib.suppress(urllib.error.URLError, TimeoutError, OSError):
                http_request(
                    f"{url}/local/desktop/shutdown",
                    method="POST",
                    headers={
                        DESKTOP_TOKEN_HEADER: token,
                        "Content-Type": "application/json",
                    },
                    body=b'{"notifyOffline":false}',
                    timeout=10.0,
                )
            with contextlib.suppress(TimeoutError, AssertionError, json.JSONDecodeError):
                read_json_line(process, timeout=15.0, label="isolated instance stopped")
        with contextlib.suppress(subprocess.TimeoutExpired):
            process.wait(timeout=15.0)
    finally:
        terminate_process(process)


def test_startup_submitting_delivery_recovery(tmp_path: Path) -> None:
    root = tmp_path / "recover-instance"
    root.mkdir(parents=True, exist_ok=True)
    _home, user_root, _static_dir, env = _prepare_isolated_dirs(root)
    db_path = user_root / "data" / "conflua.db"

    # 1. Start server, create room/channel/agent/message, then stop cleanly
    proc1, url1, token1 = _start_isolated_instance(root, env)
    try:
        server1 = LiveServer(
            url=url1,
            root=root,
            user_root=user_root,
            db_path=db_path,
            desktop_token=token1,
            base_env=env,
        )
        ws = root / "ws"
        room_id, channel_id, human_id = _create_room_and_channel(server1, ws, channel_name="rec")
        agent = _api_json(
            server1,
            "POST",
            f"/api/channel/{channel_id}/member",
            expected_status=201,
            body={"name": "worker"},
        )
        agent_id = str(agent["id"])
        session_id = str(uuid4())
        server1.bind_test_session(
            room_id=room_id,
            channel_id=channel_id,
            member_id=agent_id,
            session_id=session_id,
        )
        msg = _api_json(
            server1,
            "POST",
            f"/api/channel/{channel_id}/member/{human_id}/message",
            expected_status=201,
            body={
                "publicationId": f"rec-pub-{uuid4().hex[:8]}",
                "content": "please recover",
                "mentionedMemberIds": [agent_id],
            },
        )
        msg_id = str(msg["id"])
        delivery_id = str(msg["deliveries"][0]["id"])
    finally:
        _stop_isolated_instance(proc1, url1, token1)

    # 2. Force the delivery row to status='submitting' (simulating mid-submit crash)
    with sqlite3.connect(db_path) as conn:
        cursor = conn.execute(
            """
            UPDATE deliveries
            SET status = 'submitting', error = NULL
            WHERE room_id = ? AND channel_id = ? AND id = ?
            """,
            (room_id, channel_id, delivery_id),
        )
        assert cursor.rowcount == 1
        conn.commit()

    # 3. Restart server against the same DB -> recovery transitions submitting -> unknown
    proc2, url2, token2 = _start_isolated_instance(root, env)
    try:
        deadline = time.monotonic() + 8.0
        recovered_delivery: dict[str, Any] | None = None
        while time.monotonic() < deadline:
            status, _hdrs, raw = _api_request(
                url2, "GET", f"/api/channel/{channel_id}/message/{msg_id}"
            )
            assert status == 200
            loaded = json.loads(raw.decode("utf-8"))
            cand = next(
                (d for d in loaded.get("deliveries", []) if d["id"] == delivery_id),
                None,
            )
            if cand is not None and cand["status"] == "unknown":
                recovered_delivery = cand
                break
            time.sleep(0.1)

        assert recovered_delivery is not None, "submitting delivery was not recovered to unknown"
        assert recovered_delivery["status"] == "unknown"
        assert recovered_delivery["error"] == _INTERRUPTED_ERROR

        ev_status, _hdrs, ev_raw = _api_request(
            url2, "GET", f"/api/channel/{channel_id}/event?after_event_id=0&limit=200"
        )
        assert ev_status == 200
        events = json.loads(ev_raw.decode("utf-8"))["events"]
        assert any(
            ev["kind"] == "delivery"
            and ev["entityId"] == delivery_id
            and ev.get("messageId") == msg_id
            for ev in events
        )
    finally:
        _stop_isolated_instance(proc2, url2, token2)


def test_filesystem_directories_browser_contract(core_server: LiveServer) -> None:
    browse_root = core_server.root / f"browse-{uuid4().hex[:8]}"
    (browse_root / "Beta").mkdir(parents=True, exist_ok=True)
    (browse_root / "alpha").mkdir(parents=True, exist_ok=True)
    (browse_root / ".secret").mkdir(parents=True, exist_ok=True)
    (browse_root / "notes.txt").write_text("file\n", encoding="utf-8")

    # Default home listing returns exact camelCase schema
    home_listing = _api_json(core_server, "GET", "/api/filesystem/directories", expected_status=200)
    assert set(home_listing.keys()) == {
        "currentPath",
        "rawCurrentPath",
        "parentPath",
        "homePath",
        "roots",
        "entries",
        "truncated",
        "fallbackFrom",
    }
    assert home_listing["currentPath"] == home_listing["homePath"]
    assert home_listing["fallbackFrom"] is None
    assert isinstance(home_listing["roots"], list) and home_listing["roots"]

    # Tilde expansion
    tilde_listing = _api_json(
        core_server,
        "GET",
        "/api/filesystem/directories?path=~",
        expected_status=200,
    )
    assert tilde_listing["currentPath"] == home_listing["homePath"]
    assert tilde_listing["fallbackFrom"] is None

    # Browse temp dir: excludes hidden & plain files, sorted casefold then name
    q = urllib.parse.urlencode({"path": str(browse_root)})
    listing = _api_json(
        core_server,
        "GET",
        f"/api/filesystem/directories?{q}",
        expected_status=200,
    )
    assert [e["name"] for e in listing["entries"]] == ["alpha", "Beta"]
    assert listing["truncated"] is False
    assert listing["fallbackFrom"] is None

    # Outer quotes stripped cleanly
    quoted_q = urllib.parse.urlencode({"path": f'"{browse_root}"'})
    quoted_listing = _api_json(
        core_server,
        "GET",
        f"/api/filesystem/directories?{quoted_q}",
        expected_status=200,
    )
    assert quoted_listing["currentPath"] == listing["currentPath"]
    assert quoted_listing["fallbackFrom"] is None

    # include_hidden=true & limit=2 truncates
    hidden_q = urllib.parse.urlencode(
        {"path": str(browse_root), "include_hidden": "true", "limit": "2"}
    )
    hidden_listing = _api_json(
        core_server,
        "GET",
        f"/api/filesystem/directories?{hidden_q}",
        expected_status=200,
    )
    assert hidden_listing["truncated"] is True
    assert len(hidden_listing["entries"]) == 2
    assert hidden_listing["entries"][0]["name"] == ".secret"
    assert hidden_listing["entries"][0]["hidden"] is True

    # Missing child path falls back to nearest existing parent with fallbackFrom set
    missing_path = browse_root / "no-such-dir" / "nested"
    missing_q = urllib.parse.urlencode({"path": str(missing_path)})
    fallback_listing = _api_json(
        core_server,
        "GET",
        f"/api/filesystem/directories?{missing_q}",
        expected_status=200,
    )
    assert fallback_listing["currentPath"] == listing["currentPath"]
    assert fallback_listing["fallbackFrom"] is not None

    # Plain file path falls back to parent directory with fallbackFrom set
    file_q = urllib.parse.urlencode({"path": str(browse_root / "notes.txt")})
    file_fallback = _api_json(
        core_server,
        "GET",
        f"/api/filesystem/directories?{file_q}",
        expected_status=200,
    )
    assert file_fallback["currentPath"] == listing["currentPath"]
    assert file_fallback["fallbackFrom"] is not None

    # UNC paths rejected with 422 directory_path_unsupported
    unc_q = urllib.parse.urlencode({"path": r"\\server\share"})
    _assert_error(
        core_server,
        "GET",
        f"/api/filesystem/directories?{unc_q}",
        expected_status=422,
        expected_code="directory_path_unsupported",
    )

    # limit out of bounds -> 422 validation_error
    for bad_limit in ("0", "501"):
        _assert_error(
            core_server,
            "GET",
            f"/api/filesystem/directories?limit={bad_limit}",
            expected_status=422,
            expected_code="validation_error",
        )


def test_channel_snapshot_around_seq_and_cursor_validation(core_server: LiveServer) -> None:
    workspace = core_server.root / f"ws-around-{uuid4().hex[:8]}"
    room_id, channel_id, human_id = _create_room_and_channel(core_server, workspace)

    agent = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member",
        expected_status=201,
        body={"name": "sender"},
    )
    agent_id = str(agent["id"])
    core_server.bind_test_session(
        room_id=room_id,
        channel_id=channel_id,
        member_id=agent_id,
        session_id=str(uuid4()),
    )

    for idx in range(1, 11):
        _api_json(
            core_server,
            "POST",
            f"/api/channel/{channel_id}/member/{agent_id}/message",
            expected_status=201,
            body={
                "publicationId": f"around-{idx}-{uuid4().hex[:6]}",
                "content": f"msg-{idx}",
                "mentionedMemberIds": [human_id],
            },
        )

    # Centered window around seq 5 with limit 5 -> [3, 4, 5, 6, 7]
    mid = _api_json(
        core_server,
        "GET",
        f"/api/channel/{channel_id}/snapshot?around_seq=5&limit=5",
        expected_status=200,
    )
    assert [m["seq"] for m in mid["messages"]] == [3, 4, 5, 6, 7]
    assert mid["hasMore"] is True
    assert mid["nextBeforeSeq"] == 3
    assert mid["hasNewer"] is True
    assert mid["nextAfterSeq"] == 7

    # Near start: around_seq=1, limit=4 -> [1, 2, 3, 4]
    start = _api_json(
        core_server,
        "GET",
        f"/api/channel/{channel_id}/snapshot?around_seq=1&limit=4",
        expected_status=200,
    )
    assert [m["seq"] for m in start["messages"]] == [1, 2, 3, 4]
    assert start["hasMore"] is False
    assert start["nextBeforeSeq"] is None
    assert start["hasNewer"] is True
    assert start["nextAfterSeq"] == 4

    # Near end: around_seq=10, limit=4 -> [7, 8, 9, 10]
    end = _api_json(
        core_server,
        "GET",
        f"/api/channel/{channel_id}/snapshot?around_seq=10&limit=4",
        expected_status=200,
    )
    assert [m["seq"] for m in end["messages"]] == [7, 8, 9, 10]
    assert end["hasMore"] is True
    assert end["nextBeforeSeq"] == 7
    assert end["hasNewer"] is False
    assert end["nextAfterSeq"] is None

    # Forward after_seq window reports both hasMore and hasNewer accurately
    fwd = _api_json(
        core_server,
        "GET",
        f"/api/channel/{channel_id}/snapshot?after_seq=3&limit=3",
        expected_status=200,
    )
    assert [m["seq"] for m in fwd["messages"]] == [4, 5, 6]
    assert fwd["hasMore"] is True
    assert fwd["nextBeforeSeq"] == 4
    assert fwd["hasNewer"] is True
    assert fwd["nextAfterSeq"] == 6

    # Mutually exclusive cursors and invalid cursor bounds -> 422 validation_error
    for query in (
        "before_seq=5&around_seq=5",
        "after_seq=5&around_seq=5",
        "before_seq=5&after_seq=2",
        "around_seq=0",
    ):
        _assert_error(
            core_server,
            "GET",
            f"/api/channel/{channel_id}/snapshot?{query}",
            expected_status=422,
            expected_code="validation_error",
        )


def test_task_contract_events_clear_fields_and_archive_guards(core_server: LiveServer) -> None:
    workspace = core_server.root / f"ws-tasks-p2-{uuid4().hex[:8]}"
    _room_id, channel_id, human_id = _create_room_and_channel(core_server, workspace)

    before_act = _api_json(
        core_server, "GET", f"/api/channel/{channel_id}/activity", expected_status=200
    )
    cursor_id = int(before_act["eventId"])

    t1 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/task",
        expected_status=201,
        body={"title": "Parent task"},
    )
    t1_id = str(t1["id"])

    t2 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/task",
        expected_status=201,
        body={
            "title": "Child task",
            "parentTaskId": t1_id,
            "assigneeMemberId": human_id,
        },
    )
    t2_id = str(t2["id"])
    assert t2["parentTaskId"] == t1_id
    assert t2["assigneeMemberId"] == human_id

    # Invalid status on POST/PATCH returns 422 validation_error ("Validation error") on both ends
    bad_create = _assert_error(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/task",
        expected_status=422,
        expected_code="validation_error",
        body={"title": "Invalid status", "status": "pending"},
    )
    assert bad_create["error"] == "Validation error"

    bad_status_patch = _assert_error(
        core_server,
        "PATCH",
        f"/api/channel/{channel_id}/task/{t2_id}",
        expected_status=422,
        expected_code="validation_error",
        body={"status": "pending"},
    )
    assert bad_status_patch["error"] == "Validation error"

    # Validation rejections (422 validation_error)
    bad_patches: list[dict[str, object]] = [
        {"title": None},
        {"clearParent": True, "parentTaskId": t1_id},
        {"clearAssignee": True, "assigneeMemberId": human_id},
        {"unknownField": "nope"},
    ]
    for bad_patch in bad_patches:
        _assert_error(
            core_server,
            "PATCH",
            f"/api/channel/{channel_id}/task/{t2_id}",
            expected_status=422,
            expected_code="validation_error",
            body=bad_patch,
        )

    # Clear parent + assignee and mark done
    updated_t2 = _api_json(
        core_server,
        "PATCH",
        f"/api/channel/{channel_id}/task/{t2_id}",
        expected_status=200,
        body={"clearParent": True, "clearAssignee": True, "status": "done"},
    )
    assert updated_t2["parentTaskId"] is None
    assert updated_t2["assigneeMemberId"] is None
    assert updated_t2["status"] == "done"

    # Delete returns 204 No Content
    t3 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/task",
        expected_status=201,
        body={"title": "To delete"},
    )
    t3_id = str(t3["id"])
    del_status, _hdrs, del_raw = _api_request(
        core_server.url, "DELETE", f"/api/channel/{channel_id}/task/{t3_id}"
    )
    assert del_status == 204
    assert del_raw == b""

    # Clear returns {"clearedCount": 1}
    cleared = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/task/clear",
        expected_status=200,
    )
    assert cleared == {"clearedCount": 1}

    # Verify 'task' events emitted for create, update, delete, clear
    events_page = _api_json(
        core_server,
        "GET",
        f"/api/channel/{channel_id}/event?after_event_id={cursor_id}&limit=200",
        expected_status=200,
    )
    task_events = [ev for ev in events_page["events"] if ev["kind"] == "task"]
    entity_ids = [ev["entityId"] for ev in task_events]
    assert t1_id in entity_ids
    assert t2_id in entity_ids
    assert t3_id in entity_ids
    assert channel_id in entity_ids

    # Archive channel -> all 4 task writes return 409 channel_archived
    _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/archive",
        expected_status=200,
        body={"closeSession": False},
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/task",
        expected_status=409,
        expected_code="channel_archived",
        body={"title": "Blocked"},
    )
    _assert_error(
        core_server,
        "PATCH",
        f"/api/channel/{channel_id}/task/{t1_id}",
        expected_status=409,
        expected_code="channel_archived",
        body={"title": "Blocked edit"},
    )
    _assert_error(
        core_server,
        "DELETE",
        f"/api/channel/{channel_id}/task/{t1_id}",
        expected_status=409,
        expected_code="channel_archived",
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/task/clear",
        expected_status=409,
        expected_code="channel_archived",
    )


def test_archived_channel_image_upload_returns_409(core_server: LiveServer) -> None:
    workspace = core_server.root / f"ws-img-arch-{uuid4().hex[:8]}"
    _room_id, channel_id, _human_id = _create_room_and_channel(core_server, workspace)

    boundary = "----ConfluaPhase2ImgBoundary"
    multipart_body = (
        (
            f"--{boundary}\r\n"
            f'Content-Disposition: form-data; name="file"; filename="pixel.png"\r\n'
            f"Content-Type: image/png\r\n\r\n"
        ).encode()
        + _PNG_1X1
        + f"\r\n--{boundary}--\r\n".encode()
    )
    headers = {"Content-Type": f"multipart/form-data; boundary={boundary}"}

    # Active channel upload succeeds (201)
    ok_status, _hdrs, _raw = _api_request(
        core_server.url,
        "POST",
        f"/api/channel/{channel_id}/image",
        raw_body=multipart_body,
        headers=headers,
    )
    assert ok_status == 201

    # Archive channel -> upload must be rejected with 409 channel_archived
    _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/archive",
        expected_status=200,
        body={"closeSession": False},
    )
    arch_status, _hdrs, arch_raw = _api_request(
        core_server.url,
        "POST",
        f"/api/channel/{channel_id}/image",
        raw_body=multipart_body,
        headers=headers,
    )
    assert arch_status == 409, f"expected 409, got {arch_status}: {arch_raw!r}"
    arch_payload = json.loads(arch_raw.decode("utf-8"))
    assert arch_payload["code"] == "channel_archived"


def test_remote_peer_pairing_status_polling_endpoint(core_server: LiveServer) -> None:
    peer_device_id = f"srv_{uuid4().hex[:12]}"
    request_id = f"req_{uuid4().hex[:12]}"
    confirm_code = "482913"
    expires_at = (datetime.now(UTC) + timedelta(minutes=5)).isoformat().replace("+00:00", "Z")
    pairing_state: dict[str, str] = {"status": "pending", "claim": ""}

    class _MockLanPeerHandler(BaseHTTPRequestHandler):
        def log_message(self, format: str, *args: object) -> None:
            return

        def _send_json(self, code: int, payload: dict[str, object]) -> None:
            raw = json.dumps(payload).encode("utf-8")
            self.send_response(code)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(raw)))
            self.end_headers()
            self.wfile.write(raw)

        def do_GET(self) -> None:
            if self.path == "/lan/access":
                self._send_json(
                    200,
                    {
                        "state": "unpaired",
                        "serverDeviceId": peer_device_id,
                        "label": "Mock Peer",
                    },
                )
                return
            if self.path == f"/lan/pairing/{request_id}":
                claim = self.headers.get("X-Conflua-Pairing-Claim", "")
                if not claim or claim != pairing_state["claim"]:
                    self._send_json(403, {"code": "invalid_claim"})
                    return
                self._send_json(
                    200,
                    {
                        "requestId": request_id,
                        "confirmCode": confirm_code,
                        "status": pairing_state["status"],
                        "expiresAt": expires_at,
                        "serverDeviceId": peer_device_id,
                    },
                )
                return
            self._send_json(404, {"code": "not_found"})

        def do_POST(self) -> None:
            content_len = int(self.headers.get("Content-Length", "0"))
            if content_len > 0:
                self.rfile.read(content_len)
            if self.path == "/lan/pairing":
                pairing_state["claim"] = self.headers.get("X-Conflua-Pairing-Claim", "")
                self._send_json(
                    201,
                    {
                        "requestId": request_id,
                        "confirmCode": confirm_code,
                        "status": "pending",
                        "expiresAt": expires_at,
                        "serverDeviceId": peer_device_id,
                    },
                )
                return
            self._send_json(404, {"code": "not_found"})

    httpd = ThreadingHTTPServer(("127.0.0.1", 0), _MockLanPeerHandler)
    port = int(httpd.server_address[1])
    thread = threading.Thread(target=httpd.serve_forever, daemon=True)
    thread.start()
    target_id: str | None = None
    try:
        prepared = _api_json(
            core_server,
            "POST",
            "/local/remote-peers/prepare",
            expected_status=200,
            body={
                "mode": "lan",
                "baseUrl": f"http://127.0.0.1:{port}",
                "label": "Mock Peer",
            },
        )
        assert prepared["state"] == "unpaired"
        target_id = str(prepared["target"]["targetId"])

        created = _api_json(
            core_server,
            "POST",
            f"/local/remote-peers/{target_id}/pairing",
            expected_status=201,
            body={"deviceLabel": "Contract Client"},
        )
        assert created["requestId"] == request_id
        assert created["confirmCode"] == confirm_code
        assert created["status"] == "pending"

        # Poll while pending -> 200 pending
        polled_pending = _api_json(
            core_server,
            "GET",
            f"/local/remote-peers/{target_id}/pairing/{request_id}",
            expected_status=200,
        )
        assert polled_pending["requestId"] == request_id
        assert polled_pending["confirmCode"] == confirm_code
        assert polled_pending["status"] == "pending"
        assert polled_pending["serverDeviceId"] == peer_device_id

        # Peer approves -> poll reflects approved
        pairing_state["status"] = "approved"
        polled_approved = _api_json(
            core_server,
            "GET",
            f"/local/remote-peers/{target_id}/pairing/{request_id}",
            expected_status=200,
        )
        assert polled_approved["status"] == "approved"

        # Unknown request_id -> 410 pairing_expired
        expired_status, _hdrs, _raw = _api_request(
            core_server.url,
            "GET",
            f"/local/remote-peers/{target_id}/pairing/unknown_req_id",
        )
        assert expired_status == 410
    finally:
        if target_id is not None:
            with contextlib.suppress(Exception):
                _api_request(core_server.url, "DELETE", f"/local/remote-peers/{target_id}")
        httpd.shutdown()
        httpd.server_close()
