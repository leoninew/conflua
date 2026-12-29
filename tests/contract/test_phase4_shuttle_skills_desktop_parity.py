from __future__ import annotations

import json
import os
import shlex
import subprocess
import urllib.error
import urllib.parse
import urllib.request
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
    headers: dict[str, str] | None = None,
    timeout: float = 15.0,
) -> tuple[int, dict[str, str], bytes]:
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    req_headers = dict(headers or {})
    data: bytes | None = None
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
    headers: dict[str, str] | None = None,
) -> Any:
    status, _hdrs, raw = _api_request(server.url, method, path, body=body, headers=headers)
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


def _init_git_repo(repo_dir: Path, *, origin_url: str | None = None) -> None:
    repo_dir.mkdir(parents=True, exist_ok=True)
    for args in (
        ["git", "init", "-b", "main"],
        ["git", "config", "user.email", "test@example.com"],
        ["git", "config", "user.name", "Tester"],
    ):
        subprocess.run(args, cwd=repo_dir, check=True, capture_output=True)
    (repo_dir / "README.md").write_text("# shuttle\n", encoding="utf-8")
    subprocess.run(["git", "add", "."], cwd=repo_dir, check=True, capture_output=True)
    subprocess.run(["git", "commit", "-m", "init"], cwd=repo_dir, check=True, capture_output=True)
    if origin_url is not None:
        subprocess.run(
            ["git", "remote", "add", "origin", origin_url],
            cwd=repo_dir,
            check=True,
            capture_output=True,
        )


def _write_skill(workspace: Path, rel_dir: str, name: str, description: str) -> None:
    skill_dir = workspace / rel_dir / name
    skill_dir.mkdir(parents=True, exist_ok=True)
    (skill_dir / "SKILL.md").write_text(
        f"---\nname: {name}\ndescription: {description}\n---\nbody\n",
        encoding="utf-8",
    )


def _create_room(server: LiveServer, workspace: Path, *, name: str) -> tuple[dict[str, Any], str]:
    workspace.mkdir(parents=True, exist_ok=True)
    room = _api_json(
        server,
        "POST",
        "/api/room",
        expected_status=201,
        body={"name": name, "workspacePath": str(workspace)},
    )
    assert isinstance(room, dict)
    room_id = str(room["id"])
    channels = _api_json(server, "GET", f"/api/room/{room_id}/channel", expected_status=200)
    default_ch = next(ch for ch in channels["channels"] if ch["isDefault"])
    return room, str(default_ch["id"])


def test_repository_key_propagates_across_room_channel_and_member_endpoints(
    core_server: LiveServer, tmp_path: Path
) -> None:
    repo = tmp_path / f"repo-shuttle-{uuid4().hex[:6]}"
    _init_git_repo(repo, origin_url="git@GitHub.com:LeonineW/Conflua-Demo.git")
    expected_key = "github.com/leoninew/conflua-demo"

    # 1. POST /api/room
    room, ch_id = _create_room(core_server, repo, name="Shuttle Git Room")
    room_id = str(room["id"])
    assert room.get("repositoryKey") == expected_key

    # 2. GET /api/room
    rooms = _api_json(core_server, "GET", "/api/room", expected_status=200)
    matched = next(r for r in rooms if r["id"] == room_id)
    assert matched.get("repositoryKey") == expected_key

    # 3. GET /api/channel/{ch}/metadata and /snapshot
    meta = _api_json(core_server, "GET", f"/api/channel/{ch_id}/metadata", expected_status=200)
    assert meta["room"].get("repositoryKey") == expected_key

    snap = _api_json(core_server, "GET", f"/api/channel/{ch_id}/snapshot", expected_status=200)
    assert snap["room"].get("repositoryKey") == expected_key

    # 4. POST /api/channel/{ch}/clear returns metadata.room.repositoryKey
    cleared = _api_json(core_server, "POST", f"/api/channel/{ch_id}/clear", expected_status=200)
    assert cleared["metadata"]["room"].get("repositoryKey") == expected_key

    # 5. Member mutations carry metadata.room.repositoryKey
    added = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/member",
        expected_status=201,
        body={"name": "ShuttleBot"},
    )
    if "metadata" in added:
        assert added["metadata"]["room"].get("repositoryKey") == expected_key

    # 6. Changing remote URL invalidates cache via mtime/size; PATCH /api/room returns fresh key
    subprocess.run(
        [
            "git",
            "remote",
            "set-url",
            "origin",
            "https://user:token@gitlab.example.com:8443/Group/Conflua-Demo.git?ref=main#top",
        ],
        cwd=repo,
        check=True,
        capture_output=True,
    )
    updated = _api_json(
        core_server,
        "PATCH",
        f"/api/room/{room_id}",
        expected_status=200,
        body={"name": "Shuttle Git Room Updated"},
    )
    assert updated.get("repositoryKey") == "gitlab.example.com:8443/group/conflua-demo"

    # 7. Non-git workspace produces null repositoryKey
    plain_dir = tmp_path / f"plain-ws-{uuid4().hex[:6]}"
    plain_room, _ = _create_room(core_server, plain_dir, name="Plain Room")
    assert plain_room.get("repositoryKey") is None


