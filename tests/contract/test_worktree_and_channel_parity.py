from __future__ import annotations

import json
import shutil
import subprocess
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any
from uuid import uuid4

from contract.conftest import LiveServer

EXPECTED_PREVIEW_KEYS = frozenset(
    {
        "channelId",
        "workingPath",
        "branch",
        "baseBranch",
        "baseCommit",
        "directoryExists",
        "isValidWorktree",
        "isDirty",
        "uncommittedChangesCount",
        "currentBranch",
        "branchMatchesChannel",
        "branchExists",
        "branchCheckedOutElsewhere",
        "unmergedCommitCount",
        "isBranchMergedOrUnchanged",
        "canRemoveWorktree",
        "worktreeBlockReason",
        "canDeleteBranch",
        "requiresForceDeleteBranch",
        "branchBlockReason",
    }
)


def _api_request(
    server: LiveServer,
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
        f"{server.url}{path}",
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


def _git(cwd: Path, *args: str) -> str:
    result = subprocess.run(
        ["git", "-C", str(cwd), *args],
        capture_output=True,
        text=True,
        encoding="utf-8",
        check=False,
    )
    assert result.returncode == 0, f"git {args} failed: {result.stderr}"
    return result.stdout.strip()


def _init_git_repo(repo_dir: Path) -> str:
    repo_dir.mkdir(parents=True, exist_ok=True)
    _git(repo_dir, "init", "-b", "main")
    _git(repo_dir, "config", "user.email", "contract@example.com")
    _git(repo_dir, "config", "user.name", "Contract Tester")
    (repo_dir / "README.md").write_text("# contract repo\n", encoding="utf-8")
    _git(repo_dir, "add", ".")
    _git(repo_dir, "commit", "-m", "init")
    return _git(repo_dir, "rev-parse", "HEAD")


def _issue_channel_id(server: LiveServer, room_id: str) -> str:
    issued = _api_json(
        server,
        "POST",
        f"/api/room/{room_id}/channel/issue-id",
        expected_status=200,
    )
    return str(issued["channelId"])


def test_worktree_context_repo_root_subdir_and_non_git(core_server: LiveServer) -> None:
    base = core_server.root / f"wt-ctx-{uuid4().hex[:8]}"
    non_git = base / "plain"
    non_git.mkdir(parents=True, exist_ok=True)
    repo = base / "repo"
    head_sha = _init_git_repo(repo)
    _git(repo, "branch", "release/v1")
    subdir = repo / "nested"
    subdir.mkdir(parents=True, exist_ok=True)

    room_plain = _api_json(
        core_server,
        "POST",
        "/api/room",
        expected_status=201,
        body={"name": "plain-room", "workspacePath": str(non_git)},
    )
    ctx_plain = _api_json(
        core_server,
        "GET",
        f"/api/room/{room_plain['id']}/worktree-context",
        expected_status=200,
    )
    assert ctx_plain["isGitRepo"] is False
    assert ctx_plain["isRepositoryRoot"] is False
    assert ctx_plain["currentBranch"] is None
    assert ctx_plain["headCommit"] is None
    assert ctx_plain["headShortCommit"] is None
    assert ctx_plain["branches"] == []
    assert ctx_plain["errorCode"] == "worktree_git_failed"

    room_sub = _api_json(
        core_server,
        "POST",
        "/api/room",
        expected_status=201,
        body={"name": "sub-room", "workspacePath": str(subdir)},
    )
    ctx_sub = _api_json(
        core_server,
        "GET",
        f"/api/room/{room_sub['id']}/worktree-context",
        expected_status=200,
    )
    assert ctx_sub["isGitRepo"] is True
    assert ctx_sub["isRepositoryRoot"] is False
    assert ctx_sub["errorCode"] == "worktree_repository_root_required"

    room_root = _api_json(
        core_server,
        "POST",
        "/api/room",
        expected_status=201,
        body={"name": "root-room", "workspacePath": str(repo)},
    )
    ctx_root = _api_json(
        core_server,
        "GET",
        f"/api/room/{room_root['id']}/worktree-context",
        expected_status=200,
    )
    assert ctx_root["isGitRepo"] is True
    assert ctx_root["isRepositoryRoot"] is True
    assert ctx_root["currentBranch"] == "main"
    assert ctx_root["headCommit"] == head_sha
    assert isinstance(ctx_root["headShortCommit"], str) and head_sha.startswith(
        ctx_root["headShortCommit"]
    )
    assert ctx_root["branches"][0] == "main"
    assert "release/v1" in ctx_root["branches"]
    assert ctx_root["errorCode"] is None


def test_worktree_channel_create_preview_and_delete_lifecycle(core_server: LiveServer) -> None:
    base = core_server.root / f"wt-life-{uuid4().hex[:8]}"
    repo = base / "myrepo"
    head_sha = _init_git_repo(repo)
    _git(repo, "branch", "release/v1")

    room = _api_json(
        core_server,
        "POST",
        "/api/room",
        expected_status=201,
        body={"name": "wt-room", "workspacePath": str(repo)},
    )
    room_id = str(room["id"])

    # Reject worktreeName / baseBranch when useWorktree=false
    _assert_error(
        core_server,
        "POST",
        f"/api/room/{room_id}/channel",
        expected_status=422,
        expected_code="worktree_name_requires_worktree",
        body={
            "channelId": _issue_channel_id(core_server, room_id),
            "name": "bad-name",
            "useWorktree": False,
            "worktreeName": "api",
        },
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/room/{room_id}/channel",
        expected_status=422,
        expected_code="worktree_base_branch_requires_worktree",
        body={
            "channelId": _issue_channel_id(core_server, room_id),
            "name": "bad-base",
            "useWorktree": False,
            "baseBranch": "main",
        },
    )

    # Reject nonexistent baseBranch strictly (never silently falls back to HEAD)
    _assert_error(
        core_server,
        "POST",
        f"/api/room/{room_id}/channel",
        expected_status=422,
        expected_code="worktree_base_branch_not_found",
        body={
            "channelId": _issue_channel_id(core_server, room_id),
            "name": "missing-base",
            "useWorktree": True,
            "worktreeName": "missing-base",
            "baseBranch": "does-not-exist",
        },
    )

    # Non-worktree channel preview rejected with 422 channel_not_worktree
    channels_page = _api_json(
        core_server, "GET", f"/api/room/{room_id}/channel", expected_status=200
    )
    default_ch_id = next(c["id"] for c in channels_page["channels"] if c["isDefault"])
    _assert_error(
        core_server,
        "GET",
        f"/api/channel/{default_ch_id}/worktree-removal-preview",
        expected_status=422,
        expected_code="channel_not_worktree",
    )

    # Create explicit worktree channel
    wt1 = _api_json(
        core_server,
        "POST",
        f"/api/room/{room_id}/channel",
        expected_status=201,
        body={
            "channelId": _issue_channel_id(core_server, room_id),
            "name": "API Work",
            "useWorktree": True,
            "worktreeName": "api",
            "baseBranch": "release/v1",
        },
    )
    wt1_id = str(wt1["id"])
    wt1_path = Path(str(wt1["workingPath"]))
    assert wt1["workspaceKind"] == "worktree"
    assert wt1_path.name == "myrepo-api"
    assert wt1_path.is_dir()
    assert wt1["branch"] == "conflua/api"
    assert wt1["baseBranch"] == "release/v1"
    assert wt1["baseCommit"] == head_sha

    # Auto-derived slug avoids collision with existing sibling directory & branch
    wt2 = _api_json(
        core_server,
        "POST",
        f"/api/room/{room_id}/channel",
        expected_status=201,
        body={
            "channelId": _issue_channel_id(core_server, room_id),
            "name": "api",
            "useWorktree": True,
        },
    )
    wt2_id = str(wt2["id"])
    wt2_path = Path(str(wt2["workingPath"]))
    assert wt2_path.name == "myrepo-api-2"
    assert wt2_path.is_dir()
    assert wt2["branch"] == "conflua/api-2"

    # Dirty worktree blocks removal preview and DELETE
    (wt1_path / "wip.txt").write_text("untracked\n", encoding="utf-8")
    dirty_preview = _api_json(
        core_server,
        "GET",
        f"/api/channel/{wt1_id}/worktree-removal-preview",
        expected_status=200,
    )
    assert set(dirty_preview.keys()) == EXPECTED_PREVIEW_KEYS
    assert dirty_preview["channelId"] == wt1_id
    assert dirty_preview["directoryExists"] is True
    assert dirty_preview["isValidWorktree"] is True
    assert dirty_preview["isDirty"] is True
    assert dirty_preview["uncommittedChangesCount"] == 1
    assert dirty_preview["canRemoveWorktree"] is False
    assert dirty_preview["worktreeBlockReason"] == "worktree_dirty"

    _assert_error(
        core_server,
        "DELETE",
        f"/api/channel/{wt1_id}?remove_worktree=true&delete_branch=true",
        expected_status=409,
        expected_code="worktree_dirty",
    )
    assert wt1_path.is_dir()

    # Commit file -> clean worktree, 1 unmerged commit requires force_delete_branch
    _git(wt1_path, "add", "wip.txt")
    _git(wt1_path, "commit", "-m", "unmerged feature commit")

    unmerged_preview = _api_json(
        core_server,
        "GET",
        f"/api/channel/{wt1_id}/worktree-removal-preview",
        expected_status=200,
    )
    assert unmerged_preview["isDirty"] is False
    assert unmerged_preview["canRemoveWorktree"] is True
    assert unmerged_preview["branchExists"] is True
    assert unmerged_preview["unmergedCommitCount"] == 1
    assert unmerged_preview["isBranchMergedOrUnchanged"] is False
    assert unmerged_preview["canDeleteBranch"] is True
    assert unmerged_preview["requiresForceDeleteBranch"] is True
    assert unmerged_preview["branchBlockReason"] is None

    # Invalid delete flag combinations -> 422
    _assert_error(
        core_server,
        "DELETE",
        f"/api/channel/{wt1_id}?remove_worktree=false&delete_branch=true",
        expected_status=422,
        expected_code="worktree_delete_branch_requires_remove_worktree",
    )
    _assert_error(
        core_server,
        "DELETE",
        f"/api/channel/{wt1_id}?remove_worktree=true&delete_branch=false&force_delete_branch=true",
        expected_status=422,
        expected_code="worktree_force_delete_requires_delete_branch",
    )

    # Unmerged branch without force -> 409 worktree_branch_unmerged (nothing deleted)
    _assert_error(
        core_server,
        "DELETE",
        f"/api/channel/{wt1_id}?remove_worktree=true&delete_branch=true",
        expected_status=409,
        expected_code="worktree_branch_unmerged",
    )
    assert wt1_path.is_dir()

    # With force_delete_branch=true -> 204, directory and branch both removed
    status, _hdrs, _raw = _api_request(
        core_server,
        "DELETE",
        f"/api/channel/{wt1_id}?remove_worktree=true&delete_branch=true&force_delete_branch=true",
    )
    assert status == 204
    assert not wt1_path.exists()
    assert _git(repo, "branch", "--list", "conflua/api") == ""

    # Clean unchanged wt2 can be removed and branch deleted without force
    status2, _hdrs2, _raw2 = _api_request(
        core_server,
        "DELETE",
        f"/api/channel/{wt2_id}?remove_worktree=true&delete_branch=true",
    )
    assert status2 == 204
    assert not wt2_path.exists()
    assert _git(repo, "branch", "--list", "conflua/api-2") == ""


def test_unarchive_worktree_missing_directory_and_name_conflict(
    core_server: LiveServer,
) -> None:
    base = core_server.root / f"wt-unarch-{uuid4().hex[:8]}"
    repo = base / "repo"
    _init_git_repo(repo)
    room = _api_json(
        core_server,
        "POST",
        "/api/room",
        expected_status=201,
        body={"name": "unarch-room", "workspacePath": str(repo)},
    )
    room_id = str(room["id"])

    wt = _api_json(
        core_server,
        "POST",
        f"/api/room/{room_id}/channel",
        expected_status=201,
        body={
            "channelId": _issue_channel_id(core_server, room_id),
            "name": "Feature",
            "useWorktree": True,
            "worktreeName": "feat",
        },
    )
    wt_id = str(wt["id"])
    wt_path = Path(str(wt["workingPath"]))

    archived = _api_json(
        core_server,
        "POST",
        f"/api/channel/{wt_id}/archive",
        expected_status=200,
        body={"closeSession": False},
    )
    assert archived["status"] == "archived"

    # Active channel with same name blocks unarchive without rename
    _api_json(
        core_server,
        "POST",
        f"/api/room/{room_id}/channel",
        expected_status=201,
        body={
            "channelId": _issue_channel_id(core_server, room_id),
            "name": "Feature",
            "useWorktree": False,
        },
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{wt_id}/unarchive",
        expected_status=409,
        expected_code="channel_name_conflict",
    )

    # Explicit null name rejected with 422 validation_error
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{wt_id}/unarchive",
        expected_status=422,
        expected_code="validation_error",
        body={"name": None},
    )

    # Deleting worktree dir on disk blocks unarchive with 409 channel_directory_missing
    shutil.rmtree(wt_path)
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{wt_id}/unarchive",
        expected_status=409,
        expected_code="channel_directory_missing",
        body={"name": "Feature Restored"},
    )

    # Restoring directory allows unarchive with unique name
    wt_path.mkdir(parents=True, exist_ok=True)
    restored = _api_json(
        core_server,
        "POST",
        f"/api/channel/{wt_id}/unarchive",
        expected_status=200,
        body={"name": "Feature Restored"},
    )
    assert restored["status"] == "active"
    assert restored["name"] == "Feature Restored"


