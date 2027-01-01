from __future__ import annotations

import json
import sqlite3
import subprocess
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path
from typing import Any
from uuid import uuid4

from contract.conftest import LiveServer


def _api_request(
    base_url: str,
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
    request = urllib.request.Request(
        f"{base_url}{path}",
        data=data,
        method=method,
        headers=headers,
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


def _create_room(server: LiveServer, workspace: Path, *, name: str) -> tuple[str, str]:
    workspace.mkdir(parents=True, exist_ok=True)
    room = _api_json(
        server,
        "POST",
        "/api/room",
        expected_status=201,
        body={"name": name, "workspacePath": str(workspace)},
    )
    room_id = str(room["id"])
    channels = _api_json(server, "GET", f"/api/room/{room_id}/channel", expected_status=200)
    default_channel = next(ch for ch in channels["channels"] if ch["isDefault"])
    return room_id, str(default_channel["id"])


def _create_channel(
    server: LiveServer,
    room_id: str,
    *,
    name: str,
    use_worktree: bool = False,
    worktree_name: str | None = None,
) -> dict[str, Any]:
    issued = _api_json(
        server,
        "POST",
        f"/api/room/{room_id}/channel/issue-id",
        expected_status=200,
    )
    payload: dict[str, object] = {
        "channelId": issued["channelId"],
        "name": name,
        "useWorktree": use_worktree,
    }
    if worktree_name is not None:
        payload["worktreeName"] = worktree_name
    ch = _api_json(
        server,
        "POST",
        f"/api/room/{room_id}/channel",
        expected_status=201,
        body=payload,
    )
    assert isinstance(ch, dict)
    return ch


def _add_bound_agent(
    server: LiveServer,
    room_id: str,
    channel_id: str,
    *,
    name: str,
    group_id: str | None = None,
    hosting_mode: str = "managed",
) -> str:
    body: dict[str, object] = {"name": name}
    if group_id is not None:
        body["groupId"] = group_id
    created = _api_json(
        server,
        "POST",
        f"/api/channel/{channel_id}/member",
        expected_status=201,
        body=body,
    )
    member_id = str(created["id"])
    server.bind_test_session(
        room_id=room_id,
        channel_id=channel_id,
        member_id=member_id,
        session_id=f"sess-{uuid4().hex[:10]}",
        name=f"session-{name}",
        hosting_mode=hosting_mode,
    )
    return member_id


def _init_git_repo(repo_dir: Path) -> None:
    repo_dir.mkdir(parents=True, exist_ok=True)
    for args in (
        ["git", "init", "-b", "main"],
        ["git", "config", "user.email", "test@example.com"],
        ["git", "config", "user.name", "Tester"],
    ):
        subprocess.run(args, cwd=repo_dir, check=True, capture_output=True)
    (repo_dir / "README.md").write_text("# test\n", encoding="utf-8")
    subprocess.run(["git", "add", "."], cwd=repo_dir, check=True, capture_output=True)
    subprocess.run(["git", "commit", "-m", "init"], cwd=repo_dir, check=True, capture_output=True)


def _human_member_id(server: LiveServer, channel_id: str) -> str:
    snap = _api_json(server, "GET", f"/api/channel/{channel_id}/snapshot", expected_status=200)
    human = next(m for m in snap["members"] if m["kind"] == "human")
    return str(human["id"])


def test_message_updates_returns_bare_array_with_filters_and_validation(
    core_server: LiveServer, tmp_path: Path
) -> None:
    room_id, channel_id = _create_room(
        core_server, tmp_path / f"ws-upd-{uuid4().hex[:6]}", name="Updates Room"
    )
    bot_a = _add_bound_agent(core_server, room_id, channel_id, name="BotA")
    bot_b = _add_bound_agent(core_server, room_id, channel_id, name="BotB")

    m1 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/message",
        expected_status=201,
        body={
            "publicationId": f"pub-{uuid4().hex[:8]}",
            "content": "Alpha 100%_match for A",
            "mentionedMemberIds": [bot_a],
        },
    )
    m2 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/message",
        expected_status=201,
        body={
            "publicationId": f"pub-{uuid4().hex[:8]}",
            "content": "Beta 100%_match for B",
            "mentionedMemberIds": [bot_b],
        },
    )
    m3 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/message",
        expected_status=201,
        body={
            "publicationId": f"pub-{uuid4().hex[:8]}",
            "content": "Gamma plain for A",
            "mentionedMemberIds": [bot_a],
        },
    )

    # Response MUST be a bare JSON array ordered by seq ASC
    all_updates = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/message/updates",
        expected_status=200,
        body={"messageIds": [m3["id"], m1["id"], m2["id"]]},
    )
    assert isinstance(all_updates, list)
    assert [m["id"] for m in all_updates] == [m1["id"], m2["id"], m3["id"]]

    # memberId + literal keyword + retainedIds union
    filtered = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/message/updates",
        expected_status=200,
        body={
            "messageIds": [m3["id"], m2["id"], m1["id"]],
            "retainedIds": [m3["id"]],
            "memberId": bot_a,
            "keyword": "100%_",
        },
    )
    assert isinstance(filtered, list)
    assert [m["id"] for m in filtered] == [m1["id"], m3["id"]]

    # Unknown memberId -> 404 member_not_found
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/message/updates",
        expected_status=404,
        expected_code="member_not_found",
        body={"messageIds": [m1["id"]], "memberId": "missing-member"},
    )

    # Unknown extra field -> 422 validation_error
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/message/updates",
        expected_status=422,
        expected_code="validation_error",
        body={"messageIds": [m1["id"]], "extraField": True},
    )


