"""Dual-backend contract parity tests for W4 (messages, queues, and channel tasks)."""

from __future__ import annotations

import json
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path
from typing import Any
from uuid import UUID, uuid4

from contract.conftest import LiveServer

_PNG_1X1 = (
    b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01\x00\x00\x00\x01"
    b"\x08\x06\x00\x00\x00\x1f\x15\xc4\x89\x00\x00\x00\nIDATx\x9cc\x00\x01"
    b"\x00\x00\x05\x00\x01\r\n-\xb4\x00\x00\x00\x00IEND\xaeB`\x82"
)


def _build_multipart(
    field: str, filename: str, content_type: str, payload: bytes
) -> tuple[str, bytes]:
    boundary = f"----ConfluaParity{uuid4().hex[:12]}"
    body = (
        (
            f"--{boundary}\r\n"
            f'Content-Disposition: form-data; name="{field}"; filename="{filename}"\r\n'
            f"Content-Type: {content_type}\r\n\r\n"
        ).encode()
        + payload
        + f"\r\n--{boundary}--\r\n".encode()
    )
    return f"multipart/form-data; boundary={boundary}", body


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
    req_headers: dict[str, str] = dict(headers or {})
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
    raw_body: bytes | None = None,
    headers: dict[str, str] | None = None,
) -> Any:
    status, _hdrs, raw = _api_request(
        server.url, method, path, body=body, raw_body=raw_body, headers=headers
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
    body: dict[str, object] | None = None,
    raw_body: bytes | None = None,
    headers: dict[str, str] | None = None,
) -> dict[str, Any]:
    payload = _api_json(
        server,
        method,
        path,
        expected_status=expected_status,
        body=body,
        raw_body=raw_body,
        headers=headers,
    )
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


def _add_bound_agent(
    server: LiveServer,
    room_id: str,
    channel_id: str,
    *,
    name: str,
    session_id: str | None = None,
) -> tuple[str, str]:
    created = _api_json(
        server,
        "POST",
        f"/api/channel/{channel_id}/member",
        expected_status=201,
        body={"name": name},
    )
    member_id = str(created["id"])
    sid = session_id or str(uuid4())
    server.bind_test_session(
        room_id=room_id,
        channel_id=channel_id,
        member_id=member_id,
        session_id=sid,
        name=f"session-{name}",
    )
    return member_id, sid


def _human_member_id(server: LiveServer, channel_id: str) -> str:
    tree = _api_json(server, "GET", f"/api/channel/{channel_id}/member/tree", expected_status=200)
    return str(next(m["id"] for m in tree["members"] if m["kind"] == "human"))


