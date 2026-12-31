from __future__ import annotations

import base64
import json
import subprocess
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path
from typing import Any
from uuid import uuid4

from contract.conftest import DESKTOP_TOKEN_HEADER, EXPECTED_VERSION, LiveServer

_PNG_1X1 = base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="
)


def _api_request(
    server: LiveServer,
    method: str,
    path: str,
    *,
    body: dict[str, object] | None = None,
    headers: dict[str, str] | None = None,
    timeout: float = 10.0,
) -> tuple[int, dict[str, str], bytes]:
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    req_headers = dict(headers or {})
    data: bytes | None = None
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
    body: dict[str, object] | None = None,
    headers: dict[str, str] | None = None,
) -> Any:
    status, _hdrs, raw = _api_request(server, method, path, body=body, headers=headers)
    assert status == expected_status, (
        f"{method} {path}: expected {expected_status}, got {status}, body={raw!r}"
    )
    return json.loads(raw.decode("utf-8")) if raw else None


def _assert_error_envelope(
    server: LiveServer,
    method: str,
    path: str,
    *,
    expected_status: int,
    expected_code: str,
    body: dict[str, object] | None = None,
) -> dict[str, Any]:
    payload = _api_json(
        server,
        method,
        path,
        expected_status=expected_status,
        body=body,
    )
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
            "description": "contract channel",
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


def test_app_info_and_request_id(core_server: LiveServer) -> None:
    status, headers, raw = _api_request(core_server, "GET", "/api/app")
    assert status == 200
    assert headers.get("x-request-id"), f"missing X-Request-Id header: {headers}"
    payload = json.loads(raw.decode("utf-8"))
    assert payload["version"] == EXPECTED_VERSION
    assert isinstance(payload["sessionNameMaxLength"], int)
    assert isinstance(payload["remoteAccessVisible"], bool)


def test_room_channel_member_group_crud_and_errors(core_server: LiveServer) -> None:
    workspace = core_server.root / f"ws-crud-{uuid4().hex[:8]}"
    room_id, channel_id, _human_id = _create_room_and_channel(core_server, workspace)

    # Duplicate channel name -> 409 channel_name_conflict
    issued2 = _api_json(
        core_server,
        "POST",
        f"/api/room/{room_id}/channel/issue-id",
        expected_status=200,
    )
    _assert_error_envelope(
        core_server,
        "POST",
        f"/api/room/{room_id}/channel",
        expected_status=409,
        expected_code="channel_name_conflict",
        body={
            "channelId": issued2["channelId"],
            "name": "dev",
            "description": "",
            "useWorktree": False,
        },
    )

    # Missing channel -> 404 channel_not_found
    _assert_error_envelope(
        core_server,
        "GET",
        "/api/channel/0000000000000",
        expected_status=404,
        expected_code="channel_not_found",
    )

    # Update room & channel
    room_upd = _api_json(
        core_server,
        "PATCH",
        f"/api/room/{room_id}",
        expected_status=200,
        body={"name": f"room-upd-{uuid4().hex[:4]}"},
    )
    assert room_upd["id"] == room_id

    ch_upd = _api_json(
        core_server,
        "PATCH",
        f"/api/channel/{channel_id}",
        expected_status=200,
        body={"name": "dev-renamed", "description": "updated"},
    )
    assert ch_upd["name"] == "dev-renamed"
    assert ch_upd["description"] == "updated"

    # Member group create / update / delete
    group = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/group",
        expected_status=201,
        body={"name": "backend"},
    )
    group_id = str(group["id"])
    group_upd = _api_json(
        core_server,
        "PATCH",
        f"/api/channel/{channel_id}/member/group/{group_id}",
        expected_status=200,
        body={"name": "core-backend"},
    )
    assert group_upd["name"] == "core-backend"

    # Member create / update / delete
    member = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member",
        expected_status=201,
        body={"name": "alice", "groupId": group_id},
    )
    member_id = str(member["id"])
    member_upd = _api_json(
        core_server,
        "PATCH",
        f"/api/channel/{channel_id}/member/{member_id}",
        expected_status=200,
        body={"name": "alice-2", "groupId": None},
    )
    assert member_upd["name"] == "alice-2"
    assert member_upd["groupId"] is None

    status, _hdrs, _raw = _api_request(
        core_server, "DELETE", f"/api/channel/{channel_id}/member/{member_id}"
    )
    assert status == 200
    status, _hdrs, _raw = _api_request(
        core_server, "DELETE", f"/api/channel/{channel_id}/member/group/{group_id}"
    )
    assert status == 204

    # Invalid JSON/schema -> 422 validation_error
    _assert_error_envelope(
        core_server,
        "POST",
        "/api/room",
        expected_status=422,
        expected_code="validation_error",
        body={},
    )