def test_list_messages_17_field_structured_search_and_around_seq(
    core_server: LiveServer, tmp_path: Path
) -> None:
    room_id, channel_id = _create_room(
        core_server, tmp_path / f"ws-search-{uuid4().hex[:6]}", name="Search Room"
    )
    human_id = _human_member_id(core_server, channel_id)
    grp_backend = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/group",
        expected_status=201,
        body={"name": "Backend"},
    )
    grp_frontend = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/group",
        expected_status=201,
        body={"name": "Frontend"},
    )
    bot_a = _add_bound_agent(
        core_server, room_id, channel_id, name="BotA", group_id=str(grp_backend["id"])
    )
    bot_b = _add_bound_agent(
        core_server, room_id, channel_id, name="BotB", group_id=str(grp_frontend["id"])
    )

    m1 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/message",
        expected_status=201,
        body={
            "publicationId": f"pub-{uuid4().hex[:8]}",
            "content": "Review 100%_exact snippet:\n```rust\nfn ok() {}\n```",
            "mentionedMemberIds": [bot_a],
        },
    )
    time.sleep(0.05)
    m2 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/{bot_a}/message",
        expected_status=201,
        body={
            "publicationId": f"pub-{uuid4().hex[:8]}",
            "content": "Screenshot attached ![diagram](/img/1.png)",
            "mentionedGroupIds": [grp_frontend["id"]],
            "replyToMessageSeq": m1["seq"],
        },
    )
    time.sleep(0.05)
    m3 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/message",
        expected_status=201,
        body={
            "publicationId": f"pub-{uuid4().hex[:8]}",
            "content": "Plain status update 100XX_other",
            "mentionedGroupIds": [grp_backend["id"]],
        },
    )
    time.sleep(0.05)
    m4 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/member/{bot_b}/message",
        expected_status=201,
        body={
            "publicationId": f"pub-{uuid4().hex[:8]}",
            "content": "Followup plain reply",
            "mentionedMemberIds": [human_id],
            "replyToMessageSeq": m3["seq"],
        },
    )

    def _query(params: list[tuple[str, str]]) -> dict[str, Any]:
        qs = urllib.parse.urlencode(params)
        res = _api_json(
            core_server,
            "GET",
            f"/api/channel/{channel_id}/message?{qs}",
            expected_status=200,
        )
        assert isinstance(res, dict)
        return res

    # sender_id + exclude_sender_id
    p_sender = _query([("sender_id", bot_a), ("sender_id", bot_b), ("exclude_sender_id", bot_b)])
    assert [m["id"] for m in p_sender["messages"]] == [m2["id"]]

    # Positive targets OR rule: recipient_id=bot_a OR group_name=frontend (case-insensitive)
    p_or = _query([("recipient_id", bot_a), ("group_name", "FRONTEND")])
    assert [m["id"] for m in p_or["messages"]] == [m1["id"], m2["id"], m3["id"]]

    # exclude_recipient_id + exclude_group_name
    p_excl = _query([("exclude_recipient_id", bot_b), ("exclude_group_name", "backend")])
    assert [m["id"] for m in p_excl["messages"]] == [m1["id"], m4["id"]]

    # group_id + exclude_group_id
    p_gid = _query(
        [
            ("group_id", str(grp_backend["id"])),
            ("group_id", str(grp_frontend["id"])),
            ("exclude_group_id", str(grp_backend["id"])),
        ]
    )
    assert [m["id"] for m in p_gid["messages"]] == [m2["id"]]

    # term + exclude_term with literal %/_ escaping and case-insensitivity
    p_term = _query([("term", "100%_EXACT")])
    assert [m["id"] for m in p_term["messages"]] == [m1["id"]]
    p_ex_term = _query([("term", "100"), ("exclude_term", "100%_exact")])
    assert [m["id"] for m in p_ex_term["messages"]] == [m3["id"]]

    # has_code / has_image / has_reply
    assert [m["id"] for m in _query([("has_code", "true")])["messages"]] == [m1["id"]]
    assert [m["id"] for m in _query([("has_image", "true")])["messages"]] == [m2["id"]]
    assert [m["id"] for m in _query([("has_reply", "true")])["messages"]] == [m2["id"], m4["id"]]
    assert [m["id"] for m in _query([("has_reply", "false")])["messages"]] == [m1["id"], m3["id"]]

    # seq_min / seq_max
    assert [m["id"] for m in _query([("seq_min", "2"), ("seq_max", "3")])["messages"]] == [
        m2["id"],
        m3["id"],
    ]

    # after / before timestamps
    p_time = _query([("after", str(m2["createdAt"])), ("before", str(m4["createdAt"]))])
    assert [m["id"] for m in p_time["messages"]] == [m2["id"], m3["id"]]

    # around_seq pagination
    p_around = _query([("around_seq", "2"), ("limit", "2")])
    assert [m["seq"] for m in p_around["messages"]] == [2, 3]
    assert p_around["hasMore"] is True
    assert p_around["nextBeforeSeq"] == 2
    assert p_around["hasNewer"] is True
    assert p_around["nextAfterSeq"] == 3

    # Validation errors: mutually exclusive cursors, seq_min > seq_max, after >= before, bad limit
    for bad_qs in (
        "before_seq=3&around_seq=2",
        "before_seq=3&after_seq=1",
        "seq_min=5&seq_max=2",
        f"after={urllib.parse.quote(str(m3['createdAt']))}&before={urllib.parse.quote(str(m2['createdAt']))}",
        "limit=0",
        "limit=201",
    ):
        _assert_error(
            core_server,
            "GET",
            f"/api/channel/{channel_id}/message?{bad_qs}",
            expected_status=422,
            expected_code="validation_error",
        )