def test_channel_skills_multi_runtime_intersection_and_active_member_inference(
    core_server: LiveServer, tmp_path: Path
) -> None:
    ws = tmp_path / f"ws-skills-{uuid4().hex[:6]}"
    ws.mkdir(parents=True, exist_ok=True)
    _write_skill(ws, ".agents/skills", "phase4-shared", "shared across runtimes")
    _write_skill(ws, ".claude/skills", "phase4-claude-only", "claude exclusive")
    _write_skill(ws, ".codex/skills", "phase4-codex-only", "codex exclusive")

    room, ch_id = _create_room(core_server, ws, name="Skills Room")
    room_id = str(room["id"])

    def _skill_names(qs: str = "") -> set[str]:
        suffix = f"?{qs}" if qs else ""
        payload = _api_json(
            core_server,
            "GET",
            f"/api/channel/{ch_id}/skills{suffix}",
            expected_status=200,
        )
        assert isinstance(payload.get("skills"), list)
        assert isinstance(payload.get("errors"), list)
        return {str(item["name"]) for item in payload["skills"]}

    # 1. Invalid runtime / invalid bool -> 422 validation_error
    _assert_error(
        core_server,
        "GET",
        f"/api/channel/{ch_id}/skills?runtime=invalid_rt",
        expected_status=422,
        expected_code="validation_error",
    )
    _assert_error(
        core_server,
        "GET",
        f"/api/channel/{ch_id}/skills?force_reload=notabool",
        expected_status=422,
        expected_code="validation_error",
    )

    # 2. Explicit single runtime
    claude_names = _skill_names("runtime=claude&force_reload=true")
    assert "phase4-shared" in claude_names
    assert "phase4-claude-only" in claude_names
    assert "phase4-codex-only" not in claude_names

    codex_names = _skill_names("runtime=codex")
    assert "phase4-shared" in codex_names
    assert "phase4-codex-only" in codex_names
    assert "phase4-claude-only" not in codex_names

    # 3. Explicit multi-runtime intersection (claude ∩ codex)
    both_names = _skill_names("runtime=claude&runtime=codex")
    assert "phase4-shared" in both_names
    assert "phase4-claude-only" not in both_names
    assert "phase4-codex-only" not in both_names

    # 4. No explicit runtime with 0 bound agents -> fallback (.agents/skills only, no exclusive)
    fallback_names = _skill_names()
    assert "phase4-shared" in fallback_names
    assert "phase4-claude-only" not in fallback_names
    assert "phase4-codex-only" not in fallback_names

    # 5. Bind 1 claude agent -> inferred runtime=claude
    m_claude = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/member",
        expected_status=201,
        body={"name": "ClaudeBot"},
    )
    core_server.bind_test_session(
        room_id=room_id,
        channel_id=ch_id,
        member_id=str(m_claude["id"]),
        session_id=f"sess-claude-{uuid4().hex[:8]}",
        runtime="claude",
    )
    inferred_claude = _skill_names()
    assert "phase4-shared" in inferred_claude
    assert "phase4-claude-only" in inferred_claude
    assert "phase4-codex-only" not in inferred_claude

    # 6. Bind a second codex agent -> inferred intersection (claude ∩ codex)
    m_codex = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/member",
        expected_status=201,
        body={"name": "CodexBot"},
    )
    core_server.bind_test_session(
        room_id=room_id,
        channel_id=ch_id,
        member_id=str(m_codex["id"]),
        session_id=f"sess-codex-{uuid4().hex[:8]}",
        runtime="codex",
    )
    inferred_both = _skill_names()
    assert "phase4-shared" in inferred_both
    assert "phase4-claude-only" not in inferred_both
    assert "phase4-codex-only" not in inferred_both


