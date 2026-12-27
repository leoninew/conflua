from __future__ import annotations

from collections.abc import Iterator, Sequence
from contextlib import contextmanager
from datetime import UTC, datetime
from pathlib import Path
from unittest.mock import Mock

import pytest
from fastapi import FastAPI
from fastapi.testclient import TestClient

from conflua.application.workspace_files.dto import (
    WorkspaceFileResponse,
    WorkspaceGitDiffResponse,
    WorkspaceGitFileChange,
    WorkspaceGitRootChanges,
    WorkspaceSearchMatch,
    WorkspaceSearchResponse,
    WorkspaceTreeEntry,
    WorkspaceTreeResponse,
)
from conflua.application.workspace_files.errors import WorkspaceFilesError
from conflua.application.workspace_files.models import (
    GitWorktreeInfo,
    WorkspaceRoot,
    make_git_worktree_root_id,
)
from conflua.application.workspace_files.service import WorkspaceFilesService
from conflua.domain.rooms.errors import RoomNotFoundError
from conflua.domain.rooms.models import Channel, Room
from conflua.interfaces.http.exception_handlers import register_exception_handlers
from conflua.interfaces.http.middleware import (
    RequestTransactionMiddleware,
    is_workspace_files_path,
)
from conflua.interfaces.http.persistence import get_independent_management_scope
from conflua.interfaces.http.routes import api_router
from conflua.interfaces.http.workspace_files.dependencies import get_workspace_files_service

NOW = datetime(2026, 12, 26, 12, tzinfo=UTC)
ROOM_ID = "0ROOM00000001"


class _SpyScope:
    def __init__(self, room: Room, channels: list[Channel], events: list[str]) -> None:
        self._room = room
        self._channels = channels
        self._events = events

    @contextmanager
    def read(self) -> Iterator[object]:
        self._events.append("db_enter")
        try:
            yield self._build_repos()
        finally:
            self._events.append("db_exit")

    def _build_repos(self) -> object:
        room = self._room
        channels = self._channels

        class _Rooms:
            def room(self, room_id: str) -> Room:
                if room_id != room.id:
                    raise RoomNotFoundError("Room not found", code="room_not_found")
                return room

        class _Channels:
            def list_active(self, room_id: str, *, workspace_path: str) -> list[Channel]:
                assert room_id == room.id
                assert workspace_path == room.workspace_path
                return channels

        class _Repos:
            rooms = _Rooms()
            channels = _Channels()

        return _Repos()


class _RecordingFileReader:
    def __init__(self, events: list[str]) -> None:
        self._events = events
        self.last_include_hidden: bool | None = None

    def list_tree(
        self, root: WorkspaceRoot, path: str, *, include_hidden: bool, limit: int
    ) -> WorkspaceTreeResponse:
        self._events.append("fs_tree")
        self.last_include_hidden = include_hidden
        entries = [
            WorkspaceTreeEntry(
                name="README.md",
                path="README.md",
                kind="file",
                size=42,
                mtime_ms=1000,
                hidden=False,
                ignored=False,
            )
        ]
        if include_hidden:
            entries.insert(
                0,
                WorkspaceTreeEntry(
                    name=".env.local",
                    path=".env.local",
                    kind="file",
                    size=12,
                    mtime_ms=1000,
                    hidden=True,
                    ignored=False,
                ),
            )
        return WorkspaceTreeResponse(
            root_id=root.root_id,
            root_path=root.path,
            current_path=path,
            entries=entries,
            truncated=False,
        )

    def search_paths(
        self,
        roots: Sequence[WorkspaceRoot],
        query: str,
        *,
        limit: int,
        timeout_seconds: float,
    ) -> WorkspaceSearchResponse:
        self._events.append("fs_search")
        return WorkspaceSearchResponse(
            query=query,
            matches=[
                WorkspaceSearchMatch(
                    root_id=root.root_id,
                    root_label=root.label,
                    path="README.md",
                    name="README.md",
                    directory="",
                )
                for root in roots
            ][:limit],
            truncated=False,
        )

    def read_file(self, root: WorkspaceRoot, path: str, *, max_bytes: int) -> WorkspaceFileResponse:
        self._events.append("fs_read")
        if path == ".git/config":
            raise WorkspaceFilesError(
                "Access to .git metadata is forbidden",
                code="workspace_path_forbidden",
                status_code=403,
            )
        return WorkspaceFileResponse(
            root_id=root.root_id,
            path=path,
            content="# Hello\n",
            size=8,
            mtime_ms=2000,
            is_binary=False,
            truncated=False,
            encoding="utf-8",
            line_ending="lf",
            language_hint="markdown",
        )