def test_channel_clear_real_deletion_and_resync_event(core_server: LiveServer) -> None:
    workspace = core_server.root / f"ws-clear-{uuid4().hex[:8]}"
    workspace.mkdir(parents=True, exist_ok=True)
    room = _api_json(
        core_server,
        "POST",
        "/api/room",
        expected_status=201,
        body={"name": "clear-room", "workspacePath": str(workspace)},
    )
    room_id = str(room["id"])

    ch_a = _api_json(
        core_server,
        "POST",
        f"/api/room/{room_id}/channel",
        expected_status=201,
        body={
            "channelId": _issue_channel_id(core_server, room_id),
            "name": "chan-a",
            "useWorktree": False,
        },
    )
    ch_b = _api_json(
        core_server,
        "POST",
        f"/api/room/{room_id}/channel",
        expected_status=201,
        body={
            "channelId": _issue_channel_id(core_server, room_id),
            "name": "chan-b",
            "useWorktree": False,
        },
    )
    ch_a_id = str(ch_a["id"])
    ch_b_id = str(ch_b["id"])

    # Set up agents + publish messages in both channels
    for cid, count in [(ch_a_id, 2), (ch_b_id, 1)]:
        tree = _api_json(core_server, "GET", f"/api/channel/{cid}/member/tree", expected_status=200)
        human_id = next(m["id"] for m in tree["members"] if m["kind"] == "human")
        agent = _api_json(
            core_server,
            "POST",
            f"/api/channel/{cid}/member",
            expected_status=201,
            body={"name": "bot"},
        )
        agent_id = str(agent["id"])
        core_server.bind_test_session(
            room_id=room_id,
            channel_id=cid,
            member_id=agent_id,
            session_id=str(uuid4()),
        )
        for idx in range(count):
            _api_json(
                core_server,
                "POST",
                f"/api/channel/{cid}/member/{agent_id}/message",
                expected_status=201,
                body={
                    "publicationId": f"clr-{cid}-{idx}-{uuid4().hex[:6]}",
                    "content": f"message {idx}",
                    "mentionedMemberIds": [human_id],
                },
            )
        if cid == ch_a_id:
            # Record a member context query in chan-a to ensure clear cleans context records too
            _api_json(
                core_server,
                "POST",
                f"/api/channel/{cid}/member/{agent_id}/context",
                expected_status=200,
                body={"limit": 10},
            )

    before_act = _api_json(
        core_server, "GET", f"/api/channel/{ch_a_id}/activity", expected_status=200
    )
    before_event_id = int(before_act["eventId"])
    assert before_act["summary"]["totalMessages"] == 2

    cleared = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch_a_id}/clear",
        expected_status=200,
    )
    assert cleared["removedMessages"] == 2
    assert isinstance(cleared["removedMembers"], int) and cleared["removedMembers"] >= 0
    assert cleared["metadata"]["summary"]["totalMessages"] == 0
    assert int(cleared["metadata"]["eventId"]) > before_event_id

    # Channel A has 0 messages; Channel B is untouched
    page_a = _api_json(core_server, "GET", f"/api/channel/{ch_a_id}/message", expected_status=200)
    assert page_a["messages"] == []
    page_b = _api_json(core_server, "GET", f"/api/channel/{ch_b_id}/message", expected_status=200)
    assert len(page_b["messages"]) == 1

    # Event stream after previous cursor signals resyncRequired due to clear event
    ev_after = _api_json(
        core_server,
        "GET",
        f"/api/channel/{ch_a_id}/event?after_event_id={before_event_id}",
        expected_status=200,
    )
    assert ev_after["resyncRequired"] is True

    # Second clear removes 0 messages
    cleared2 = _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch_a_id}/clear",
        expected_status=200,
    )
    assert cleared2["removedMessages"] == 0

    # Archived channel cannot be cleared
    _api_json(
        core_server,
        "POST",
        f"/api/channel/{ch_a_id}/archive",
        expected_status=200,
        body={"closeSession": False},
    )
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch_a_id}/clear",
        expected_status=409,
        expected_code="channel_archived",
    )


