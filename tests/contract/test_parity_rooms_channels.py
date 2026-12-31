"""Dual-backend parity tests for rooms, channels, worktree, events, skills, and read cursors."""

from __future__ import annotations

import asyncio
import base64
import json
import shutil
import subprocess
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path
from typing import Any
from uuid import uuid4

import websockets

from contract.conftest import LiveServer

_PNG_1X1 = base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="
)


def _api_request(
    server: LiveServer,
    method: str,
    path: str,
    *,
    body: Any = None,
    raw_body: bytes | None = None,
    headers: dict[str, str] | None = None,
    timeout: float = 10.0,
) -> tuple[int, dict[str, str], bytes]:
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    req_headers = dict(headers or {})
    data: bytes | None = raw_body
    if body is not None:
        data = json.dumps(body).encode("utf-8")
        req_headers.setdefault("Content-Type", "application/json")
    request = urllib.request.Request(
        f"{server.url}{path}",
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
    body: Any = None,
    raw_body: bytes | None = None,
    headers: dict[str, str] | None = None,
) -> Any:
    status, _hdrs, raw = _api_request(
        server, method, path, body=body, raw_body=raw_body, headers=headers
    )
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
    body: Any = None,
    raw_body: bytes | None = None,
    headers: dict[str, str] | None = None,
) -> dict[str, Any]:
    status, hdrs, raw = _api_request(
        server, method, path, body=body, raw_body=raw_body, headers=headers
    )
    assert status == expected_status, (
        f"{method} {path}: expected {expected_status}, got {status}, body={raw!r}"
    )
    assert "application/json" in hdrs.get("content-type", ""), (
        f"{method} {path}: expected JSON error response, "
        f"got content-type={hdrs.get('content-type')!r}, body={raw!r}"
    )
    payload: dict[str, Any] = json.loads(raw.decode("utf-8"))
    assert payload.get("code") == expected_code, f"unexpected error payload: {payload!r}"
    assert isinstance(payload.get("error"), str) and payload["error"]
    assert isinstance(payload.get("requestId"), str) and payload["requestId"]
    return payload


def _run_git(cwd: Path, *args: str) -> None:
    proc = subprocess.run(
        ["git", *args],
        cwd=str(cwd),
        capture_output=True,
        text=True,
        check=False,
    )
    assert proc.returncode == 0, f"git {args} failed: {proc.stderr}"


def _init_git_repo(repo_dir: Path) -> None:
    repo_dir.mkdir(parents=True, exist_ok=True)
    _run_git(repo_dir, "init", "-b", "main")
    _run_git(repo_dir, "config", "user.email", "parity@example.com")
    _run_git(repo_dir, "config", "user.name", "Parity")
    (repo_dir / "README.md").write_text("hello\n", encoding="utf-8")
    _run_git(repo_dir, "add", ".")
    _run_git(repo_dir, "commit", "-m", "init")


def _issue_and_create_channel(
    server: LiveServer,
    room_id: str,
    name: str,
    *,
    description: str = "",
    use_worktree: bool = False,
    worktree_name: str | None = None,
) -> dict[str, Any]:
    issued = _api_json(server, "POST", f"/api/room/{room_id}/channel/issue-id", expected_status=200)
    payload: dict[str, Any] = {
        "channelId": issued["channelId"],
        "name": name,
        "description": description,
        "useWorktree": use_worktree,
    }
    if worktree_name is not None:
        payload["worktreeName"] = worktree_name
    created: dict[str, Any] = _api_json(
        server, "POST", f"/api/room/{room_id}/channel", expected_status=201, body=payload
    )
    return created