def test_messages_publish_reply_pagination_and_search(core_server: LiveServer) -> None:
    workspace = core_server.root / f"ws-msg-{uuid4().hex[:8]}"
    room_id, channel_id, human_id = _create_room_and_channel(core_server, workspace)

    agent = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member",
        expected_status=201,
        body={"name": "sender-bot"},
    )
    agent_id = str(agent["id"])
    core_server.bind_test_session(
        room_id=room_id,
        channel_id=channel_id,
        member_id=agent_id,
        session_id=str(uuid4()),
    )

    msg1 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/{agent_id}/message",
        expected_status=201,
        body={
            "publicationId": f"pub-1-{uuid4().hex[:6]}",
            "content": "alpha contract message",
            "mentionedMemberIds": [human_id],
        },
    )
    msg1_id = str(msg1["id"])
    msg1_seq = int(msg1["seq"])

    msg2 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/{agent_id}/message",
        expected_status=201,
        body={
            "publicationId": f"pub-2-{uuid4().hex[:6]}",
            "content": "beta reply message",
            "mentionedMemberIds": [human_id],
            "replyToMessageId": msg1_id,
        },
    )
    msg2_seq = int(msg2["seq"])
    assert msg2["replyToMessageId"] == msg1_id
    assert msg2_seq > msg1_seq

    # Multi-message chronological ascending order parity (oldest -> newest within page)
    full_page = _api_json(
        core_server,
        "GET",
        f"/api/channel/{channel_id}/message?limit=2",
        expected_status=200,
    )
    assert [m["seq"] for m in full_page["messages"]] == [msg1_seq, msg2_seq]
    assert full_page["hasMore"] is False

    # Pagination
    page1 = _api_json(
        core_server,
        "GET",
        f"/api/channel/{channel_id}/message?limit=1",
        expected_status=200,
    )
    assert len(page1["messages"]) == 1
    assert page1["messages"][0]["seq"] == msg2_seq
    assert page1["hasMore"] is True

    page2 = _api_json(
        core_server,
        "GET",
        f"/api/channel/{channel_id}/message?limit=1&before_seq={page1['nextBeforeSeq']}",
        expected_status=200,
    )
    assert len(page2["messages"]) == 1
    assert page2["messages"][0]["seq"] == msg1_seq

    # Keyword + member_id search
    filtered = _api_json(
        core_server,
        "GET",
        f"/api/channel/{channel_id}/message?keyword=alpha&member_id={agent_id}",
        expected_status=200,
    )
    assert [m["id"] for m in filtered["messages"]] == [msg1_id]


def test_task_dag_cycle_detection_and_status_flow(core_server: LiveServer) -> None:
    workspace = core_server.root / f"ws-task-{uuid4().hex[:8]}"
    _room_id, channel_id, _human_id = _create_room_and_channel(core_server, workspace)

    t1 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/task",
        expected_status=201,
        body={"title": "stage-a"},
    )
    t1_id = str(t1["id"])
    t2 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/task",
        expected_status=201,
        body={"title": "stage-b", "dependsOnTaskIds": [t1_id]},
    )
    t2_id = str(t2["id"])

    # Cycle rejected with 409 task_dependency_cycle
    _assert_error_envelope(
        core_server,
        "PATCH",
        f"/api/channel/{channel_id}/task/{t1_id}",
        expected_status=409,
        expected_code="task_dependency_cycle",
        body={"dependsOnTaskIds": [t2_id]},
    )

    # Valid status transition: todo -> in_progress -> done
    in_prog = _api_json(
        core_server,
        "PATCH",
        f"/api/channel/{channel_id}/task/{t1_id}",
        expected_status=200,
        body={"status": "in_progress"},
    )
    assert in_prog["status"] == "in_progress"
    assert in_prog["startedAt"] is not None

    done = _api_json(
        core_server,
        "PATCH",
        f"/api/channel/{channel_id}/task/{t1_id}",
        expected_status=200,
        body={"status": "done"},
    )
    assert done["status"] == "done"
    assert done["finishedAt"] is not None