class _RecordingGitReader:
    def __init__(
        self,
        events: list[str],
        *,
        git_worktrees: Sequence[GitWorktreeInfo] = (),
    ) -> None:
        self._events = events
        self._git_worktrees = list(git_worktrees)

    def probe_root(self, root_path: str) -> tuple[bool, str | None]:
        self._events.append("git_probe")
        return True, "develop" if root_path.endswith("main") else "conflua/wt"

    def list_worktrees(self, root_path: str) -> list[GitWorktreeInfo]:
        self._events.append("git_worktrees")
        return list(self._git_worktrees)

    def changes(self, root: WorkspaceRoot, *, max_files: int) -> WorkspaceGitRootChanges:
        self._events.append("git_changes")
        files = [WorkspaceGitFileChange(path="src/app.py", status="M", insertions=3, deletions=1)]
        branch = "develop" if root.root_id == "main" else (root.branch or "conflua/wt")
        return WorkspaceGitRootChanges(
            root_id=root.root_id,
            root_label=root.label,
            kind=root.kind,
            channel_id=root.channel_id,
            channel_name=root.channel_name,
            is_git_repo=True,
            branch=branch,
            head_sha="abc1234",
            files=files,
            truncated=False,
        )

    def diff(
        self, root: WorkspaceRoot, path: str, *, max_bytes: int, max_unified_chars: int
    ) -> WorkspaceGitDiffResponse:
        self._events.append("git_diff")
        return WorkspaceGitDiffResponse(
            root_id=root.root_id,
            path=path,
            old_path=None,
            status="M",
            language_hint="python",
            original_exists=True,
            modified_exists=True,
            original_content="a = 1\n",
            modified_content="a = 2\n",
            is_binary=False,
            truncated=False,
            unified_diff="--- a/src/app.py\n+++ b/src/app.py\n-a = 1\n+a = 2\n",
        )


def _create_client(
    tmp_path: Path,
    events: list[str],
    *,
    extra_worktrees: Sequence[GitWorktreeInfo] = (),
) -> tuple[TestClient, WorkspaceFilesService]:
    main_path = (tmp_path / "main").as_posix()
    wt_path = (tmp_path / "wt").as_posix()
    room = Room(
        id=ROOM_ID,
        name="Project",
        workspace_path=main_path,
        raw_workspace_path=main_path,
        description="",
    )
    channels = [
        Channel(
            id="0CH0000000001",
            room_id=ROOM_ID,
            name="默认",
            working_path=main_path,
            is_default=True,
            status="active",
            workspace_kind="existing",
            created_at=NOW,
        ),
        Channel(
            id="0CH0000000002",
            room_id=ROOM_ID,
            name="file-wb",
            working_path=wt_path,
            is_default=False,
            status="active",
            workspace_kind="worktree",
            branch="conflua/wt",
            created_at=NOW,
        ),
    ]
    service = WorkspaceFilesService(
        _RecordingFileReader(events),
        _RecordingGitReader(events, git_worktrees=extra_worktrees),
    )
    app = FastAPI()
    register_exception_handlers(app)
    transaction_factory = Mock(side_effect=AssertionError("unexpected database transaction"))
    app.add_middleware(RequestTransactionMiddleware, transaction_factory=transaction_factory)
    app.include_router(api_router)
    app.dependency_overrides[get_independent_management_scope] = lambda: _SpyScope(
        room, channels, events
    )
    app.dependency_overrides[get_workspace_files_service] = lambda: service
    return TestClient(app), service


@pytest.mark.parametrize(
    ("path", "expected"),
    [
        ("/api/room/0ROOM1/workspace/roots", True),
        ("/api/room/0ROOM1/workspace/git/diff", True),
        ("/api/room/0ROOM1/workspace/", True),
        ("/api/room/0ROOM1/workspace", True),
        ("/api/room/0ROOM1/workspace-other", False),
        ("/api/room//workspace/roots", False),
        ("/api/room/0ROOM1/channel", False),
        ("/api/channel/0CH1/snapshot", False),
    ],
)
def test_is_workspace_files_path_matching(path: str, expected: bool) -> None:
    assert is_workspace_files_path(path) is expected


