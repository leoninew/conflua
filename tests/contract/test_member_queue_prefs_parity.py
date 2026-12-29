from __future__ import annotations

import json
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
) -> Any:
    status, _hdrs, raw = _api_request(server, method, path, body=body)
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


def _create_room_with_channels(
    server: LiveServer, workspace: Path, names: tuple[str, ...] = ("alpha", "beta")
) -> tuple[str, list[str], str]:
    workspace.mkdir(parents=True, exist_ok=True)
    room = _api_json(
        server,
        "POST",
        "/api/room",
        expected_status=201,
        body={"name": f"room-{uuid4().hex[:6]}", "workspacePath": str(workspace)},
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
                "channelId": str(issued["channelId"]),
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


def test_queue_clear_cancels_unfinished_deliveries_and_supports_filters(
    core_server: LiveServer,
) -> None:
    ws = core_server.root / f"ws-queue-{uuid4().hex[:8]}"
    room_id, [channel_id], _human_id = _create_room_with_channels(core_server, ws, ("q-ch",))

    bot_a = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member",
        expected_status=201,
        body={"name": "bot-a"},
    )
    bot_b = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member",
        expected_status=201,
        body={"name": "bot-b"},
    )
    bot_a_id = str(bot_a["id"])
    bot_b_id = str(bot_b["id"])
    core_server.bind_test_session(
        room_id=room_id,
        channel_id=channel_id,
        member_id=bot_a_id,
        session_id=str(uuid4()),
        runtime="antigravity",
    )
    core_server.bind_test_session(
        room_id=room_id,
        channel_id=channel_id,
        member_id=bot_b_id,
        session_id=str(uuid4()),
        runtime="antigravity",
    )

    # Publish one message to bot-a and one message to bot-b
    _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/message",
        expected_status=201,
        body={
            "publicationId": f"pub-a-{uuid4().hex[:6]}",
            "content": "task for bot-a",
            "mentionedMemberIds": [bot_a_id],
        },
    )
    _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/message",
        expected_status=201,
        body={
            "publicationId": f"pub-b-{uuid4().hex[:6]}",
            "content": "task for bot-b",
            "mentionedMemberIds": [bot_b_id],
        },
    )

    before = _api_json(core_server, "GET", f"/api/channel/{channel_id}/queue", expected_status=200)
    assert before["totalMessages"] >= 1

    # Unknown member_id -> 404 member_not_found
    _assert_error(
        core_server,
        "DELETE",
        f"/api/channel/{channel_id}/queue?member_id=missing-member",
        expected_status=404,
        expected_code="member_not_found",
    )

    # Scoped clear for bot-a only (clear_codex omitted -> false, codexQueue omitted)
    cleared_a = _api_json(
        core_server,
        "DELETE",
        f"/api/channel/{channel_id}/queue?member_id={bot_a_id}",
        expected_status=200,
    )
    assert isinstance(cleared_a["removedMessages"], int)
    assert "codexQueue" not in cleared_a

    # Queue for bot-a is now empty
    queue_a = _api_json(
        core_server,
        "GET",
        f"/api/channel/{channel_id}/queue?member_id={bot_a_id}",
        expected_status=200,
    )
    assert queue_a["totalMessages"] == 0

    # Clear entire channel with clear_codex=true -> includes codexQueue structure
    cleared_all = _api_json(
        core_server,
        "DELETE",
        f"/api/channel/{channel_id}/queue?clear_codex=true",
        expected_status=200,
    )
    assert isinstance(cleared_all["removedMessages"], int)
    assert isinstance(cleared_all.get("codexQueue"), dict)
    for key in ("deleted", "notFound", "rejected", "unknown", "withoutReceipt"):
        assert isinstance(cleared_all["codexQueue"][key], int)

    # Queue is empty while message history is preserved
    after_queue = _api_json(
        core_server, "GET", f"/api/channel/{channel_id}/queue", expected_status=200
    )
    assert after_queue["totalMessages"] == 0
    history = _api_json(
        core_server, "GET", f"/api/channel/{channel_id}/message", expected_status=200
    )
    assert len(history["messages"]) == 2