def test_sse_events_preferences_ui_order_and_image_upload(core_server: LiveServer) -> None:
    workspace = core_server.root / f"ws-misc-{uuid4().hex[:8]}"
    room_id, channel_id, _human_id = _create_room_and_channel(core_server, workspace)

    # SSE connectivity on /local/desktop/events when desktop token is exposed
    if core_server.desktop_token:
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        sse_req = urllib.request.Request(
            f"{core_server.url}/local/desktop/events",
            headers={DESKTOP_TOKEN_HEADER: core_server.desktop_token},
        )
        with opener.open(sse_req, timeout=5.0) as resp:
            assert resp.status == 200
            content_type = resp.headers.get("Content-Type", "")
            assert "text/event-stream" in content_type

    # Channel snapshot, metadata, activity, and events contract parity
    snapshot = _api_json(
        core_server,
        "GET",
        f"/api/channel/{channel_id}/snapshot",
        expected_status=200,
    )
    assert snapshot["channelId"] == channel_id
    assert snapshot["room"]["id"] == room_id
    assert isinstance(snapshot["members"], list)
    assert isinstance(snapshot["sessions"], list)
    assert isinstance(snapshot["groups"], list)
    assert isinstance(snapshot["messages"], list)
    assert isinstance(snapshot["summary"]["totalMessages"], int)
    assert isinstance(snapshot["eventId"], int)
    assert isinstance(snapshot["hasMore"], bool)
    assert isinstance(snapshot["hasNewer"], bool)

    metadata = _api_json(
        core_server,
        "GET",
        f"/api/channel/{channel_id}/metadata",
        expected_status=200,
    )
    assert metadata["room"]["id"] == room_id
    assert isinstance(metadata["summary"]["totalMessages"], int)
    assert isinstance(metadata["eventId"], int)

    activity = _api_json(
        core_server,
        "GET",
        f"/api/channel/{channel_id}/activity",
        expected_status=200,
    )
    assert isinstance(activity["summary"]["totalMessages"], int)
    assert isinstance(activity["eventId"], int)

    events = _api_json(
        core_server,
        "GET",
        f"/api/channel/{channel_id}/event?after_event_id=0",
        expected_status=200,
    )
    assert isinstance(events["events"], list)
    assert isinstance(events["nextEventId"], int)
    assert isinstance(events["hasMore"], bool)
    assert isinstance(events["resyncRequired"], bool)

    # Preferences read/write
    prefs = _api_json(core_server, "GET", "/api/preferences", expected_status=200)
    assert prefs.get("resolvedLanguage") in {"zh-CN", "en"}
    assert isinstance(prefs.get("userName"), str)
    assert isinstance(prefs.get("externalEditor"), str) and prefs["externalEditor"]
    assert isinstance(prefs.get("externalEditorCommand"), str)
    assert isinstance(prefs.get("agents"), dict)
    for runtime_name in ("codex", "antigravity", "grok", "claude"):
        agent_cfg = prefs["agents"][runtime_name]
        assert isinstance(agent_cfg.get("path"), str) and agent_cfg["path"]
        assert isinstance(agent_cfg.get("permission"), str) and agent_cfg["permission"]
        assert isinstance(agent_cfg.get("models"), list)
    updated_prefs = _api_json(
        core_server,
        "PATCH",
        "/api/preferences",
        expected_status=200,
        body={"theme": "dark"},
    )
    assert updated_prefs["theme"] == "dark"
    assert updated_prefs.get("resolvedLanguage") in {"zh-CN", "en"}

    # UI order read/write
    ui_order = _api_json(core_server, "GET", "/api/ui-order", expected_status=200)
    assert ui_order["version"] == 1
    updated_order = _api_json(
        core_server,
        "PATCH",
        "/api/ui-order",
        expected_status=200,
        body={"rooms": ["r1", "r2"], "collapsedRooms": ["r2"]},
    )
    assert updated_order["rooms"] == ["r1", "r2"]
    assert updated_order["collapsedRooms"] == ["r2"]

    # Local image upload + read
    boundary = "----conflua-contract-img"
    body = (
        (
            f"--{boundary}\r\n"
            f'Content-Disposition: form-data; name="file"; filename="dot.png"\r\n'
            f"Content-Type: image/png\r\n\r\n"
        ).encode()
        + _PNG_1X1
        + f"\r\n--{boundary}--\r\n".encode()
    )
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    upload_req = urllib.request.Request(
        f"{core_server.url}/api/channel/{channel_id}/image",
        data=body,
        method="POST",
        headers={"Content-Type": f"multipart/form-data; boundary={boundary}"},
    )
    with opener.open(upload_req, timeout=10.0) as resp:
        assert resp.status == 201
        img_meta = json.loads(resp.read().decode("utf-8"))
    img_url = str(img_meta["url"])
    status, headers, raw_img = _api_request(core_server, "GET", img_url)
    assert status == 200
    assert headers.get("content-type", "").startswith("image/png")
    assert raw_img == _PNG_1X1