def test_desktop_host_ports_workspace_resolver_exit_sessions_and_bridge_updater(
    core_server: LiveServer, tmp_path: Path
) -> None:
    headers = {DESKTOP_TOKEN_HEADER: core_server.desktop_token}
    ws = tmp_path / f"ws-desktop-{uuid4().hex[:6]}"
    room, ch_id = _create_room(core_server, ws, name="Desktop Ports Room")
    room_id = str(room["id"])

    # 1. Workspace resolver is wired (does NOT return database_unavailable):
    #    missing room -> room_not_found, missing file -> file_not_found
    missing_room = _api_json(
        core_server,
        "POST",
        "/local/desktop/workspace/explorer",
        expected_status=200,
        headers=headers,
        body={"roomId": "nonexistent-room"},
    )
    assert missing_room["status"] == "not_found"
    assert missing_room["code"] == "room_not_found"

    missing_channel = _api_json(
        core_server,
        "POST",
        "/local/desktop/workspace/explorer",
        expected_status=200,
        headers=headers,
        body={"roomId": room_id, "channelId": "nonexistent-channel"},
    )
    assert missing_channel["status"] == "not_found"
    assert missing_channel["code"] == "channel_not_found"

    missing_file = _api_json(
        core_server,
        "POST",
        "/local/desktop/workspace/editor",
        expected_status=200,
        headers=headers,
        body={
            "roomId": room_id,
            "channelId": ch_id,
            "relativePath": "does-not-exist.txt",
        },
    )
    assert missing_file["status"] == "missing_path"
    assert missing_file["code"] == "file_not_found"

    # 2. ExitSessionPort lists active bound sessions in non-archived channels
    member = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/member",
        expected_status=201,
        body={"name": "ExitBot"},
    )
    sess_id = f"sess-exit-{uuid4().hex[:8]}"
    core_server.bind_test_session(
        room_id=room_id,
        channel_id=ch_id,
        member_id=str(member["id"]),
        session_id=sess_id,
        runtime="codex",
    )
    active_sessions = _api_json(
        core_server,
        "GET",
        "/local/desktop/exit/active-sessions",
        expected_status=200,
        headers=headers,
    )
    assert sess_id in active_sessions["sessionIds"]
    assert active_sessions["count"] == len(active_sessions["sessionIds"])

    # 3. Bridge updater mode exposes /local/desktop/update/state with 200 OK (not 503)
    #    The shared core_server starts with default updater_mode="bridge"
    update_state = _api_json(
        core_server,
        "GET",
        "/local/desktop/update/state",
        expected_status=200,
        headers=headers,
    )
    assert isinstance(update_state.get("currentVersion"), str) and update_state["currentVersion"]
    assert update_state.get("status") in {"idle", "error"}

    # 4. Verify an isolated bridge-mode desktop-host instance also serves /update/state
    iso_root = tmp_path / f"iso-bridge-{uuid4().hex[:6]}"
    _home, _user_root, _static_dir, env = _prepare_isolated_dirs(iso_root)
    cmd = [*_server_command(), "--updater-mode", "bridge"]
    proc = subprocess.Popen(
        cmd,
        env=env,
        cwd=iso_root,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf-8",
        bufsize=1,
    )
    try:
        ready = read_json_line(proc, timeout=30.0, label="bridge desktop-host ready")
        assert ready.get("event") == "ready"
        url = str(ready["url"])
        token = str(ready["desktopToken"])
        status, body_text = http_request(
            f"{url}/local/desktop/update/state",
            headers={DESKTOP_TOKEN_HEADER: token},
            timeout=10.0,
        )
        assert status == 200, f"expected 200 from bridge /update/state, got {status}: {body_text!r}"
        parsed = json.loads(body_text)
        assert isinstance(parsed.get("currentVersion"), str) and parsed["currentVersion"]
    finally:
        terminate_process(proc)
