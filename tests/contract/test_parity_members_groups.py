from __future__ import annotations

import base64
import json
import sqlite3
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any
from uuid import uuid4

from contract.conftest import LiveServer

_PNG_1X1 = base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="
)


def _api_request(
    server: LiveServer,
    method: str,
    path: str,
    *,
    body: dict[str, object] | None = None,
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
    body: dict[str, object] | None = None,
    headers: dict[str, str] | None = None,
) -> Any:
    status, _hdrs, raw = _api_request(server, method, path, body=body, headers=headers)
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


def _create_room_with_channels(
    server: LiveServer,
    workspace: Path,
    channel_names: tuple[str, ...] = ("dev",),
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
    for name in channel_names:
        issued = _api_json(
            server,
            "POST",
            f"/api/room/{room_id}/channel/issue-id",
            expected_status=200,
        )
        cid = str(issued["channelId"])
        _api_json(
            server,
            "POST",
            f"/api/room/{room_id}/channel",
            expected_status=201,
            body={
                "channelId": cid,
                "name": name,
                "description": f"channel {name}",
                "useWorktree": False,
            },
        )
        channel_ids.append(cid)
    tree = _api_json(
        server,
        "GET",
        f"/api/channel/{channel_ids[0]}/member/tree",
        expected_status=200,
    )
    human = next(item for item in tree["members"] if item["kind"] == "human")
    return room_id, channel_ids, str(human["id"])


def _upload_image(server: LiveServer, channel_id: str) -> dict[str, Any]:
    boundary = f"----ConfluaParity{uuid4().hex}"
    payload = (
        (
            f"--{boundary}\r\n"
            'Content-Disposition: form-data; name="file"; filename="pixel.png"\r\n'
            "Content-Type: image/png\r\n\r\n"
        ).encode()
        + _PNG_1X1
        + f"\r\n--{boundary}--\r\n".encode()
    )
    status, _hdrs, raw = _api_request(
        server,
        "POST",
        f"/api/channel/{channel_id}/image",
        raw_body=payload,
        headers={"Content-Type": f"multipart/form-data; boundary={boundary}"},
    )
    assert status == 201, f"image upload failed: status={status} body={raw!r}"
    uploaded: dict[str, Any] = json.loads(raw.decode("utf-8"))
    return uploaded


def test_member_tree_sorting_group_node_projection_and_corrupt_tree_parity(
    core_server: LiveServer,
) -> None:
    workspace = core_server.root / f"ws-tree-{uuid4().hex[:8]}"
    room_id, [ch1, ch_corrupt], _human_id = _create_room_with_channels(
        core_server, workspace, ("tree-main", "tree-corrupt")
    )

    # POST /member/group returns exact MemberGroupNode keys (no roomId/channelId/deletedAt)
    g_zeta = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/group",
        expected_status=201,
        body={"name": "Zeta"},
    )
    assert set(g_zeta.keys()) == {"id", "name", "parentGroupId"}
    gz_id = str(g_zeta["id"])

    # snake_case alias parent_group_id works on POST and PATCH
    g_alpha = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/group",
        expected_status=201,
        body={"name": "Alpha", "parent_group_id": gz_id},
    )
    assert set(g_alpha.keys()) == {"id", "name", "parentGroupId"}
    assert g_alpha["parentGroupId"] == gz_id
    ga_id = str(g_alpha["id"])

    g_alpha_upd = _api_json(
        core_server,
        "PATCH",
        f"/api/channel/{ch1}/member/group/{ga_id}",
        expected_status=200,
        body={"name": "Alpha"},
    )
    assert set(g_alpha_upd.keys()) == {"id", "name", "parentGroupId"}

    # Validation edge cases -> 422 validation_error
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/group",
        expected_status=422,
        expected_code="validation_error",
        body={"name": "EmptyParent", "parentGroupId": ""},
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/group",
        expected_status=422,
        expected_code="validation_error",
        body={"name": "x" * 81},
    )
    _assert_error(
        core_server,
        "PATCH",
        f"/api/channel/{ch1}/member/group/{ga_id}",
        expected_status=422,
        expected_code="validation_error",
        body={"name": None},
    )
    _assert_error(
        core_server,
        "DELETE",
        f"/api/channel/{ch1}/member/group/{ga_id}?confirm_contents=notabool",
        expected_status=422,
        expected_code="validation_error",
    )

    # POST /member trims leading/trailing whitespace/control chars, accepts snake_case group_id,
    # and always includes channelId: null
    m_zed = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member",
        expected_status=201,
        body={"name": " \tZed\n", "group_id": ga_id},
    )
    assert m_zed["name"] == "Zed"
    assert m_zed["groupId"] == ga_id
    assert "channelId" in m_zed and m_zed["channelId"] is None
    assert m_zed["activitySource"] == "unknown"

    _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member",
        expected_status=201,
        body={"name": "Amy"},
    )

    # GET /member/tree projects MemberGroupNode and sorts groups & members by (name, id)
    tree = _api_json(
        core_server,
        "GET",
        f"/api/channel/{ch1}/member/tree",
        expected_status=200,
    )
    assert [g["name"] for g in tree["groups"]] == ["Alpha", "Zeta"]
    for g in tree["groups"]:
        assert set(g.keys()) == {"id", "name", "parentGroupId"}
    assert [m["name"] for m in tree["members"]] == ["Amy", "Zed", "用户"]

    # Corrupt member tree (member pointing to nonexistent group) -> 409 member_tree_corrupt
    m_bad = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch_corrupt}/member",
        expected_status=201,
        body={"name": "Orphan"},
    )
    with sqlite3.connect(core_server.db_path) as conn:
        conn.execute(
            (
                "UPDATE members SET group_id = 'missing-group-id' "
                "WHERE room_id = ? AND channel_id = ? AND id = ?"
            ),
            (room_id, ch_corrupt, m_bad["id"]),
        )
        conn.commit()
    _assert_error(
        core_server,
        "GET",
        f"/api/channel/{ch_corrupt}/member/tree",
        expected_status=409,
        expected_code="member_tree_corrupt",
    )