def test_workspace_files_git_and_traversal_blocking(core_server: LiveServer) -> None:
    repo = core_server.root / f"ws-git-{uuid4().hex[:8]}"
    repo.mkdir(parents=True, exist_ok=True)
    subprocess.run(["git", "init", "-b", "main"], cwd=repo, check=True, capture_output=True)
    subprocess.run(
        ["git", "config", "user.email", "contract@example.com"],
        cwd=repo,
        check=True,
        capture_output=True,
    )
    subprocess.run(
        ["git", "config", "user.name", "Contract"],
        cwd=repo,
        check=True,
        capture_output=True,
    )
    (repo / "README.md").write_text("# Hello\nline 1\n", encoding="utf-8")
    subprocess.run(["git", "add", "README.md"], cwd=repo, check=True, capture_output=True)
    subprocess.run(["git", "commit", "-m", "init"], cwd=repo, check=True, capture_output=True)
    (repo / "README.md").write_text("# Hello\nline 2\n", encoding="utf-8")

    room_id, _channel_id, _human_id = _create_room_and_channel(core_server, repo)

    roots = _api_json(
        core_server,
        "GET",
        f"/api/room/{room_id}/workspace/roots",
        expected_status=200,
    )
    assert roots["roots"][0]["rootId"] == "main"
    assert roots["roots"][0]["isGitRepo"] is True

    tree = _api_json(
        core_server,
        "GET",
        f"/api/room/{room_id}/workspace/tree?root_id=main",
        expected_status=200,
    )
    assert any(item["name"] == "README.md" for item in tree["entries"])
    assert all(item["name"] != ".git" for item in tree["entries"])

    file_resp = _api_json(
        core_server,
        "GET",
        f"/api/room/{room_id}/workspace/file?root_id=main&path=README.md",
        expected_status=200,
    )
    assert "line 2" in file_resp["content"]
    assert file_resp["languageHint"] == "markdown"

    changes = _api_json(
        core_server,
        "GET",
        f"/api/room/{room_id}/workspace/git/changes?root_id=main",
        expected_status=200,
    )
    assert changes["totalCount"] == 1
    assert changes["roots"][0]["files"][0]["path"] == "README.md"

    diff = _api_json(
        core_server,
        "GET",
        f"/api/room/{room_id}/workspace/git/diff?root_id=main&path=README.md",
        expected_status=200,
    )
    assert "-line 1" in diff["unifiedDiff"]
    assert "+line 2" in diff["unifiedDiff"]

    # Path traversal and .git metadata must be blocked.
    bad_path = urllib.parse.quote("../outside")
    _assert_error_envelope(
        core_server,
        "GET",
        f"/api/room/{room_id}/workspace/file?root_id=main&path={bad_path}",
        expected_status=422,
        expected_code="workspace_path_invalid",
    )
    git_path = urllib.parse.quote(".git/config")
    _assert_error_envelope(
        core_server,
        "GET",
        f"/api/room/{room_id}/workspace/file?root_id=main&path={git_path}",
        expected_status=403,
        expected_code="workspace_path_forbidden",
    )