def test_create_and_update_room_validation_conflicts_and_events(core_server: LiveServer) -> None:
    # 1. Relative path rejected with 422 workspace_path_not_absolute
    _assert_error(
        core_server,
        "POST",
        "/api/room",
        expected_status=422,
        expected_code="workspace_path_not_absolute",
        body={"name": "rel", "workspacePath": "relative/workspace"},
    )

    # 2. Name > 80 chars and blank name rejected with 422 validation_error
    _assert_error(
        core_server,
        "POST",
        "/api/room",
        expected_status=422,
        expected_code="validation_error",
        body={"name": "a" * 81, "workspacePath": str(core_server.root / "long-name")},
    )
    _assert_error(
        core_server,
        "POST",
        "/api/room",
        expected_status=422,
        expected_code="validation_error",
        body={"name": "   ", "workspacePath": str(core_server.root / "blank-name")},
    )

    # 3. Create with snake_case workspace_path alias -> 201, description="", repositoryKey=null
    ws_a = core_server.root / f"ws-room-a-{uuid4().hex[:6]}"
    ws_a.mkdir(parents=True, exist_ok=True)
    room_a = _api_json(
        core_server,
        "POST",
        "/api/room",
        expected_status=201,
        body={"name": "Room A", "workspace_path": str(ws_a), "description": "ignored"},
    )
    assert room_a["name"] == "Room A"
    assert room_a["description"] == ""
    assert "repositoryKey" in room_a and room_a["repositoryKey"] is None
    room_a_id = room_a["id"]

    # Default channel has initial room event
    ch_page = _api_json(core_server, "GET", f"/api/room/{room_a_id}/channel", expected_status=200)
    default_ch = ch_page["channels"][0]
    ev_page = _api_json(
        core_server,
        "GET",
        f"/api/channel/{default_ch['id']}/event?after_event_id=0",
        expected_status=200,
    )
    assert any(ev["kind"] == "room" and ev["entityId"] == room_a_id for ev in ev_page["events"])
    for ev in ev_page["events"]:
        assert set(ev.keys()) == {"eventId", "kind", "entityId", "messageId"}

    # 4. Duplicate workspace path -> 409 workspace_room_exists
    _assert_error(
        core_server,
        "POST",
        "/api/room",
        expected_status=409,
        expected_code="workspace_room_exists",
        body={"name": "Room A Dup", "workspacePath": str(ws_a)},
    )

    # 5. Worktree path collision on POST /api/room -> 409 workspace_room_exists
    repo_dir = core_server.root / f"repo-wt-{uuid4().hex[:6]}"
    _init_git_repo(repo_dir)
    wt_room = _api_json(
        core_server,
        "POST",
        "/api/room",
        expected_status=201,
        body={"name": "Git Room", "workspacePath": str(repo_dir)},
    )
    wt_ch = _issue_and_create_channel(
        core_server,
        wt_room["id"],
        "WT",
        use_worktree=True,
        worktree_name=f"wt-{uuid4().hex[:6]}",
    )
    _assert_error(
        core_server,
        "POST",
        "/api/room",
        expected_status=409,
        expected_code="workspace_room_exists",
        body={"name": "Collide WT", "workspacePath": wt_ch["workingPath"]},
    )

    # 6. PATCH /api/room/{id}: rejects unknown fields, emits room event, accepts workspace_path
    _assert_error(
        core_server,
        "PATCH",
        f"/api/room/{room_a_id}",
        expected_status=422,
        expected_code="validation_error",
        body={"name": "Room A2", "description": "not allowed"},
    )
    _assert_error(
        core_server,
        "PATCH",
        f"/api/room/{room_a_id}",
        expected_status=422,
        expected_code="validation_error",
        body={"name": "Room A2", "extra": 1},
    )
    before_ev = _api_json(
        core_server,
        "GET",
        f"/api/channel/{default_ch['id']}/activity",
        expected_status=200,
    )["eventId"]
    ws_a2 = core_server.root / f"ws-room-a2-{uuid4().hex[:6]}"
    ws_a2.mkdir(parents=True, exist_ok=True)
    updated_a = _api_json(
        core_server,
        "PATCH",
        f"/api/room/{room_a_id}",
        expected_status=200,
        body={"name": "Room A Updated", "workspace_path": str(ws_a2)},
    )
    assert updated_a["name"] == "Room A Updated"
    after_ev_page = _api_json(
        core_server,
        "GET",
        f"/api/channel/{default_ch['id']}/event?after_event_id={before_ev}",
        expected_status=200,
    )
    assert any(
        ev["kind"] == "room" and ev["entityId"] == room_a_id for ev in after_ev_page["events"]
    )

    # 7. DELETE /api/room/{id} with invalid query bool -> 422 JSON validation_error
    _assert_error(
        core_server,
        "DELETE",
        f"/api/room/{room_a_id}?close_session=notabool",
        expected_status=422,
        expected_code="validation_error",
    )


