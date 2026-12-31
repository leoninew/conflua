from __future__ import annotations

import json
import sqlite3
import subprocess
import time
from pathlib import Path
from typing import Any
from uuid import uuid4

import pytest

from contract.conftest import (
    MCP_PROTOCOL_VERSION,
    ContractTarget,
    LiveServer,
    http_request,
    read_json_line,
    terminate_process,
)


def _api(
    server: LiveServer,
    method: str,
    path: str,
    *,
    body: dict[str, Any] | None = None,
    headers: dict[str, str] | None = None,
    timeout: float = 10.0,
) -> tuple[int, Any]:
    req_headers = dict(headers or {})
    raw_body: bytes | None = None
    if body is not None:
        raw_body = json.dumps(body).encode("utf-8")
        req_headers.setdefault("Content-Type", "application/json")
    status, text = http_request(
        f"{server.url}{path}",
        method=method,
        headers=req_headers,
        body=raw_body,
        timeout=timeout,
    )
    payload = json.loads(text) if text.strip() else None
    return status, payload


def _cli_json(
    target: ContractTarget,
    args: list[str],
    *,
    env: dict[str, str],
    cwd: Path,
    timeout: float = 30.0,
) -> Any:
    res = target.run([*args, "-o", "json"], env=env, cwd=cwd, timeout=timeout)
    assert res.returncode == 0, (
        f"CLI failed rc={res.returncode}, args={args}, stdout={res.stdout!r}, stderr={res.stderr!r}"
    )
    return json.loads(res.stdout)["data"]


def _send_mcp(proc: subprocess.Popen[str], msg: dict[str, object]) -> None:
    assert proc.stdin is not None
    proc.stdin.write(json.dumps(msg, separators=(",", ":")) + "\n")
    proc.stdin.flush()


def _call_mcp(
    proc: subprocess.Popen[str],
    req_id: int,
    name: str,
    arguments: dict[str, object],
) -> tuple[bool, dict[str, Any]]:
    _send_mcp(
        proc,
        {
            "jsonrpc": "2.0",
            "id": req_id,
            "method": "tools/call",
            "params": {"name": name, "arguments": arguments},
        },
    )
    resp = read_json_line(proc, timeout=20.0, label=f"MCP {name}")
    assert "error" not in resp, f"JSON-RPC error on {name}: {resp!r}"
    result = resp["result"]
    assert isinstance(result, dict)
    payload = json.loads(result["content"][0]["text"])
    return bool(result.get("isError", False)), payload


def _setup_room_and_channel(
    server: LiveServer,
    tmp_path: Path,
    *,
    channel_name: str = "ext-inbox",
) -> tuple[str, str, Path]:
    ws = tmp_path / f"ws-{uuid4().hex[:8]}"
    ws.mkdir(parents=True, exist_ok=True)
    status, room = _api(
        server,
        "POST",
        "/api/room",
        body={"name": f"room-{uuid4().hex[:6]}", "workspacePath": str(ws)},
    )
    assert status == 201, room
    room_id = str(room["id"])
    status, ch = _api(
        server,
        "POST",
        f"/api/room/{room_id}/channel",
        body={"name": channel_name, "useWorktree": False},
    )
    assert status == 201, ch
    return room_id, str(ch["id"]), ws


def _require_rust_target(contract_target: ContractTarget) -> None:
    if not contract_target.is_rust:
        pytest.skip("external session inbox delivery is Rust-only (Q1)")