def test_member_remove_session_close_null_metadata_scope_and_bind_guards_parity(
    core_server: LiveServer,
) -> None:
    workspace = core_server.root / f"ws-bind-{uuid4().hex[:8]}"
    room_id, [ch1, ch2, ch_arch], human_id = _create_room_with_channels(
        core_server, workspace, ("c1", "c2", "c-arch")
    )

    m1 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member",
        expected_status=201,
        body={"name": "AgentOne"},
    )
    m1_id = str(m1["id"])
    m_unbound = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member",
        expected_status=201,
        body={"name": "UnboundOne"},
    )
    m_unbound_id = str(m_unbound["id"])
    m2 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch2}/member",
        expected_status=201,
        body={"name": "AgentTwo"},
    )
    m2_id = str(m2["id"])
    m2_extra = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch2}/member",
        expected_status=201,
        body={"name": "Ch2OnlyAgent"},
    )
    m2_extra_id = str(m2_extra["id"])
    m_arch = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch_arch}/member",
        expected_status=201,
        body={"name": "ArchAgent"},
    )
    m_arch_id = str(m_arch["id"])

    sid_shared = str(uuid4())
    sid_ch2_only = str(uuid4())
    core_server.bind_test_session(
        room_id=room_id,
        channel_id=ch1,
        member_id=m1_id,
        session_id=sid_shared,
        runtime="codex",
    )
    core_server.bind_test_session(
        room_id=room_id,
        channel_id=ch2,
        member_id=m2_id,
        session_id=sid_shared,
        runtime="codex",
    )
    core_server.bind_test_session(
        room_id=room_id,
        channel_id=ch2,
        member_id=m2_extra_id,
        session_id=sid_ch2_only,
        runtime="codex",
    )
    core_server.bind_test_session(
        room_id=room_id,
        channel_id=ch_arch,
        member_id=m_arch_id,
        session_id=sid_shared,
        runtime="codex",
    )
    _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch_arch}/archive",
        expected_status=200,
        body={"closeSession": False},
    )

    # POST /bind guards: human -> 409, invalid UUID -> 422, extra field -> 422,
    # missing live session -> 503
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/{human_id}/bind",
        expected_status=409,
        expected_code="human_member_bind_forbidden",
        body={"sessionId": str(uuid4())},
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/{m_unbound_id}/bind",
        expected_status=422,
        expected_code="session_id_invalid",
        body={"sessionId": "not-a-uuid"},
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/{m_unbound_id}/bind",
        expected_status=422,
        expected_code="validation_error",
        body={"sessionId": str(uuid4()), "provider": "openai"},
    )
    prev_prefs = _api_json(core_server, "GET", "/api/preferences", expected_status=200)
    prev_codex_path = str(
        ((prev_prefs.get("agents") or {}).get("codex") or {}).get("path") or "codex"
    )
    missing_codex = str(core_server.root / f"missing-codex-{uuid4().hex[:8]}")
    try:
        _api_json(
            core_server,
            "PATCH",
            "/api/preferences",
            expected_status=200,
            body={"agents": {"codex": {"path": missing_codex}}},
        )
        _assert_error(
            core_server,
            "POST",
            f"/api/channel/{ch1}/member/{m_unbound_id}/bind",
            expected_status=503,
            expected_code="session_metadata_unavailable",
            body={"sessionId": str(uuid4()), "runtime": "codex"},
        )

        # POST /member/add(existing): invalid UUID -> 422; DB-only session -> 503
        _assert_error(
            core_server,
            "POST",
            f"/api/channel/{ch1}/member/add",
            expected_status=422,
            expected_code="session_id_invalid",
            body={"name": "BadUuid", "session": {"kind": "existing", "id": "not-a-uuid"}},
        )
        _assert_error(
            core_server,
            "POST",
            f"/api/channel/{ch1}/member/add",
            expected_status=503,
            expected_code="session_metadata_unavailable",
            body={
                "name": "DbOnlyNoFallback",
                "session": {"kind": "existing", "id": sid_ch2_only, "runtime": "codex"},
            },
        )
    finally:
        _api_json(
            core_server,
            "PATCH",
            "/api/preferences",
            expected_status=200,
            body={"agents": {"codex": {"path": prev_codex_path}}},
        )

    # POST /member/{id}/remove: invalid expectedSessionId -> 422 session_id_invalid
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/{m1_id}/remove",
        expected_status=422,
        expected_code="session_id_invalid",
        body={"closeSession": False, "expectedSessionId": "bad-uuid"},
    )

    # POST /member/{id}/remove with closeSession=false MUST return explicit
    # "sessionClose": null and "channelId": null
    removed_unbound = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/{m_unbound_id}/remove",
        expected_status=200,
        body={"close_session": False},
    )
    assert "sessionClose" in removed_unbound and removed_unbound["sessionClose"] is None
    assert "channelId" in removed_unbound and removed_unbound["channelId"] is None

    # Metadata scoping: ch1 metadata.sessions must NOT contain sid_ch2_only,
    # and joinedChannels for sid_shared must exclude archived ch_arch
    ch1_sessions = removed_unbound["metadata"]["sessions"]
    assert [s["id"] for s in ch1_sessions] == [sid_shared]
    joined_ids = [c["id"] for c in ch1_sessions[0]["joinedChannels"]]
    assert joined_ids == [ch1, ch2]

    # POST /unbind returns channelId: null, sessionId: null; second unbind -> 409 member_not_bound
    unbound = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/{m1_id}/unbind",
        expected_status=200,
    )
    assert "channelId" in unbound and unbound["channelId"] is None
    assert unbound["sessionId"] is None
    assert unbound["presence"] == "unknown"
    assert unbound["activitySource"] == "member"

    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/{m1_id}/unbind",
        expected_status=409,
        expected_code="member_not_bound",
    )