def test_delete_message_and_publication_replay_guards(
    core_server: LiveServer, tmp_path: Path
) -> None:
    room_id, channel_id = _create_room(
        core_server, tmp_path / f"ws-del-{uuid4().hex[:6]}", name="Delete Pub Room"
    )
    bot_a = _add_bound_agent(core_server, room_id, channel_id, name="BotA")
    bot_b = _add_bound_agent(core_server, room_id, channel_id, name="BotB")

    pub_id = f"pub-{uuid4().hex[:8]}"
    created = _api_json(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/message",
        expected_status=201,
        body={
            "publicationId": pub_id,
            "content": "  Exact content  ",
            "mentionedMemberIds": [bot_a],
        },
    )

    # Identical replay succeeds idempotently (Python returns 201, Rust returns 200)
    replay_status, _hdrs, replay_raw = _api_request(
        core_server.url,
        "POST",
        f"/api/channel/{channel_id}/message",
        body={
            "publicationId": pub_id,
            "content": "Exact content",
            "mentionedMemberIds": [bot_a, bot_a],
        },
    )
    assert replay_status in {200, 201}, f"unexpected replay status {replay_status}: {replay_raw!r}"
    replayed = json.loads(replay_raw.decode("utf-8"))
    assert replayed["id"] == created["id"]
    assert replayed["seq"] == created["seq"]

    # Conflicting content or targets -> 409 publication_id_conflict
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/message",
        expected_status=409,
        expected_code="publication_id_conflict",
        body={
            "publicationId": pub_id,
            "content": "Different content",
            "mentionedMemberIds": [bot_a],
        },
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/message",
        expected_status=409,
        expected_code="publication_id_conflict",
        body={
            "publicationId": pub_id,
            "content": "Exact content",
            "mentionedMemberIds": [bot_b],
        },
    )

    # GET publication succeeds while active
    fetched_pub = _api_json(
        core_server,
        "GET",
        f"/api/channel/{channel_id}/publication/{pub_id}",
        expected_status=200,
    )
    assert fetched_pub["id"] == created["id"]

    # DELETE /message/{id} returns 204 No Content with empty body
    status, _hdrs, raw = _api_request(
        core_server.url,
        "DELETE",
        f"/api/channel/{channel_id}/message/{created['id']}",
    )
    assert status == 204
    assert raw == b""

    # Message hidden, publication returns 404, replay returns 409 publication_cleared
    _assert_error(
        core_server,
        "GET",
        f"/api/channel/{channel_id}/message/{created['id']}",
        expected_status=404,
        expected_code="message_not_found",
    )
    _assert_error(
        core_server,
        "GET",
        f"/api/channel/{channel_id}/publication/{pub_id}",
        expected_status=404,
        expected_code="publication_not_found",
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{channel_id}/message",
        expected_status=409,
        expected_code="publication_cleared",
        body={
            "publicationId": pub_id,
            "content": "Exact content",
            "mentionedMemberIds": [bot_a],
        },
    )

    # Events contain message_deleted for the deleted message
    events = _api_json(
        core_server,
        "GET",
        f"/api/channel/{channel_id}/event?after_event_id=0",
        expected_status=200,
    )
    assert any(
        ev["kind"] == "message_deleted" and ev["entityId"] == created["id"]
        for ev in events["events"]
    )

    # Deleting a non-existent or already-deleted message -> 404 message_not_found
    _assert_error(
        core_server,
        "DELETE",
        f"/api/channel/{channel_id}/message/{created['id']}",
        expected_status=404,
        expected_code="message_not_found",
    )

    # Archived channel blocks DELETE /message/{id} with 409 channel_archived
    ch2 = _create_channel(core_server, room_id, name="ArchiveDel")
    ch2_id = str(ch2["id"])
    ch2_bot = _add_bound_agent(core_server, room_id, ch2_id, name="ArchBot")
    ch2_msg = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch2_id}/message",
        expected_status=201,
        body={
            "publicationId": f"pub-{uuid4().hex[:8]}",
            "content": "Archive test message",
            "mentionedMemberIds": [ch2_bot],
        },
    )
    _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch2_id}/archive",
        expected_status=200,
        body={"closeSession": False},
    )
    _assert_error(
        core_server,
        "DELETE",
        f"/api/channel/{ch2_id}/message/{ch2_msg['id']}",
        expected_status=409,
        expected_code="channel_archived",
    )