def test_member_migration_group_protection_and_session_close_parity(
    core_server: LiveServer,
) -> None:
    ws = core_server.root / f"ws-mem-{uuid4().hex[:8]}"
    room_id, [ch1, ch2, ch_arch], _human_id = _create_room_with_channels(
        core_server, ws, ("src", "dst", "archived-ch")
    )
    _api_json(core_server, "POST", f"/api/channel/{ch_arch}/archive", expected_status=200)

    # Create nested groups root -> child in ch1
    root_group = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/group",
        expected_status=201,
        body={"name": "RootTeam"},
    )
    root_gid = str(root_group["id"])
    child_group = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/group",
        expected_status=201,
        body={"name": "SubTeam", "parentGroupId": root_gid},
    )
    child_gid = str(child_group["id"])

    # Create member in child_group and bind a non-codex session
    m1 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member",
        expected_status=201,
        body={"name": "worker-1", "groupId": child_gid},
    )
    m1_id = str(m1["id"])
    sess_id = str(uuid4())
    core_server.bind_test_session(
        room_id=room_id,
        channel_id=ch1,
        member_id=m1_id,
        session_id=sess_id,
        runtime="antigravity",
    )

    # Invalid member name (whitespace / control char / too long) -> 422 validation_error
    for bad_name in ("bad name", "bad\tname", "x" * 81, ""):
        _assert_error(
            core_server,
            "PATCH",
            f"/api/channel/{ch1}/member/{m1_id}",
            expected_status=422,
            expected_code="validation_error",
            body={"name": bad_name},
        )

    # Unknown field (extra="forbid") -> 422 validation_error
    _assert_error(
        core_server,
        "PATCH",
        f"/api/channel/{ch1}/member/{m1_id}",
        expected_status=422,
        expected_code="validation_error",
        body={"clearGroup": True},
    )

    # Explicit groupId=null clears group, then re-assign to child_gid
    cleared_grp = _api_json(
        core_server,
        "PATCH",
        f"/api/channel/{ch1}/member/{m1_id}",
        expected_status=200,
        body={"groupId": None},
    )
    assert cleared_grp["groupId"] is None
    reassigned = _api_json(
        core_server,
        "PATCH",
        f"/api/channel/{ch1}/member/{m1_id}",
        expected_status=200,
        body={"groupId": child_gid},
    )
    assert reassigned["groupId"] == child_gid

    # Rename member + sessionName on non-codex runtime -> 409 member_update_partial
    partial = _assert_error(
        core_server,
        "PATCH",
        f"/api/channel/{ch1}/member/{m1_id}",
        expected_status=409,
        expected_code="member_update_partial",
        body={"name": "worker-1-renamed", "sessionName": "NewSessionTitle"},
    )
    assert partial["outcome"] == "partial"
    assert partial["details"]["member"]["name"] == "worker-1-renamed"
    assert partial["details"]["sessionRenameError"]["code"] == "session_rename_unsupported"

    # Migrate with non-null groupId -> 422 member_migrate_group_forbidden
    _assert_error(
        core_server,
        "PATCH",
        f"/api/channel/{ch1}/member/{m1_id}",
        expected_status=422,
        expected_code="member_migrate_group_forbidden",
        body={"targetChannelId": ch2, "groupId": child_gid},
    )

    # Migrate to archived channel -> 409 channel_archived
    _assert_error(
        core_server,
        "PATCH",
        f"/api/channel/{ch1}/member/{m1_id}",
        expected_status=409,
        expected_code="channel_archived",
        body={"targetChannelId": ch_arch},
    )

    # Migrate ch1 -> ch2 (same room, same working directory, active)
    migrated = _api_json(
        core_server,
        "PATCH",
        f"/api/channel/{ch1}/member/{m1_id}",
        expected_status=200,
        body={"targetChannelId": ch2},
    )
    assert migrated["channelId"] == ch2
    assert migrated["id"] != m1_id
    assert migrated["groupId"] is None
    assert migrated["sessionId"] == sess_id
    migrated_id = str(migrated["id"])

    # Source channel no longer lists m1 as active; target channel lists migrated member
    ch1_tree = _api_json(core_server, "GET", f"/api/channel/{ch1}/member/tree", expected_status=200)
    assert all(m["id"] != m1_id for m in ch1_tree["members"])
    ch2_tree = _api_json(core_server, "GET", f"/api/channel/{ch2}/member/tree", expected_status=200)
    assert any(m["id"] == migrated_id for m in ch2_tree["members"])

    # Create another member in ch1 inside child_group and bind same session
    m2 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member",
        expected_status=201,
        body={"name": "worker-2", "groupId": child_gid},
    )
    m2_id = str(m2["id"])
    core_server.bind_test_session(
        room_id=room_id,
        channel_id=ch1,
        member_id=m2_id,
        session_id=sess_id,
        runtime="antigravity",
    )

    # Migrating m2 to ch2 must fail with 409 member_session_conflict
    _assert_error(
        core_server,
        "PATCH",
        f"/api/channel/{ch1}/member/{m2_id}",
        expected_status=409,
        expected_code="member_session_conflict",
        body={"targetChannelId": ch2},
    )

    # Deleting non-empty root_group without confirm_contents -> 409 member_group_not_empty
    _assert_error(
        core_server,
        "DELETE",
        f"/api/channel/{ch1}/member/group/{root_gid}",
        expected_status=409,
        expected_code="member_group_not_empty",
    )

    # Deleting root_group with confirm_contents=true cascades child_group and m2
    # (sess_id is still bound in ch2, so session is preserved)
    status, _hdrs, _raw = _api_request(
        core_server,
        "DELETE",
        f"/api/channel/{ch1}/member/group/{root_gid}?confirm_contents=true&close_session=true",
    )
    assert status == 204
    ch1_tree_after = _api_json(
        core_server, "GET", f"/api/channel/{ch1}/member/tree", expected_status=200
    )
    assert ch1_tree_after["groups"] == []
    assert all(m["id"] != m2_id for m in ch1_tree_after["members"])

    # Session binding in ch2 is still active; mismatched expectedSessionId -> 409
    bindings = _api_json(
        core_server, "GET", f"/api/session/{sess_id}/bindings", expected_status=200
    )
    assert len(bindings) == 1
    assert bindings[0]["channelId"] == ch2

    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch2}/member/{migrated_id}/remove",
        expected_status=409,
        expected_code="session_binding_changed",
        body={"closeSession": False, "expectedSessionId": str(uuid4())},
    )

    removed_m = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch2}/member/{migrated_id}/remove",
        expected_status=200,
        body={"closeSession": False, "expectedSessionId": sess_id},
    )
    assert removed_m["id"] == migrated_id
    bindings_after = _api_json(
        core_server, "GET", f"/api/session/{sess_id}/bindings", expected_status=200
    )
    assert bindings_after == []