def test_workspace_routes_contract_and_db_transaction_released_before_io(tmp_path: Path) -> None:
    events: list[str] = []
    client, _service = _create_client(tmp_path, events)

    with client:
        roots_resp = client.get(f"/api/room/{ROOM_ID}/workspace/roots")
        assert roots_resp.status_code == 200
        assert roots_resp.json() == {
            "roomId": ROOM_ID,
            "roots": [
                {
                    "rootId": "main",
                    "kind": "main",
                    "label": "main",
                    "branch": "develop",
                    "channelId": None,
                    "channelName": None,
                    "path": (tmp_path / "main").as_posix(),
                    "isGitRepo": True,
                },
                {
                    "rootId": "channel:0CH0000000002",
                    "kind": "worktree",
                    "label": "file-wb",
                    "branch": "conflua/wt",
                    "channelId": "0CH0000000002",
                    "channelName": "file-wb",
                    "path": (tmp_path / "wt").as_posix(),
                    "isGitRepo": True,
                },
            ],
        }
        assert events[:5] == ["db_enter", "db_exit", "git_worktrees", "git_probe", "git_probe"]

        events.clear()
        tree_resp = client.get(f"/api/room/{ROOM_ID}/workspace/tree", params={"root_id": "main"})
        assert tree_resp.status_code == 200
        assert tree_resp.json()["rootId"] == "main"
        assert [entry["name"] for entry in tree_resp.json()["entries"]] == [
            ".env.local",
            "README.md",
        ]
        assert tree_resp.json()["entries"][0]["mtimeMs"] == 1000
        assert events == ["db_enter", "db_exit", "git_worktrees", "fs_tree"]

        events.clear()
        hidden_off_resp = client.get(
            f"/api/room/{ROOM_ID}/workspace/tree",
            params={"root_id": "main", "include_hidden": "false"},
        )
        assert hidden_off_resp.status_code == 200
        assert [entry["name"] for entry in hidden_off_resp.json()["entries"]] == ["README.md"]
        assert events == ["db_enter", "db_exit", "git_worktrees", "fs_tree"]

        events.clear()
        search_resp = client.get(f"/api/room/{ROOM_ID}/workspace/search", params={"q": "read"})
        assert search_resp.status_code == 200
        assert len(search_resp.json()["matches"]) == 2
        assert events == ["db_enter", "db_exit", "git_worktrees", "fs_search"]

        events.clear()
        file_resp = client.get(
            f"/api/room/{ROOM_ID}/workspace/file",
            params={"root_id": "main", "path": "README.md"},
        )
        assert file_resp.status_code == 200
        assert file_resp.json() == {
            "rootId": "main",
            "path": "README.md",
            "content": "# Hello\n",
            "size": 8,
            "mtimeMs": 2000,
            "isBinary": False,
            "truncated": False,
            "encoding": "utf-8",
            "lineEnding": "lf",
            "languageHint": "markdown",
        }
        assert events == ["db_enter", "db_exit", "git_worktrees", "fs_read"]

        events.clear()
        changes_resp = client.get(f"/api/room/{ROOM_ID}/workspace/git/changes")
        assert changes_resp.status_code == 200
        changes_body = changes_resp.json()
        assert changes_body["roomId"] == ROOM_ID
        assert changes_body["totalCount"] == 2
        assert [r["rootId"] for r in changes_body["roots"]] == ["main", "channel:0CH0000000002"]
        assert "staged" not in changes_body["roots"][0]
        assert "unstaged" not in changes_body["roots"][0]
        assert events == ["db_enter", "db_exit", "git_worktrees", "git_changes", "git_changes"]

        events.clear()
        diff_resp = client.get(
            f"/api/room/{ROOM_ID}/workspace/git/diff",
            params={"root_id": "main", "path": "src/app.py"},
        )
        assert diff_resp.status_code == 200
        assert diff_resp.json()["originalContent"] == "a = 1\n"
        assert diff_resp.json()["modifiedContent"] == "a = 2\n"
        assert diff_resp.json()["unifiedDiff"].startswith("--- a/src/app.py")
        assert events == ["db_enter", "db_exit", "git_worktrees", "git_diff"]