def test_channel_list_sorting_validation_patch_and_archive_bodies(core_server: LiveServer) -> None:
    ws = core_server.root / f"ws-ch-sort-{uuid4().hex[:6]}"
    ws.mkdir(parents=True, exist_ok=True)
    room = _api_json(
        core_server,
        "POST",
        "/api/room",
        expected_status=201,
        body={"name": "SortRoom", "workspacePath": str(ws)},
    )
    room_id = room["id"]

    # Query validation on GET /api/room/{id}/channel -> 422 JSON
    for qs in [
        "status=invalid",
        "limit=0",
        "limit=201",
        "limit=abc",
        "offset=-1",
        f"keyword={'x' * 201}",
    ]:
        _assert_error(
            core_server,
            "GET",
            f"/api/room/{room_id}/channel?{qs}",
            expected_status=422,
            expected_code="validation_error",
        )

    c1 = _issue_and_create_channel(core_server, room_id, "Alpha")
    time.sleep(0.02)
    c2 = _issue_and_create_channel(core_server, room_id, "Beta")
    time.sleep(0.02)
    c3 = _issue_and_create_channel(core_server, room_id, "Gamma")

    # Keyword trimming match
    kw_page = _api_json(
        core_server,
        "GET",
        f"/api/room/{room_id}/channel?keyword={urllib.parse.quote('  alpha  ')}",
        expected_status=200,
    )
    assert [c["id"] for c in kw_page["channels"]] == [c1["id"]]
    assert kw_page["total"] == 1

    # PATCH /api/channel/{id} strict validation + directory event emission
    _assert_error(
        core_server,
        "PATCH",
        f"/api/channel/{c1['id']}",
        expected_status=422,
        expected_code="validation_error",
        body={"name": "Alpha2", "extra": True},
    )
    _assert_error(
        core_server,
        "PATCH",
        f"/api/channel/{c1['id']}",
        expected_status=422,
        expected_code="validation_error",
        body={"name": "x" * 41},
    )
    _assert_error(
        core_server,
        "PATCH",
        f"/api/channel/{c1['id']}",
        expected_status=422,
        expected_code="validation_error",
        body={"name": "Alpha", "description": "d" * 301},
    )
    before_patch_ev = _api_json(
        core_server, "GET", f"/api/channel/{c2['id']}/activity", expected_status=200
    )["eventId"]
    patched = _api_json(
        core_server,
        "PATCH",
        f"/api/channel/{c1['id']}",
        expected_status=200,
        body={"name": "Alpha Renamed", "description": "new desc"},
    )
    assert patched["name"] == "Alpha Renamed"
    ev_after_patch = _api_json(
        core_server,
        "GET",
        f"/api/channel/{c2['id']}/event?after_event_id={before_patch_ev}",
        expected_status=200,
    )
    assert any(
        ev["kind"] == "room" and ev["entityId"] == c1["id"] for ev in ev_after_patch["events"]
    )

    # Archive c1 first, then c3 (with JSON null body) -> c3 must sort BEFORE c1 in archived
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{c1['id']}/archive",
        expected_status=422,
        expected_code="validation_error",
        raw_body=b'{"closeSession": false}',
        headers={"Content-Type": "text/plain"},
    )
    _api_json(core_server, "POST", f"/api/channel/{c1['id']}/archive", expected_status=200)
    time.sleep(0.05)
    _api_json(
        core_server,
        "POST",
        f"/api/channel/{c3['id']}/archive",
        expected_status=200,
        raw_body=b"null",
        headers={"Content-Type": "application/json"},
    )

    archived_page = _api_json(
        core_server, "GET", f"/api/room/{room_id}/channel?status=archived", expected_status=200
    )
    assert [c["id"] for c in archived_page["channels"]] == [c3["id"], c1["id"]]

    all_page = _api_json(
        core_server, "GET", f"/api/room/{room_id}/channel?status=all", expected_status=200
    )
    all_ids = [c["id"] for c in all_page["channels"]]
    assert all_page["channels"][0]["isDefault"] is True
    assert all_ids[1:] == [c2["id"], c3["id"], c1["id"]]

    # Unarchive with JSON null body -> 200
    unarchived = _api_json(
        core_server,
        "POST",
        f"/api/channel/{c3['id']}/unarchive",
        expected_status=200,
        raw_body=b"null",
        headers={"Content-Type": "application/json"},
    )
    assert unarchived["status"] == "active"

    # DELETE channel with invalid query bool -> 422 JSON validation_error
    _assert_error(
        core_server,
        "DELETE",
        f"/api/channel/{c3['id']}?remove_worktree=maybe",
        expected_status=422,
        expected_code="validation_error",
    )