def test_delete_channel_worktree_requires_close_session_and_room_delete(
    core_server: LiveServer,
) -> None:
    base = core_server.root / f"wt-sess-{uuid4().hex[:8]}"
    repo = base / "repo"
    _init_git_repo(repo)
    room = _api_json(
        core_server,
        "POST",
        "/api/room",
        expected_status=201,
        body={"name": "sess-room", "workspacePath": str(repo)},
    )
    room_id = str(room["id"])

    wt = _api_json(
        core_server,
        "POST",
        f"/api/room/{room_id}/channel",
        expected_status=201,
        body={
            "channelId": _issue_channel_id(core_server, room_id),
            "name": "BoundWT",
            "useWorktree": True,
            "worktreeName": "bound",
        },
    )
    wt_id = str(wt["id"])
    wt_path = Path(str(wt["workingPath"]))

    agent = _api_json(
        core_server,
        "POST",
        f"/api/channel/{wt_id}/member",
        expected_status=201,
        body={"name": "worker"},
    )
    core_server.bind_test_session(
        room_id=room_id,
        channel_id=wt_id,
        member_id=str(agent["id"]),
        session_id=str(uuid4()),
    )

    # Removing worktree while active session exists and close_session=false -> 409
    _assert_error(
        core_server,
        "DELETE",
        f"/api/channel/{wt_id}?remove_worktree=true&close_session=false",
        expected_status=409,
        expected_code="worktree_remove_requires_close_session",
    )
    assert wt_path.is_dir()

    # Delete channel without removing worktree and close_session=false -> 204
    status, _hdrs, _raw = _api_request(
        core_server,
        "DELETE",
        f"/api/channel/{wt_id}?close_session=false&remove_worktree=false",
    )
    assert status == 204
    assert wt_path.is_dir()

    # Delete room -> 204
    room_del_status, _hdrs, _raw = _api_request(
        core_server,
        "DELETE",
        f"/api/room/{room_id}?close_session=false",
    )
    assert room_del_status == 204