def test_messages_image_paths_caller_guard_and_publish_validations_parity(
    core_server: LiveServer, tmp_path: Path
) -> None:
    room_id, ch_id = _create_room(
        core_server, tmp_path / f"ws-w4-msg-{uuid4().hex[:6]}", name="W4 Msg Room"
    )
    human_id = _human_member_id(core_server, ch_id)
    bot_id, bot_sid = _add_bound_agent(core_server, room_id, ch_id, name="BotA")

    # P0-2: Unjoined caller session rejected with 404 session_not_joined on collaborative endpoints
    unjoined_hdr = {"X-Conflua-Session-Id": str(uuid4())}
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/message",
        expected_status=404,
        expected_code="session_not_joined",
        body={
            "publicationId": f"pub-{uuid4().hex[:8]}",
            "content": "hello",
            "mentionedMemberIds": [bot_id],
        },
        headers=unjoined_hdr,
    )
    _assert_error(
        core_server,
        "GET",
        f"/api/channel/{ch_id}/queue",
        expected_status=404,
        expected_code="session_not_joined",
        headers=unjoined_hdr,
    )
    _assert_error(
        core_server,
        "DELETE",
        f"/api/channel/{ch_id}/queue",
        expected_status=404,
        expected_code="session_not_joined",
        headers=unjoined_hdr,
    )
    _assert_error(
        core_server,
        "GET",
        f"/api/channel/{ch_id}/publication/nonexistent",
        expected_status=404,
        expected_code="session_not_joined",
        headers=unjoined_hdr,
    )
    # Read-only management message endpoints stay accessible cross-channel without joining
    _api_json(
        core_server,
        "GET",
        f"/api/channel/{ch_id}/message",
        expected_status=200,
        headers=unjoined_hdr,
    )

    # P1-1: Unknown field, missing/invalid publicationId, blank content, too long content
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/message",
        expected_status=422,
        expected_code="validation_error",
        body={
            "publicationId": "pub-extra",
            "content": "hello",
            "mentionedMemberIds": [bot_id],
            "unknownField": 123,
        },
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/message",
        expected_status=422,
        expected_code="validation_error",
        body={"content": "hello", "mentionedMemberIds": [bot_id]},
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/message",
        expected_status=422,
        expected_code="validation_error",
        body={"publicationId": "bad pub!", "content": "hello", "mentionedMemberIds": [bot_id]},
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/message",
        expected_status=422,
        expected_code="validation_error",
        body={"publicationId": "pub-blank", "content": "   ", "mentionedMemberIds": [bot_id]},
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/message",
        expected_status=422,
        expected_code="message_too_long",
        body={
            "publicationId": "pub-toolong",
            "content": "x" * 6001,
            "mentionedMemberIds": [bot_id],
        },
    )

    # P1-2: Human self-mention, invalid member, invalid group, agent self-only no_other_recipients
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/message",
        expected_status=422,
        expected_code="self_recipient_forbidden",
        body={
            "publicationId": "pub-self",
            "content": "hi",
            "mentionedMemberIds": [human_id, bot_id],
        },
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/message",
        expected_status=422,
        expected_code="message_member_not_found",
        body={
            "publicationId": "pub-badmem",
            "content": "hi",
            "mentionedMemberIds": ["nonexistent-member"],
        },
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/message",
        expected_status=404,
        expected_code="member_group_not_found",
        body={
            "publicationId": "pub-badgrp",
            "content": "hi",
            "mentionedGroupIds": ["nonexistent-group"],
        },
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/member/{bot_id}/message",
        expected_status=422,
        expected_code="no_other_recipients",
        body={
            "publicationId": "pub-agent-self",
            "content": "hi",
            "mentionedMemberIds": [bot_id],
        },
        headers={"X-Conflua-Session-Id": bot_sid},
    )

    # P1-3: Reply validation (seq <= 0 -> 422 validation_error,
    # missing seq/id -> 422 reply_message_not_found)
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/message",
        expected_status=422,
        expected_code="validation_error",
        body={
            "publicationId": "pub-rseq0",
            "content": "hi",
            "mentionedMemberIds": [bot_id],
            "replyToMessageSeq": 0,
        },
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/message",
        expected_status=422,
        expected_code="reply_message_not_found",
        body={
            "publicationId": "pub-rseq-miss",
            "content": "hi",
            "mentionedMemberIds": [bot_id],
            "replyToMessageSeq": 999,
        },
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/message",
        expected_status=422,
        expected_code="reply_message_not_found",
        body={
            "publicationId": "pub-rid-miss",
            "content": "hi",
            "mentionedMemberIds": [bot_id],
            "replyToMessageId": "missing-msg-id",
        },
    )

    # P1-4: Inline skill must match capability reference
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/message",
        expected_status=422,
        expected_code="validation_error",
        body={
            "publicationId": "pub-skill-miss",
            "content": "Use [Deploy](skill:deploy_v1)",
            "mentionedMemberIds": [bot_id],
        },
    )

    # P0-1: Upload image and verify X-Conflua-Image-Paths: local & invalid header rejection
    ct, mp_body = _build_multipart("file", "dot.png", "image/png", _PNG_1X1)
    uploaded = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/image",
        expected_status=201,
        raw_body=mp_body,
        headers={"Content-Type": ct},
    )
    img_url = str(uploaded["url"])

    _assert_error(
        core_server,
        "GET",
        f"/api/channel/{ch_id}/message",
        expected_status=422,
        expected_code="validation_error",
        headers={"X-Conflua-Image-Paths": "invalid_mode"},
    )

    pub_id = f"pub-img-{uuid4().hex[:8]}"
    created = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/message",
        expected_status=201,
        body={
            "publication_id": pub_id,
            "content": (
                f"See ![pic]({img_url}) and [Deploy](skill:deploy_v1) "
                f"and `![inline]({img_url})` and \\![esc]({img_url})"
            ),
            "mentioned_member_ids": [bot_id],
            "capabilities": [
                {"type": "skill", "id": "deploy_v1", "name": "  Deploy  "},
                {"type": "skill", "id": "deploy_v1", "name": "Duplicate"},
            ],
        },
        headers={"X-Conflua-Image-Paths": "local"},
    )
    assert len(created["capabilities"]) == 1
    assert created["capabilities"][0]["name"] == "Deploy"
    # Inline image outside code/escape was rewritten away from /api/channel/...
    assert f"![pic]({img_url})" not in created["content"]
    assert f"`![inline]({img_url})`" in created["content"]
    assert f"\\![esc]({img_url})" in created["content"]
    # Delivery clientMessageId is valid UUID & initial delivery event was recorded
    assert len(created["deliveries"]) == 1
    UUID(created["deliveries"][0]["clientMessageId"])
    events = _api_json(
        core_server, "GET", f"/api/channel/{ch_id}/event?after_event_id=0", expected_status=200
    )
    event_kinds = [e["kind"] for e in events["events"]]
    assert "message" in event_kinds
    assert "delivery" in event_kinds

    msg_id = str(created["id"])
    msg_seq = int(created["seq"])

    # Verify local projection across read endpoints + snake_case /message/updates
    for path in (
        f"/api/channel/{ch_id}/message/{msg_id}",
        f"/api/channel/{ch_id}/message/by-seq/{msg_seq}",
        f"/api/channel/{ch_id}/publication/{pub_id}",
    ):
        projected = _api_json(
            core_server,
            "GET",
            path,
            expected_status=200,
            headers={"X-Conflua-Image-Paths": "local"},
        )
        assert f"![pic]({img_url})" not in projected["content"]

    updates = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/message/updates",
        expected_status=200,
        body={"message_ids": [msg_id]},
        headers={"X-Conflua-Image-Paths": "local"},
    )
    assert len(updates) == 1
    assert f"![pic]({img_url})" not in updates[0]["content"]

    # P1-8: Path & query parameter validation returns JSON 422 validation_error
    for bad_path in (
        f"/api/channel/{ch_id}/message/by-seq/0",
        f"/api/channel/{ch_id}/message/by-seq/abc",
        f"/api/channel/{ch_id}/message?limit=",
        f"/api/channel/{ch_id}/queue?limit=abc",
    ):
        _assert_error(
            core_server,
            "GET",
            bad_path,
            expected_status=422,
            expected_code="validation_error",
        )
    _assert_error(
        core_server,
        "DELETE",
        f"/api/channel/{ch_id}/queue?unknown_param=1",
        expected_status=422,
        expected_code="validation_error",
    )
    _assert_error(
        core_server,
        "DELETE",
        f"/api/channel/{ch_id}/queue?clear_codex=notabool",
        expected_status=422,
        expected_code="validation_error",
    )

    # P2-2: Non-ASCII term search matches itself in SQLite
    _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/message",
        expected_status=201,
        body={
            "publicationId": f"pub-uni-{uuid4().hex[:8]}",
            "content": "Café Éclair report",
            "mentionedMemberIds": [bot_id],
        },
    )
    qs = urllib.parse.urlencode([("term", "Éclair")])
    found = _api_json(core_server, "GET", f"/api/channel/{ch_id}/message?{qs}", expected_status=200)
    assert len(found["messages"]) == 1
    assert "Éclair" in found["messages"][0]["content"]