def test_snapshot_caller_auth_member_check_and_image_paths(core_server: LiveServer) -> None:
    ws = core_server.root / f"ws-snap-{uuid4().hex[:6]}"
    ws.mkdir(parents=True, exist_ok=True)
    room = _api_json(
        core_server,
        "POST",
        "/api/room",
        expected_status=201,
        body={"name": "SnapRoom", "workspacePath": str(ws)},
    )
    room_id = room["id"]
    ch = _issue_and_create_channel(core_server, room_id, "SnapCh")
    ch_id = ch["id"]

    # 1. Invalid member_id and empty member_id -> 404 member_not_found
    _assert_error(
        core_server,
        "GET",
        f"/api/channel/{ch_id}/snapshot?member_id=0000000000000",
        expected_status=404,
        expected_code="member_not_found",
    )
    _assert_error(
        core_server,
        "GET",
        f"/api/channel/{ch_id}/snapshot?member_id=",
        expected_status=404,
        expected_code="member_not_found",
    )

    # 2. Explicit empty numeric params -> 422 validation_error
    for qs in ["limit=", "before_seq=", "after_seq=", "around_seq="]:
        _assert_error(
            core_server,
            "GET",
            f"/api/channel/{ch_id}/snapshot?{qs}",
            expected_status=422,
            expected_code="validation_error",
        )

    # 3. X-Conflua-Session-Id caller check on snapshot/metadata/activity/event/clear
    unbound_headers = {"X-Conflua-Session-Id": str(uuid4())}
    for method, suffix in [
        ("GET", "snapshot"),
        ("GET", "metadata"),
        ("GET", "activity"),
        ("GET", "event"),
        ("POST", "clear"),
    ]:
        _assert_error(
            core_server,
            method,
            f"/api/channel/{ch_id}/{suffix}",
            expected_status=404,
            expected_code="session_not_joined",
            headers=unbound_headers,
        )

    # 4. Invalid X-Conflua-Image-Paths -> 422 validation_error
    _assert_error(
        core_server,
        "GET",
        f"/api/channel/{ch_id}/snapshot",
        expected_status=422,
        expected_code="validation_error",
        headers={"X-Conflua-Image-Paths": "invalid-mode"},
    )

    # 5. Upload image + bind session + publish message + verify url vs local & session scoping
    ch_other = _issue_and_create_channel(core_server, room_id, "OtherCh")
    ch_other_id = ch_other["id"]
    tree = _api_json(core_server, "GET", f"/api/channel/{ch_id}/member/tree", expected_status=200)
    human_id = next(m["id"] for m in tree["members"] if m["kind"] == "human")

    agent_ch = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/member",
        expected_status=201,
        body={"name": "bot-main"},
    )
    agent_other_shared = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch_other_id}/member",
        expected_status=201,
        body={"name": "bot-shared"},
    )
    agent_other_only = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch_other_id}/member",
        expected_status=201,
        body={"name": "bot-other-only"},
    )
    shared_sid = str(uuid4())
    other_only_sid = str(uuid4())
    core_server.bind_test_session(
        room_id=room_id, channel_id=ch_id, member_id=agent_ch["id"], session_id=shared_sid
    )
    core_server.bind_test_session(
        room_id=room_id,
        channel_id=ch_other_id,
        member_id=agent_other_shared["id"],
        session_id=shared_sid,
    )
    core_server.bind_test_session(
        room_id=room_id,
        channel_id=ch_other_id,
        member_id=agent_other_only["id"],
        session_id=other_only_sid,
    )

    # Bound caller succeeds with X-Conflua-Session-Id
    meta_before_arch = _api_json(
        core_server,
        "GET",
        f"/api/channel/{ch_id}/metadata",
        expected_status=200,
        headers={"X-Conflua-Session-Id": shared_sid},
    )
    session_ids_in_ch = [s["id"] for s in meta_before_arch["sessions"]]
    assert shared_sid in session_ids_in_ch
    assert other_only_sid not in session_ids_in_ch
    shared_entry = next(s for s in meta_before_arch["sessions"] if s["id"] == shared_sid)
    assert [c["id"] for c in shared_entry["joinedChannels"]] == [ch_id, ch_other_id]

    # Archive ch_other (closeSession=False) -> ch_other excluded from joinedChannels
    _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch_other_id}/archive",
        expected_status=200,
        body={"closeSession": False},
    )
    meta_after_arch = _api_json(
        core_server,
        "GET",
        f"/api/channel/{ch_id}/metadata",
        expected_status=200,
    )
    shared_after = next(s for s in meta_after_arch["sessions"] if s["id"] == shared_sid)
    assert [c["id"] for c in shared_after["joinedChannels"]] == [ch_id]

    boundary = "----conflua-parity-img"
    multipart_body = (
        (
            f"--{boundary}\r\n"
            f'Content-Disposition: form-data; name="file"; filename="dot.png"\r\n'
            f"Content-Type: image/png\r\n\r\n"
        ).encode()
        + _PNG_1X1
        + f"\r\n--{boundary}--\r\n".encode()
    )
    uploaded = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/image",
        expected_status=201,
        raw_body=multipart_body,
        headers={"Content-Type": f"multipart/form-data; boundary={boundary}"},
    )
    img_url = uploaded["url"]
    _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/member/{agent_ch['id']}/message",
        expected_status=201,
        body={
            "publicationId": f"pub-img-{uuid4().hex[:8]}",
            "content": f"look ![pic]({img_url})",
            "mentionedMemberIds": [human_id],
        },
    )
    snap_url = _api_json(
        core_server,
        "GET",
        f"/api/channel/{ch_id}/snapshot",
        expected_status=200,
        headers={"X-Conflua-Image-Paths": "url"},
    )
    assert img_url in snap_url["messages"][0]["content"]

    snap_local = _api_json(
        core_server,
        "GET",
        f"/api/channel/{ch_id}/snapshot",
        expected_status=200,
        headers={"X-Conflua-Image-Paths": "local"},
    )
    local_content = snap_local["messages"][0]["content"]
    assert img_url not in local_content
    assert uploaded["id"] in local_content