def test_external_member_guards_and_delete_archive_safety(
    contract_target: ContractTarget,
    core_server: LiveServer,
    tmp_path: Path,
) -> None:
    _require_rust_target(contract_target)
    room_id, ch_id, _ws = _setup_room_and_channel(core_server, tmp_path)
    env = core_server.cli_env()

    lead_sid = str(uuid4())
    # 1. CLI member add with --hosting-mode external succeeds without spawning a managed process.
    added = _cli_json(
        contract_target,
        [
            "member",
            "add",
            "--channel-id",
            ch_id,
            "--name",
            "lead",
            "--session-id",
            lead_sid,
            "--runtime",
            "claude",
            "--hosting-mode",
            "external",
        ],
        env=env,
        cwd=tmp_path,
    )
    lead_id = str(added["id"])
    assert added["hostingMode"] == "external"
    assert added["sessionId"] == lead_sid

    # 2. Invalid external assignments: kind=new -> 422, unbound member -> 422.
    st, err = _api(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/member/add",
        body={
            "name": "bad-new",
            "hostingMode": "external",
            "session": {"kind": "new", "model": "claude-sonnet-4-6", "runtime": "claude"},
        },
    )
    assert st == 422, err

    unbound = _cli_json(
        contract_target,
        ["member", "create", "--channel-id", ch_id, "--name", "unbound-bot"],
        env=env,
        cwd=tmp_path,
    )
    unbound_id = str(unbound["id"])
    st, err = _api(
        core_server,
        "PATCH",
        f"/api/channel/{ch_id}/member/{unbound_id}",
        body={"hostingMode": "external"},
    )
    assert st == 422, err

    # 3. External member rejects resume, close-session, interrupt, model, and terminal stream.
    for method, suffix, payload in [
        ("POST", f"/api/channel/{ch_id}/member/{lead_id}/resume", None),
        ("POST", f"/api/channel/{ch_id}/member/{lead_id}/close-session", None),
        ("POST", f"/api/channel/{ch_id}/member/{lead_id}/interrupt", None),
        ("GET", f"/api/channel/{ch_id}/member/{lead_id}/model", None),
        (
            "PATCH",
            f"/api/channel/{ch_id}/member/{lead_id}/model",
            {"sessionId": lead_sid, "model": "claude-sonnet-4-6"},
        ),
        ("GET", f"/api/channel/{ch_id}/member/{lead_id}/terminal/stream", None),
    ]:
        st, body = _api(core_server, method, suffix, body=payload)
        assert st == 409, f"{method} {suffix} -> {st} {body}"
        assert body["code"] == "external_member_operation_unsupported"

    # 3b. Clearing a channel with only an external member preserves the external member.
    st, cleared = _api(core_server, "POST", f"/api/channel/{ch_id}/clear")
    assert st == 200, cleared
    assert cleared["removedMembers"] == 0
    assert any(m["id"] == lead_id for m in cleared["metadata"]["members"])

    # 4. Managed member whose session was recently seen via X-Conflua-Session-Id rejects resume with
    #    409 external_session_active (runtime collision guard).
    managed_bot = _cli_json(
        contract_target,
        ["member", "create", "--channel-id", ch_id, "--name", "managed-bot"],
        env=env,
        cwd=tmp_path,
    )
    managed_id = str(managed_bot["id"])
    managed_sid = str(uuid4())
    core_server.bind_test_session(
        room_id=room_id,
        channel_id=ch_id,
        member_id=managed_id,
        session_id=managed_sid,
        runtime="claude",
    )
    # Touch API carrying X-Conflua-Session-Id so ExternalSessionTracker records active external use.
    st, _cat = _api(
        core_server,
        "GET",
        f"/api/channel/{ch_id}/member/{managed_id}/catalog",
        headers={"X-Conflua-Session-Id": managed_sid},
    )
    assert st == 200
    st, res_err = _api(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/member/{managed_id}/resume",
    )
    assert st == 409, res_err
    assert res_err["code"] == "external_session_active"

    # 5. managed -> external rejected with 409 member_busy when presence == busy.
    with sqlite3.connect(core_server.db_path) as conn:
        conn.execute(
            "UPDATE members SET presence = 'busy' WHERE room_id = ? AND channel_id = ? AND id = ?",
            (room_id, ch_id, managed_id),
        )
        conn.commit()
    st, busy_err = _api(
        core_server,
        "PATCH",
        f"/api/channel/{ch_id}/member/{managed_id}",
        body={"hostingMode": "external"},
    )
    assert st == 409, busy_err
    assert busy_err["code"] == "member_busy"

    with sqlite3.connect(core_server.db_path) as conn:
        conn.execute(
            "UPDATE members SET presence = 'available' "
            "WHERE room_id = ? AND channel_id = ? AND id = ?",
            (room_id, ch_id, managed_id),
        )
        conn.commit()

    # 6. external -> managed via CLI succeeds without spawning, and unbind resets to managed.
    switched = _cli_json(
        contract_target,
        [
            "member",
            "update",
            lead_id,
            "--channel-id",
            ch_id,
            "--hosting-mode",
            "managed",
        ],
        env=env,
        cwd=tmp_path,
    )
    assert switched["hostingMode"] == "managed"

    switched_back = _cli_json(
        contract_target,
        [
            "member",
            "update",
            lead_id,
            "--channel-id",
            ch_id,
            "--hosting-mode",
            "external",
        ],
        env=env,
        cwd=tmp_path,
    )
    assert switched_back["hostingMode"] == "external"

    unbound_ext = _cli_json(
        contract_target,
        ["member", "unbind", lead_id, "--channel-id", ch_id],
        env=env,
        cwd=tmp_path,
    )
    assert unbound_ext["hostingMode"] == "managed"
    assert unbound_ext["sessionId"] is None

    rebound_ext = _cli_json(
        contract_target,
        [
            "member",
            "bind",
            lead_id,
            "--channel-id",
            ch_id,
            "--session-id",
            lead_sid,
            "--runtime",
            "claude",
            "--hosting-mode",
            "external",
        ],
        env=env,
        cwd=tmp_path,
    )
    assert rebound_ext["hostingMode"] == "external"

    # 7. member/remove, member-group/delete, channel/archive, channel/delete, room/delete all skip
    #    closing external sessions cleanly.
    grp = _cli_json(
        contract_target,
        ["member", "group", "create", "--channel-id", ch_id, "--name", "ext-grp"],
        env=env,
        cwd=tmp_path,
    )
    grp_id = str(grp["id"])
    ext_in_grp_sid = str(uuid4())
    _cli_json(
        contract_target,
        [
            "member",
            "add",
            "--channel-id",
            ch_id,
            "--name",
            "ext-in-grp",
            "--group-id",
            grp_id,
            "--session-id",
            ext_in_grp_sid,
            "--runtime",
            "claude",
            "--hosting-mode",
            "external",
        ],
        env=env,
        cwd=tmp_path,
    )
    st, _ = _api(
        core_server,
        "DELETE",
        f"/api/channel/{ch_id}/member/group/{grp_id}?confirm_contents=true&close_session=true",
    )
    assert st == 204

    st, removed = _api(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/member/{lead_id}/remove",
        body={"closeSession": True},
    )
    assert st == 200, removed
    assert removed["sessionClose"] is None

    # Add a fresh external member, then archive/delete channel and delete room with closeSession.
    ext2_sid = str(uuid4())
    _cli_json(
        contract_target,
        [
            "member",
            "add",
            "--channel-id",
            ch_id,
            "--name",
            "lead-archive",
            "--session-id",
            ext2_sid,
            "--runtime",
            "antigravity",
            "--hosting-mode",
            "external",
        ],
        env=env,
        cwd=tmp_path,
    )
    st, archived = _api(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/archive",
        body={"closeSession": True},
    )
    assert st == 200, archived
    assert archived["status"] == "archived"

    st, _ = _api(core_server, "DELETE", f"/api/channel/{ch_id}?close_session=true")
    assert st == 204

    st, _ = _api(core_server, "DELETE", f"/api/room/{room_id}?close_session=true")
    assert st == 204