def test_workspace_routes_support_discovered_git_worktree_roots_outside_db_tx(
    tmp_path: Path,
) -> None:
    events: list[str] = []
    linked_path = (tmp_path / "linked-wb").as_posix()
    linked_root_id = make_git_worktree_root_id(linked_path)
    extra_worktrees = [
        GitWorktreeInfo(path=(tmp_path / "main").as_posix(), branch="develop"),
        GitWorktreeInfo(path=(tmp_path / "wt").as_posix(), branch="conflua/wt"),
        GitWorktreeInfo(path=linked_path, branch="conflua/file-workbench"),
    ]
    client, _service = _create_client(tmp_path, events, extra_worktrees=extra_worktrees)

    with client:
        roots_resp = client.get(f"/api/room/{ROOM_ID}/workspace/roots")
        assert roots_resp.status_code == 200
        roots = roots_resp.json()["roots"]
        assert [item["rootId"] for item in roots] == [
            "main",
            "channel:0CH0000000002",
            linked_root_id,
        ]
        assert roots[2] == {
            "rootId": linked_root_id,
            "kind": "worktree",
            "label": "linked-wb",
            "branch": "conflua/file-workbench",
            "channelId": None,
            "channelName": None,
            "path": linked_path,
            "isGitRepo": True,
        }
        assert events[:3] == ["db_enter", "db_exit", "git_worktrees"]

        events.clear()
        tree_resp = client.get(
            f"/api/room/{ROOM_ID}/workspace/tree",
            params={"root_id": linked_root_id},
        )
        assert tree_resp.status_code == 200
        assert tree_resp.json()["rootId"] == linked_root_id
        assert events == ["db_enter", "db_exit", "git_worktrees", "fs_tree"]

        events.clear()
        search_resp = client.get(
            f"/api/room/{ROOM_ID}/workspace/search",
            params={"q": "read", "root_id": linked_root_id},
        )
        assert search_resp.status_code == 200
        assert [m["rootId"] for m in search_resp.json()["matches"]] == [linked_root_id]
        assert events == ["db_enter", "db_exit", "git_worktrees", "fs_search"]

        events.clear()
        file_resp = client.get(
            f"/api/room/{ROOM_ID}/workspace/file",
            params={"root_id": linked_root_id, "path": "README.md"},
        )
        assert file_resp.status_code == 200
        assert file_resp.json()["rootId"] == linked_root_id
        assert events == ["db_enter", "db_exit", "git_worktrees", "fs_read"]

        events.clear()
        changes_resp = client.get(
            f"/api/room/{ROOM_ID}/workspace/git/changes",
            params={"root_id": linked_root_id},
        )
        assert changes_resp.status_code == 200
        changes_body = changes_resp.json()
        assert changes_body["totalCount"] == 1
        assert [r["rootId"] for r in changes_body["roots"]] == [linked_root_id]
        assert changes_body["roots"][0]["branch"] == "conflua/file-workbench"
        assert events == ["db_enter", "db_exit", "git_worktrees", "git_changes"]

        events.clear()
        diff_resp = client.get(
            f"/api/room/{ROOM_ID}/workspace/git/diff",
            params={"root_id": linked_root_id, "path": "src/app.py"},
        )
        assert diff_resp.status_code == 200
        assert diff_resp.json()["rootId"] == linked_root_id
        assert events == ["db_enter", "db_exit", "git_worktrees", "git_diff"]

        forged_resp = client.get(
            f"/api/room/{ROOM_ID}/workspace/tree",
            params={"root_id": "worktree:deadbeef0000"},
        )
        assert forged_resp.status_code == 404
        assert forged_resp.json()["code"] == "workspace_root_not_found"


def test_workspace_routes_enforce_read_only_and_security_errors(tmp_path: Path) -> None:
    events: list[str] = []
    client, _service = _create_client(tmp_path, events)

    with client:
        for method in ("PUT", "POST", "PATCH", "DELETE"):
            resp = client.request(method, f"/api/room/{ROOM_ID}/workspace/file")
            assert resp.status_code == 405
            assert "GET" in resp.headers.get("allow", "")

        cross_room = client.get(
            f"/api/room/{ROOM_ID}/workspace/tree",
            params={"root_id": "channel:OTHER_ROOM_CHANNEL"},
        )
        assert cross_room.status_code == 404
        assert cross_room.json()["code"] == "workspace_root_not_found"
        assert cross_room.json()["requestId"]

        missing_room = client.get("/api/room/0MISSING00000/workspace/roots")
        assert missing_room.status_code == 404
        assert missing_room.json()["code"] == "room_not_found"

        forbidden_git = client.get(
            f"/api/room/{ROOM_ID}/workspace/file",
            params={"root_id": "main", "path": ".git/config"},
        )
        assert forbidden_git.status_code == 403
        assert forbidden_git.json()["code"] == "workspace_path_forbidden"

        nul_param = client.get(
            f"/api/room/{ROOM_ID}/workspace/file",
            params={"root_id": "main", "path": "a\x00b.txt"},
        )
        assert nul_param.status_code == 422
        assert nul_param.json()["code"] == "validation_error"

        bad_limit = client.get(
            f"/api/room/{ROOM_ID}/workspace/search",
            params={"limit": 501},
        )
        assert bad_limit.status_code == 422
        assert bad_limit.json()["code"] == "validation_error"