def test_events_pagination_over_200_and_ws_resync_close_code(core_server: LiveServer) -> None:
    ws = core_server.root / f"ws-ev-{uuid4().hex[:6]}"
    ws.mkdir(parents=True, exist_ok=True)
    room = _api_json(
        core_server,
        "POST",
        "/api/room",
        expected_status=201,
        body={"name": "EventRoom", "workspacePath": str(ws)},
    )
    ch = _issue_and_create_channel(core_server, room["id"], "EventCh")
    ch_id = ch["id"]

    # Query validation on GET /event -> 422 JSON
    for qs in ["after_event_id=-1", "limit=0", "limit=201", "limit=abc"]:
        _assert_error(
            core_server,
            "GET",
            f"/api/channel/{ch_id}/event?{qs}",
            expected_status=422,
            expected_code="validation_error",
        )

    # Create >200 events via member messages -> verify limit=200 returns hasMore=True
    tree = _api_json(core_server, "GET", f"/api/channel/{ch_id}/member/tree", expected_status=200)
    human_id = next(m["id"] for m in tree["members"] if m["kind"] == "human")
    member = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/member",
        expected_status=201,
        body={"name": "sender"},
    )
    core_server.bind_test_session(
        room_id=room["id"],
        channel_id=ch_id,
        member_id=member["id"],
        session_id=str(uuid4()),
    )
    for idx in range(202):
        _api_json(
            core_server,
            "POST",
            f"/api/channel/{ch_id}/member/{member['id']}/message",
            expected_status=201,
            body={
                "publicationId": f"pub-ev-{idx}-{uuid4().hex[:6]}",
                "content": f"msg-{idx}",
                "mentionedMemberIds": [human_id],
            },
        )

    page1 = _api_json(
        core_server,
        "GET",
        f"/api/channel/{ch_id}/event?after_event_id=0&limit=200",
        expected_status=200,
    )
    assert len(page1["events"]) == 200
    assert page1["hasMore"] is True
    assert page1["resyncRequired"] is False
    for ev in page1["events"]:
        assert set(ev.keys()) == {"eventId", "kind", "entityId", "messageId"}

    page2 = _api_json(
        core_server,
        "GET",
        f"/api/channel/{ch_id}/event?after_event_id={page1['nextEventId']}&limit=200",
        expected_status=200,
    )
    assert len(page2["events"]) >= 2
    assert page2["hasMore"] is False

    # Clear channel -> WS /event/stream with old cursor receives resyncRequired & closes 1000
    pre_clear_ev = page1["events"][0]["eventId"]
    _api_json(core_server, "POST", f"/api/channel/{ch_id}/clear", expected_status=200)

    ws_url = core_server.url.replace("http://", "ws://", 1)
    stream_url = f"{ws_url}/api/channel/{ch_id}/event/stream?after_event_id={pre_clear_ev}"

    async def _check_ws_resync() -> tuple[dict[str, Any], int | None]:
        async with websockets.connect(stream_url) as sock:
            raw_msg = await asyncio.wait_for(sock.recv(), timeout=5.0)
            payload = json.loads(raw_msg)
            try:
                await asyncio.wait_for(sock.recv(), timeout=5.0)
            except websockets.exceptions.ConnectionClosed as closed:
                return payload, (closed.rcvd.code if closed.rcvd is not None else sock.close_code)
            return payload, sock.close_code

    ws_payload, close_code = asyncio.run(_check_ws_resync())
    assert ws_payload["resyncRequired"] is True
    assert ws_payload["events"] == []
    assert close_code == 1000