def test_member_catalog_and_context_full_contract_parity(
    core_server: LiveServer,
) -> None:
    workspace = core_server.root / f"ws-ctx-{uuid4().hex[:8]}"
    room_id, [ch1, ch_arch], human_id = _create_room_with_channels(
        core_server, workspace, ("ctx-main", "ctx-arch")
    )
    _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch_arch}/archive",
        expected_status=200,
        body={"closeSession": False},
    )

    agent_a = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member",
        expected_status=201,
        body={"name": "AgentA"},
    )
    agent_a_id = str(agent_a["id"])
    agent_b = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member",
        expected_status=201,
        body={"name": "AgentB"},
    )
    agent_b_id = str(agent_b["id"])

    sid_a = str(uuid4())
    sid_b = str(uuid4())
    sid_outsider = str(uuid4())
    core_server.bind_test_session(
        room_id=room_id,
        channel_id=ch1,
        member_id=agent_a_id,
        session_id=sid_a,
        runtime="codex",
    )
    core_server.bind_test_session(
        room_id=room_id,
        channel_id=ch1,
        member_id=agent_b_id,
        session_id=sid_b,
        runtime="codex",
    )

    # GET /catalog: outsider X-Conflua-Session-Id -> 404 session_not_joined
    _assert_error(
        core_server,
        "GET",
        f"/api/channel/{ch1}/member/{agent_a_id}/catalog",
        expected_status=404,
        expected_code="session_not_joined",
        headers={"X-Conflua-Session-Id": sid_outsider},
    )

    catalog = _api_json(
        core_server,
        "GET",
        f"/api/channel/{ch1}/member/{agent_a_id}/catalog",
        expected_status=200,
        headers={"X-Conflua-Session-Id": sid_a},
    )
    assert set(catalog.keys()) == {
        "channelId",
        "workingPath",
        "roomId",
        "roomName",
        "roomDescription",
        "workspacePath",
        "memberId",
        "members",
    }
    assert catalog["channelId"] == ch1
    assert catalog["roomId"] == room_id
    assert catalog["memberId"] == agent_a_id
    for item in catalog["members"]:
        assert set(item.keys()) == {"id", "kind", "name", "groupId"}

    # Upload an image and publish 4 messages (seq 2 is ONLY visible to human & agent_b)
    uploaded = _upload_image(core_server, ch1)
    img_url = str(uploaded["url"])

    msg1 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch1}/message",
        expected_status=201,
        body={
            "publicationId": f"pub-1-{uuid4().hex}",
            "content": f"hello A ![pic]({img_url})",
            "mentionedMemberIds": [agent_a_id],
        },
    )
    msg2 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch1}/message",
        expected_status=201,
        body={
            "publicationId": f"pub-2-{uuid4().hex}",
            "content": "private to B",
            "mentionedMemberIds": [agent_b_id],
        },
    )
    _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/{agent_a_id}/message",
        expected_status=201,
        body={
            "publicationId": f"pub-3-{uuid4().hex}",
            "content": "reply from A",
            "mentionedMemberIds": [human_id],
        },
        headers={"X-Conflua-Session-Id": sid_a},
    )
    _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch1}/message",
        expected_status=201,
        body={
            "publicationId": f"pub-4-{uuid4().hex}",
            "content": "followup for A",
            "mentionedMemberIds": [agent_a_id],
        },
    )

    # POST /context visibility isolation: agent_a cannot read msg2 by seq OR by id
    # -> 404 message_not_visible
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/{agent_a_id}/context",
        expected_status=404,
        expected_code="message_not_visible",
        body={"messageSeq": msg2["seq"]},
        headers={"X-Conflua-Session-Id": sid_a},
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/{agent_a_id}/context",
        expected_status=404,
        expected_code="message_not_visible",
        body={"messageId": msg2["id"]},
        headers={"X-Conflua-Session-Id": sid_a},
    )

    # Validation, caller, archived, and missing member guards
    invalid_bodies: tuple[dict[str, object], ...] = (
        {"messageId": msg1["id"], "messageSeq": 1},
        {"messageId": msg1["id"], "keyword": "hello"},
        {"beforeSeq": 4, "afterSeq": 0},
        {"limit": 0},
        {"limit": 201},
        {"keyword": "   "},
    )
    for invalid_body in invalid_bodies:
        _assert_error(
            core_server,
            "POST",
            f"/api/channel/{ch1}/member/{agent_a_id}/context",
            expected_status=422,
            expected_code="validation_error",
            body=invalid_body,
            headers={"X-Conflua-Session-Id": sid_a},
        )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/{agent_a_id}/context",
        expected_status=422,
        expected_code="validation_error",
        body={"limit": 10},
        headers={"X-Conflua-Session-Id": sid_a, "X-Conflua-Image-Paths": "invalid"},
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/{agent_a_id}/context",
        expected_status=404,
        expected_code="session_not_joined",
        body={"limit": 10},
        headers={"X-Conflua-Session-Id": sid_outsider},
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch_arch}/member/{agent_a_id}/context",
        expected_status=409,
        expected_code="channel_archived",
        body={"limit": 10},
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/missing-member/context",
        expected_status=404,
        expected_code="member_not_found",
        body={"limit": 10},
    )

    # Forward pagination (after_seq=0, limit=2) returns earliest 2 visible messages [seq 1, seq 3]
    # with exact ContextResult & ContextMessage schema and X-Conflua-Image-Paths: local rewrite
    fwd = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/{agent_a_id}/context",
        expected_status=200,
        body={"after_seq": 0, "limit": 2},
        headers={"X-Conflua-Session-Id": sid_a, "X-Conflua-Image-Paths": "local"},
    )
    assert set(fwd.keys()) == {
        "queryId",
        "messages",
        "hasMore",
        "nextBeforeSeq",
        "nextAfterSeq",
    }
    assert isinstance(fwd["queryId"], str) and fwd["queryId"]
    assert fwd["hasMore"] is True
    assert fwd["nextBeforeSeq"] is None
    assert fwd["nextAfterSeq"] == 3
    assert [m["seq"] for m in fwd["messages"]] == [1, 3]
    assert img_url not in fwd["messages"][0]["content"]
    expected_msg_keys = {
        "id",
        "seq",
        "senderId",
        "senderName",
        "content",
        "capabilities",
        "mentionedMemberIds",
        "mentionedGroupIds",
        "groupMentions",
        "replyToMessageId",
        "createdAt",
    }
    for msg in fwd["messages"]:
        assert set(msg.keys()) == expected_msg_keys

    # Backward pagination (beforeSeq=4, limit=1) returns [seq 3] with nextBeforeSeq=3
    bwd = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/{agent_a_id}/context",
        expected_status=200,
        body={"beforeSeq": 4, "limit": 1},
        headers={"X-Conflua-Session-Id": sid_a},
    )
    assert bwd["hasMore"] is True
    assert bwd["nextBeforeSeq"] == 3
    assert bwd["nextAfterSeq"] is None
    assert [m["seq"] for m in bwd["messages"]] == [3]

    # Empty result -> queryId is None, hasMore is False
    empty = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch1}/member/{agent_a_id}/context",
        expected_status=200,
        body={"keyword": "does-not-exist-anywhere"},
        headers={"X-Conflua-Session-Id": sid_a},
    )
    assert empty["queryId"] is None
    assert empty["hasMore"] is False
    assert empty["messages"] == []
    assert empty["nextBeforeSeq"] is None
    assert empty["nextAfterSeq"] is None