def test_tasks_caller_creator_validation_normalization_and_clear_null_parity(
    core_server: LiveServer, tmp_path: Path
) -> None:
    room_id, ch_id = _create_room(
        core_server, tmp_path / f"ws-w4-task-{uuid4().hex[:6]}", name="W4 Task Room"
    )
    human_id = _human_member_id(core_server, ch_id)
    bot_id, bot_sid = _add_bound_agent(core_server, room_id, ch_id, name="BotTask")

    # P0-2: Unjoined session rejected across task endpoints
    unjoined_hdr = {"X-Conflua-Session-Id": str(uuid4())}
    _assert_error(
        core_server,
        "GET",
        f"/api/channel/{ch_id}/task",
        expected_status=404,
        expected_code="session_not_joined",
        headers=unjoined_hdr,
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/task",
        expected_status=404,
        expected_code="session_not_joined",
        body={"title": "Blocked"},
        headers=unjoined_hdr,
    )

    # P0-2 + P1-9: Joined agent sets createdByMemberId to agent; blank description/note -> null
    t1 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/task",
        expected_status=201,
        body={
            "title": "Root Task",
            "description": "   ",
            "note": "",
            "status": "done",
        },
        headers={"X-Conflua-Session-Id": bot_sid},
    )
    assert t1["createdByMemberId"] == bot_id
    assert t1["description"] is None
    assert t1["note"] is None

    # No caller header -> createdByMemberId falls back to human; duplicate dependsOnTaskIds deduped
    t2 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/task",
        expected_status=201,
        body={
            "title": "Dependent Task",
            "depends_on_task_ids": [t1["id"], t1["id"]],
        },
    )
    assert t2["createdByMemberId"] == human_id
    assert t2["dependsOnTaskIds"] == [t1["id"]]

    # P1-9: Invalid ReferenceId returns 422 validation_error (not 404)
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/task",
        expected_status=422,
        expected_code="validation_error",
        body={"title": "BadRef", "assigneeMemberId": ""},
    )

    # P1-9 on PATCH: blank description/note normalized to null, duplicate deps deduped
    t2_patched = _api_json(
        core_server,
        "PATCH",
        f"/api/channel/{ch_id}/task/{t2['id']}",
        expected_status=200,
        body={
            "description": "  ",
            "note": "\t",
            "dependsOnTaskIds": [t1["id"], t1["id"]],
        },
    )
    assert t2_patched["description"] is None
    assert t2_patched["note"] is None
    assert t2_patched["dependsOnTaskIds"] == [t1["id"]]

    # P1-8: Invalid status, include_closed, by-seq <= 0 or non-int -> JSON 422 validation_error
    for bad_path in (
        f"/api/channel/{ch_id}/task?status=invalid",
        f"/api/channel/{ch_id}/task?include_closed=notabool",
        f"/api/channel/{ch_id}/task/by-seq/0",
        f"/api/channel/{ch_id}/task/by-seq/notanint",
    ):
        _assert_error(
            core_server,
            "GET",
            bad_path,
            expected_status=422,
            expected_code="validation_error",
        )

    # P1-11: POST /task/clear with {"statuses": null} -> 422 validation_error (does not clear)
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/task/clear",
        expected_status=422,
        expected_code="validation_error",
        body={"statuses": None},
    )
    listed = _api_json(core_server, "GET", f"/api/channel/{ch_id}/task", expected_status=200)
    assert len(listed["tasks"]) == 2

    # P2-4: Deleting t1 refreshes t2.updatedAt and removes t1 from t2.dependsOnTaskIds
    before_updated = t2_patched["updatedAt"]
    status, _hdrs, raw = _api_request(
        core_server.url, "DELETE", f"/api/channel/{ch_id}/task/{t1['id']}"
    )
    assert status == 204
    assert raw == b""
    t2_after = _api_json(
        core_server, "GET", f"/api/channel/{ch_id}/task/{t2['id']}", expected_status=200
    )
    assert t2_after["dependsOnTaskIds"] == []
    assert t2_after["updatedAt"] >= before_updated

    # P1-10: Patching deleted task t1 returns 404 task_not_found
    _assert_error(
        core_server,
        "PATCH",
        f"/api/channel/{ch_id}/task/{t1['id']}",
        expected_status=404,
        expected_code="task_not_found",
        body={"title": "Ghost"},
    )