def test_skills_rejects_missing_worktree_directory(core_server: LiveServer) -> None:
    repo_dir = core_server.root / f"repo-skills-{uuid4().hex[:6]}"
    _init_git_repo(repo_dir)
    room = _api_json(
        core_server,
        "POST",
        "/api/room",
        expected_status=201,
        body={"name": "SkillsWT", "workspacePath": str(repo_dir)},
    )
    wt_ch = _issue_and_create_channel(
        core_server,
        room["id"],
        "WT Skills",
        use_worktree=True,
        worktree_name=f"sk-{uuid4().hex[:6]}",
    )
    shutil.rmtree(wt_ch["workingPath"])
    _assert_error(
        core_server,
        "GET",
        f"/api/channel/{wt_ch['id']}/skills",
        expected_status=409,
        expected_code="channel_directory_missing",
    )


def test_message_heads_and_read_cursors_parity(core_server: LiveServer) -> None:
    ws = core_server.root / f"ws-heads-{uuid4().hex[:6]}"
    ws.mkdir(parents=True, exist_ok=True)
    room = _api_json(
        core_server,
        "POST",
        "/api/room",
        expected_status=201,
        body={"name": "HeadsRoom", "workspacePath": str(ws)},
    )
    ch = _issue_and_create_channel(core_server, room["id"], "HeadsCh")
    status, headers, raw = _api_request(core_server, "GET", "/api/channel/message-heads")
    assert status == 200
    assert headers.get("x-conflua-active-agents") in {"0", "1"}
    heads = json.loads(raw.decode("utf-8"))
    assert any(h["roomId"] == room["id"] and h["channelId"] == ch["id"] for h in heads)

    patched = _api_json(
        core_server,
        "PATCH",
        "/api/channel/read-cursors",
        expected_status=200,
        body={"cursors": [{"roomId": room["id"], "channelId": ch["id"], "seenSeq": 5}]},
    )
    assert patched == {"updated": [{"roomId": room["id"], "channelId": ch["id"], "seenSeq": 5}]}