def test_queue_list_active_delivery_pagination_and_total_messages(
    core_server: LiveServer, tmp_path: Path
) -> None:
    room_id, channel_id = _create_room(
        core_server, tmp_path / f"ws-queue-{uuid4().hex[:6]}", name="Queue Room"
    )
    # Use external (pull-mode) members so the background push dispatcher never claims or
    # overwrites these synthetic deliveries while the test asserts queue pagination.
    bot_a = _add_bound_agent(core_server, room_id, channel_id, name="BotA", hosting_mode="external")
    bot_b = _add_bound_agent(core_server, room_id, channel_id, name="BotB", hosting_mode="external")

    published: list[dict[str, Any]] = []
    for idx, target in enumerate([bot_a, bot_b, bot_a, bot_a], start=1):
        msg = _api_json(
            core_server,
            "POST",
            f"/api/channel/{channel_id}/message",
            expected_status=201,
            body={
                "publicationId": f"qpub-{idx}-{uuid4().hex[:6]}",
                "content": f"Queue item {idx}",
                "mentionedMemberIds": [target],
            },
        )
        published.append(msg)

    # Pin delivery statuses deterministically in SQLite so the live dispatcher cannot race:
    # seq 1, 2, 4 -> 'queued' (active), seq 3 -> 'received' (completed, excluded from queue)
    with sqlite3.connect(core_server.db_path) as conn:
        for msg, status in zip(published, ["queued", "queued", "received", "queued"], strict=True):
            conn.execute(
                """
                UPDATE deliveries
                SET status = ?, is_deleted = 0, deleted_at = NULL
                WHERE room_id = ? AND channel_id = ? AND message_id = ?
                """,
                (status, room_id, channel_id, msg["id"]),
            )
        conn.commit()

    page1 = _api_json(
        core_server,
        "GET",
        f"/api/channel/{channel_id}/queue?limit=2",
        expected_status=200,
    )
    assert page1["totalMessages"] == 3
    assert [m["seq"] for m in page1["messages"]] == [4, 2]
    assert page1["hasMore"] is True
    assert page1["nextBeforeSeq"] == 2

    page2 = _api_json(
        core_server,
        "GET",
        f"/api/channel/{channel_id}/queue?limit=2&before_seq={page1['nextBeforeSeq']}",
        expected_status=200,
    )
    assert page2["totalMessages"] == 3
    assert [m["seq"] for m in page2["messages"]] == [1]
    assert page2["hasMore"] is False
    assert page2["nextBeforeSeq"] is None

    # Scoped to bot_a: seq 4 and seq 1 (seq 2 is for bot_b, seq 3 is received)
    scoped = _api_json(
        core_server,
        "GET",
        f"/api/channel/{channel_id}/queue?member_id={bot_a}&limit=10",
        expected_status=200,
    )
    assert scoped["totalMessages"] == 2
    assert [m["seq"] for m in scoped["messages"]] == [4, 1]
    assert scoped["hasMore"] is False
    assert scoped["nextBeforeSeq"] is None

    # Unknown member_id -> 404 member_not_found
    _assert_error(
        core_server,
        "GET",
        f"/api/channel/{channel_id}/queue?member_id=no-such-member",
        expected_status=404,
        expected_code="member_not_found",
    )