def test_external_inbox_pull_ack_wait_watch_tasks_and_mcp(
    contract_target: ContractTarget,
    core_server: LiveServer,
    tmp_path: Path,
) -> None:
    _require_rust_target(contract_target)
    room_id, ch_id, _ws = _setup_room_and_channel(core_server, tmp_path, channel_name="inbox-flow")
    base_env = core_server.cli_env()

    lead_sid = str(uuid4())
    lead = _cli_json(
        contract_target,
        [
            "member",
            "add",
            "--channel-id",
            ch_id,
            "--name",
            "lead",
            "--session-id",
            lead_sid,
            "--runtime",
            "antigravity",
            "--hosting-mode",
            "external",
        ],
        env=base_env,
        cwd=tmp_path,
    )
    lead_id = str(lead["id"])

    worker = _cli_json(
        contract_target,
        ["member", "create", "--channel-id", ch_id, "--name", "worker"],
        env=base_env,
        cwd=tmp_path,
    )
    worker_id = str(worker["id"])
    worker_sid = str(uuid4())
    core_server.bind_test_session(
        room_id=room_id,
        channel_id=ch_id,
        member_id=worker_id,
        session_id=worker_sid,
        runtime="codex",
    )

    lead_env = core_server.cli_env(CONFLUA_SESSION_ID=lead_sid)
    worker_env = core_server.cli_env(CONFLUA_SESSION_ID=worker_sid)

    # 1. Worker publishes @lead -> pull/queued delivery, zero spawn.
    pub1 = _cli_json(
        contract_target,
        [
            "message",
            "publish",
            "--channel-id",
            ch_id,
            "--publication-id",
            f"pub-1-{uuid4().hex[:6]}",
            "--content",
            "Worker report #1 to @lead",
            "--mention",
            lead_id,
        ],
        env=worker_env,
        cwd=tmp_path,
    )
    assert pub1["deliveries"][0]["deliveryMode"] == "pull"
    assert pub1["deliveries"][0]["status"] == "queued"
    did1 = str(pub1["deliveries"][0]["id"])

    # Cross-member inbox access rejected with 403.
    st, forbidden = _api(
        core_server,
        "GET",
        f"/api/channel/{ch_id}/member/{lead_id}/inbox",
        headers={"X-Conflua-Session-Id": worker_sid},
    )
    assert st == 403, forbidden
    assert forbidden["code"] == "inbox_member_mismatch"

    # 2. CLI inbox pull + idempotent ack.
    pulled = _cli_json(
        contract_target,
        ["inbox", "pull", "--channel-id", ch_id],
        env=lead_env,
        cwd=tmp_path,
    )
    assert pulled["channelId"] == ch_id
    assert pulled["memberId"] == lead_id
    assert len(pulled["items"]) == 1
    assert pulled["items"][0]["deliveryId"] == did1
    assert pulled["items"][0]["message"]["content"] == "Worker report #1 to @lead"

    acked = _cli_json(
        contract_target,
        ["inbox", "ack", "--channel-id", ch_id, "--delivery-id", did1],
        env=lead_env,
        cwd=tmp_path,
    )
    assert acked["ackedCount"] == 1
    assert acked["deliveryIds"] == [did1]

    acked_again = _cli_json(
        contract_target,
        ["inbox", "ack", "--channel-id", ch_id, "--delivery-id", did1],
        env=lead_env,
        cwd=tmp_path,
    )
    assert acked_again["ackedCount"] == 0

    pulled_after = _cli_json(
        contract_target,
        ["inbox", "pull", "--channel-id", ch_id],
        env=lead_env,
        cwd=tmp_path,
    )
    assert pulled_after["items"] == []

    pulled_all = _cli_json(
        contract_target,
        ["inbox", "pull", "--channel-id", ch_id, "--include-acked"],
        env=lead_env,
        cwd=tmp_path,
    )
    assert len(pulled_all["items"]) == 1
    assert pulled_all["items"][0]["status"] == "received"

    # 3. inbox wait: immediate stored hit with --auto-ack.
    _cli_json(
        contract_target,
        [
            "message",
            "publish",
            "--channel-id",
            ch_id,
            "--publication-id",
            f"pub-2-{uuid4().hex[:6]}",
            "--content",
            "Pre-existing report #2",
            "--mention",
            lead_id,
        ],
        env=worker_env,
        cwd=tmp_path,
    )
    waited_stored = _cli_json(
        contract_target,
        ["inbox", "wait", "--channel-id", ch_id, "--timeout", "5", "--auto-ack"],
        env=lead_env,
        cwd=tmp_path,
    )
    assert waited_stored["reason"] == "inbox"
    assert len(waited_stored["items"]) == 1
    assert waited_stored["items"][0]["message"]["content"] == "Pre-existing report #2"
    assert (
        _cli_json(
            contract_target,
            ["inbox", "pull", "--channel-id", ch_id],
            env=lead_env,
            cwd=tmp_path,
        )["items"]
        == []
    )

    # 4. inbox wait: concurrent WebSocket wakeup when worker publishes mid-wait.
    wait_proc = contract_target.popen(
        [
            "inbox",
            "wait",
            "--channel-id",
            ch_id,
            "--timeout",
            "15",
            "--auto-ack",
            "-o",
            "json",
        ],
        env=lead_env,
        cwd=tmp_path,
    )
    try:
        time.sleep(0.35)
        _cli_json(
            contract_target,
            [
                "message",
                "publish",
                "--channel-id",
                ch_id,
                "--publication-id",
                f"pub-3-{uuid4().hex[:6]}",
                "--content",
                "Live WS report #3",
                "--mention",
                lead_id,
            ],
            env=worker_env,
            cwd=tmp_path,
        )
        stdout, stderr = wait_proc.communicate(timeout=15.0)
        assert wait_proc.returncode == 0, f"stderr={stderr!r}"
        live_data = json.loads(stdout)["data"]
        assert live_data["reason"] == "inbox"
        assert len(live_data["items"]) == 1
        assert live_data["items"][0]["message"]["content"] == "Live WS report #3"
    finally:
        terminate_process(wait_proc)

    # 5. inbox wait: --watch-tasks + --task-id wakes up when task transitions to done.
    task = _cli_json(
        contract_target,
        ["task", "create", "--channel-id", ch_id, "--title", "worker-subtask"],
        env=lead_env,
        cwd=tmp_path,
    )
    task_id = str(task["id"])
    task_wait = contract_target.popen(
        [
            "inbox",
            "wait",
            "--channel-id",
            ch_id,
            "--timeout",
            "15",
            "--watch-tasks",
            "--task-id",
            task_id,
            "-o",
            "json",
        ],
        env=lead_env,
        cwd=tmp_path,
    )
    try:
        time.sleep(0.35)
        _cli_json(
            contract_target,
            [
                "task",
                "update",
                task_id,
                "--channel-id",
                ch_id,
                "--status",
                "done",
            ],
            env=worker_env,
            cwd=tmp_path,
        )
        stdout, stderr = task_wait.communicate(timeout=15.0)
        assert task_wait.returncode == 0, f"stderr={stderr!r}"
        task_data = json.loads(stdout)["data"]
        assert task_data["reason"] == "task"
        assert [t["id"] for t in task_data["tasks"]] == [task_id]
        assert task_data["tasks"][0]["status"] == "done"
    finally:
        terminate_process(task_wait)

    # 6. inbox wait: timeout returns reason="timeout" and exit 0.
    timed_out = _cli_json(
        contract_target,
        ["inbox", "wait", "--channel-id", ch_id, "--timeout", "1"],
        env=lead_env,
        cwd=tmp_path,
    )
    assert timed_out["reason"] == "timeout"
    assert timed_out["items"] == []
    assert timed_out["tasks"] == []

    # 7. MCP inbox_pull & inbox_ack over stdio JSON-RPC.
    pub4 = _cli_json(
        contract_target,
        [
            "message",
            "publish",
            "--channel-id",
            ch_id,
            "--publication-id",
            f"pub-4-{uuid4().hex[:6]}",
            "--content",
            "MCP inbox report #4",
            "--mention",
            lead_id,
        ],
        env=worker_env,
        cwd=tmp_path,
    )
    pub4_seq = int(pub4["seq"])

    mcp_proc = contract_target.popen(["mcp"], env=lead_env, cwd=tmp_path)
    try:
        _send_mcp(
            mcp_proc,
            {
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "capabilities": {},
                    "clientInfo": {"name": "inbox-contract", "version": "1.0.0"},
                },
            },
        )
        read_json_line(mcp_proc, timeout=15.0, label="MCP init")
        _send_mcp(mcp_proc, {"jsonrpc": "2.0", "method": "notifications/initialized"})

        is_err, pulled_mcp = _call_mcp(mcp_proc, 2, "inbox_pull", {"channel_id": ch_id})
        assert is_err is False, pulled_mcp
        assert len(pulled_mcp["data"]["items"]) == 1
        assert pulled_mcp["data"]["items"][0]["message"]["content"] == "MCP inbox report #4"

        is_err, acked_mcp = _call_mcp(
            mcp_proc,
            3,
            "inbox_ack",
            {"channel_id": ch_id, "up_to_seq": pub4_seq},
        )
        assert is_err is False, acked_mcp
        assert acked_mcp["data"]["ackedCount"] == 1

        is_err, empty_mcp = _call_mcp(mcp_proc, 4, "inbox_pull", {"channel_id": ch_id})
        assert is_err is False, empty_mcp
        assert empty_mcp["data"]["items"] == []

        assert mcp_proc.stdin is not None
        mcp_proc.stdin.close()
        assert mcp_proc.wait(timeout=10.0) == 0
    finally:
        terminate_process(mcp_proc)

    # 8. Archived channel: GET /inbox allowed (read-only), POST /inbox/ack rejected 409.
    st, _ = _api(core_server, "POST", f"/api/channel/{ch_id}/archive", body={"closeSession": True})
    assert st == 200
    st, ro_inbox = _api(
        core_server,
        "GET",
        f"/api/channel/{ch_id}/member/{lead_id}/inbox?include_acked=true",
        headers={"X-Conflua-Session-Id": lead_sid},
    )
    assert st == 200, ro_inbox
    assert len(ro_inbox["items"]) == 4

    st, ack_archived = _api(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/member/{lead_id}/inbox/ack",
        body={"upToSeq": pub4_seq},
        headers={"X-Conflua-Session-Id": lead_sid},
    )
    assert st == 409, ack_archived
    assert ack_archived["code"] == "channel_archived"