def test_preferences_strict_422_validation_parity(core_server: LiveServer) -> None:
    invalid_payloads: list[dict[str, object]] = [
        {},
        {"language": None},
        {"language": "fr"},
        {"theme": "neon"},
        {"externalEditor": "emacs"},
        {"userName": "bad\x01user"},
        {"userName": "u" * 81},
        {"externalEditorCommand": "code\n--wait"},
        {"unknownField": True},
        {"agents": {}},
        {"agents": {"codex": {}}},
        {"agents": {"codex": {"path": ""}}},
        {"agents": {"codex": {"permission": "plan"}}},
        {"agents": {"codex": {"HTTPS_PROXY": "ftp://127.0.0.1:21"}}},
        {"agents": {"codex": {"HTTPS_PROXY": "http://user:pass@127.0.0.1:7890"}}},
        {"agents": {"codex": {"HTTPS_PROXY": "http://127.0.0.1:7890/path"}}},
        {"agents": {"codex": {"HTTPS_PROXY": "http://127.0.0.1:7890?k=v"}}},
        {"agents": {"codex": {"HTTPS_PROXY": "http://127.0.0.1:7890#frag"}}},
        {"agents": {"codex": {"HTTPS_PROXY": "http://127.0.0.1:7890%20"}}},
        {"agents": {"codex": {"HTTPS_PROXY": "http://127.0.0.1:0"}}},
    ]
    for payload in invalid_payloads:
        _assert_error(
            core_server,
            "PATCH",
            "/api/preferences",
            expected_status=422,
            expected_code="validation_error",
            body=payload,
        )

    # Valid proxy update and clear ("")
    updated = _api_json(
        core_server,
        "PATCH",
        "/api/preferences",
        expected_status=200,
        body={"agents": {"codex": {"HTTPS_PROXY": "http://127.0.0.1:7890"}}},
    )
    assert updated["agents"]["codex"]["HTTPS_PROXY"] == "http://127.0.0.1:7890"

    cleared = _api_json(
        core_server,
        "PATCH",
        "/api/preferences",
        expected_status=200,
        body={"agents": {"codex": {"HTTPS_PROXY": ""}}},
    )
    assert cleared["agents"]["codex"]["HTTPS_PROXY"] == ""


def test_static_files_spa_fallback_and_cache_control_parity(core_server: LiveServer) -> None:
    static_dir = core_server.root / "static"
    assets_dir = static_dir / "assets"
    assets_dir.mkdir(parents=True, exist_ok=True)
    (assets_dir / "bundle.abc123.js").write_text("console.log('ok');", encoding="utf-8")
    (static_dir / "sw.js").write_text("// sw", encoding="utf-8")
    (static_dir / "manifest.webmanifest").write_text("{}", encoding="utf-8")
    (static_dir / "page.html").write_text("<html>page</html>", encoding="utf-8")
    (static_dir / "robots.txt").write_text("User-agent: *", encoding="utf-8")

    # Assets under assets/ -> immutable 1y
    status, headers, _body = _api_request(core_server, "GET", "/static/assets/bundle.abc123.js")
    assert status == 200
    assert headers.get("cache-control") == "public, max-age=31536000, immutable"

    # index.html, sw.js, manifest.webmanifest, *.html -> no-cache
    for path in (
        "/static/",
        "/static/index.html",
        "/static/sw.js",
        "/static/manifest.webmanifest",
        "/static/page.html",
    ):
        status, headers, _body = _api_request(core_server, "GET", path)
        assert status == 200, f"expected 200 for {path}"
        assert headers.get("cache-control") == "no-cache", (
            f"bad cache-control for {path}: {headers}"
        )

    # Other static files -> 1h
    status, headers, _body = _api_request(core_server, "GET", "/static/robots.txt")
    assert status == 200
    assert headers.get("cache-control") == "public, max-age=3600"

    # Extensionless SPA route -> 200 fallback to index.html + no-cache
    status, headers, body = _api_request(core_server, "GET", "/static/room/channel-123")
    assert status == 200
    assert b"contract" in body
    assert headers.get("cache-control") == "no-cache"

    # Missing files WITH extension -> 404 (no fallback)
    for missing in ("/static/assets/missing.js", "/static/missing.css"):
        status, _headers, _body = _api_request(core_server, "GET", missing)
        assert status == 404, f"expected 404 for {missing}, got {status}"