def test_patch_room_workspace_path_conflict_and_validation(
    core_server: LiveServer, tmp_path: Path
) -> None:
    repo_a = tmp_path / f"repo-a-{uuid4().hex[:6]}"
    _init_git_repo(repo_a)
    room_a_id, _ = _create_room(core_server, repo_a, name="Room A")
    wt_ch = _create_channel(
        core_server,
        room_a_id,
        name="WT Conflict",
        use_worktree=True,
        worktree_name=f"wt-{uuid4().hex[:6]}",
    )
    wt_path = str(wt_ch["workingPath"])

    dir_b = tmp_path / f"dir-b-{uuid4().hex[:6]}"
    dir_c = tmp_path / f"dir-c-{uuid4().hex[:6]}"
    dir_c.mkdir(parents=True, exist_ok=True)
    room_b_id, _ = _create_room(core_server, dir_b, name="Room B")

    # 1. Relative path -> 422 workspace_path_not_absolute
    _assert_error(
        core_server,
        "PATCH",
        f"/api/room/{room_b_id}",
        expected_status=422,
        expected_code="workspace_path_not_absolute",
        body={"name": "Room B", "workspacePath": "relative/subpath"},
    )

    # 2. Collision with another room's workspacePath -> 409 workspace_room_exists
    _assert_error(
        core_server,
        "PATCH",
        f"/api/room/{room_b_id}",
        expected_status=409,
        expected_code="workspace_room_exists",
        body={"name": "Room B", "workspacePath": str(repo_a)},
    )

    # 3. Collision with a worktree channel's workingPath -> 409 workspace_room_exists
    _assert_error(
        core_server,
        "PATCH",
        f"/api/room/{room_b_id}",
        expected_status=409,
        expected_code="workspace_room_exists",
        body={"name": "Room B", "workspacePath": wt_path},
    )

    # 4. Updating with own existing path succeeds
    same_updated = _api_json(
        core_server,
        "PATCH",
        f"/api/room/{room_b_id}",
        expected_status=200,
        body={"name": "Room B Same", "workspacePath": str(dir_b)},
    )
    assert same_updated["name"] == "Room B Same"

    # 5. Updating to a fresh unused absolute path succeeds
    moved = _api_json(
        core_server,
        "PATCH",
        f"/api/room/{room_b_id}",
        expected_status=200,
        body={"name": "Room B Moved", "workspacePath": str(dir_c)},
    )
    assert moved["name"] == "Room B Moved"
    assert Path(moved["workspacePath"]).name == dir_c.name