def test_cli_env_session_id_and_http_timeout_do_not_collide_with_subcommand_flags(
    contract_target: ContractTarget,
    core_server: LiveServer,
    tmp_path: Path,
) -> None:
    """CONFLUA_SESSION_ID and CONFLUA_HTTP_TIMEOUT must not hijack member add or inbox wait."""
    _require_rust_target(contract_target)
    room_id, ch_id, _ws = _setup_room_and_channel(core_server, tmp_path, channel_name="env-iso")
    lead_sid = str(uuid4())
    base_env = core_server.cli_env()

    # Add external lead first, then invoke CLI commands with CONFLUA_SESSION_ID exported
    # (exact Claude SessionStart Hook scenario).
    lead = _cli_json(
        contract_target,
        [
            "member",
            "add",
            "--channel-id",
            ch_id,
            "--name",
            "ext-lead",
            "--session-id",
            lead_sid,
            "--runtime",
            "claude",
            "--hosting-mode",
            "external",
        ],
        env=base_env,
        cwd=tmp_path,
    )
    lead_id = str(lead["id"])
    env_with_caller = {**base_env, "CONFLUA_SESSION_ID": lead_sid}

    # 1. `member add --name unbound` with CONFLUA_SESSION_ID exported must NOT silently bind
    #    the caller's own session ID.
    unbound = _cli_json(
        contract_target,
        ["member", "add", "--channel-id", ch_id, "--name", "unbound-worker"],
        env=env_with_caller,
        cwd=tmp_path,
    )
    assert unbound["name"] == "unbound-worker"
    assert unbound["sessionId"] is None

    # 2. `member add --session-id <other>` must bind <other>, not CONFLUA_SESSION_ID.
    other_sid = str(uuid4())
    other = _cli_json(
        contract_target,
        [
            "member",
            "add",
            "--channel-id",
            ch_id,
            "--name",
            "ext-peer",
            "--session-id",
            other_sid,
            "--runtime",
            "claude",
            "--hosting-mode",
            "external",
        ],
        env=env_with_caller,
        cwd=tmp_path,
    )
    assert other["sessionId"] == other_sid

    # 3. `CONFLUA_HTTP_TIMEOUT=0.25` must NOT shorten `inbox wait` default 300s deadline.
    env_with_short_http = {**env_with_caller, "CONFLUA_HTTP_TIMEOUT": "0.25"}
    wait_proc = contract_target.popen(
        ["inbox", "wait", "--channel-id", ch_id, "-o", "json"],
        env=env_with_short_http,
        cwd=tmp_path,
    )
    try:
        # Wait > 0.6s (well past CONFLUA_HTTP_TIMEOUT=0.25s) to prove wait did not exit early.
        time.sleep(0.65)
        assert wait_proc.poll() is None, (
            f"inbox wait exited early due to CONFLUA_HTTP_TIMEOUT: rc={wait_proc.returncode}"
        )
        # Publish a message mentioning lead -> wakes inbox wait immediately.
        st, pub = _api(
            core_server,
            "POST",
            f"/api/channel/{ch_id}/message",
            body={
                "publicationId": f"env-iso-{uuid4().hex[:8]}",
                "content": "wake after short http timeout",
                "mentionedMemberIds": [lead_id],
            },
        )
        assert st == 201, pub
        stdout, stderr = wait_proc.communicate(timeout=10.0)
        assert wait_proc.returncode == 0, f"rc={wait_proc.returncode}, stderr={stderr!r}"
        payload = json.loads(stdout)["data"]
        assert payload["reason"] == "inbox"
        assert len(payload["items"]) == 1
        assert payload["items"][0]["message"]["content"] == "wake after short http timeout"
    finally:
        terminate_process(wait_proc)
    assert room_id
