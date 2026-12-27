from __future__ import annotations

import os
import subprocess
from collections.abc import Sequence
from datetime import UTC, datetime
from pathlib import Path

import pytest

from conflua.application.workspace_files.dto import (
    WorkspaceFileResponse,
    WorkspaceGitDiffResponse,
    WorkspaceGitFileChange,
    WorkspaceGitRootChanges,
    WorkspaceSearchMatch,
    WorkspaceSearchResponse,
    WorkspaceTreeResponse,
)
from conflua.application.workspace_files.errors import WorkspaceFilesError
from conflua.application.workspace_files.models import (
    GitWorktreeInfo,
    WorkspaceRawImage,
    WorkspaceRoot,
    build_workspace_roots,
    is_valid_git_worktree_root_id,
    make_git_worktree_root_id,
    resolve_workspace_root,
)
from conflua.application.workspace_files.path_policy import (
    delivery_raster_image_media_type,
    detect_binary,
    detect_line_ending,
    infer_language_hint,
    normalize_relative_path,
    raw_image_media_type,
    resolve_sandboxed_path,
)
from conflua.application.workspace_files.service import WorkspaceFilesService
from conflua.domain.rooms.models import Channel

NOW = datetime(2026, 12, 26, 12, tzinfo=UTC)


def _channel(
    channel_id: str,
    name: str,
    working_path: str,
    *,
    status: str = "active",
    workspace_kind: str = "existing",
    branch: str | None = None,
    is_default: bool = False,
) -> Channel:
    return Channel(
        id=channel_id,
        room_id="0ROOM00000001",
        name=name,
        working_path=working_path,
        is_default=is_default,
        status=status,  # type: ignore[arg-type]
        workspace_kind=workspace_kind,  # type: ignore[arg-type]
        branch=branch,
        created_at=NOW,
    )


def test_build_workspace_roots_deduplicates_main_worktrees_and_archived(tmp_path: Path) -> None:
    main = tmp_path / "main-repo"
    wt_a = tmp_path / "wt-a"
    wt_b = tmp_path / "wt-b"
    channels = [
        _channel("0CH0000000001", "默认", str(main), is_default=True),
        _channel("0CH0000000002", "普通频道", str(main)),
        _channel(
            "0CH0000000003",
            "特性 A",
            str(wt_a),
            workspace_kind="worktree",
            branch="conflua/feat-a",
        ),
        _channel(
            "0CH0000000004",
            "特性 A 复用",
            str(wt_a),
            workspace_kind="worktree",
            branch="conflua/feat-a",
        ),
        _channel(
            "0CH0000000005",
            "归档 WT",
            str(wt_b),
            status="archived",
            workspace_kind="worktree",
            branch="conflua/feat-b",
        ),
    ]

    roots = build_workspace_roots(str(main), channels)
    assert [item.root_id for item in roots] == ["main", "channel:0CH0000000003"]
    assert roots[0].kind == "main"
    assert roots[0].channel_id is None
    assert roots[0].channel_name is None
    assert roots[0].label == "main-repo"
    assert roots[1].kind == "worktree"
    assert roots[1].label == "特性 A"
    assert roots[1].channel_id == "0CH0000000003"
    assert roots[1].branch == "conflua/feat-a"

    assert resolve_workspace_root(roots, "main") == roots[0]
    assert resolve_workspace_root(roots, "channel:0CH0000000003") == roots[1]

    for invalid_id in ("channel:0CH0000000002", "channel:0CH0000000005", "channel:OTHER_ROOM"):
        with pytest.raises(WorkspaceFilesError) as exc_info:
            resolve_workspace_root(roots, invalid_id)
        assert exc_info.value.status_code == 404
        assert exc_info.value.code == "workspace_root_not_found"


def test_build_workspace_roots_merges_git_worktrees_with_three_tier_dedup(tmp_path: Path) -> None:
    main = tmp_path / "main-repo"
    wt_channel = tmp_path / "wt-channel"
    wt_external = tmp_path / "wt-external"
    wt_detached = tmp_path / "wt-detached"
    channels = [
        _channel("0CH0000000001", "默认", str(main), is_default=True),
        _channel(
            "0CH0000000003",
            "渠道工作树",
            str(wt_channel),
            workspace_kind="worktree",
            branch="conflua/ch",
        ),
        _channel(
            "0CH0000000004",
            "已归档工作树",
            str(wt_external),
            status="archived",
            workspace_kind="worktree",
            branch="conflua/archived",
        ),
    ]
    git_worktrees = [
        GitWorktreeInfo(path=str(main), branch="develop"),
        GitWorktreeInfo(path=str(wt_channel), branch="conflua/ch"),
        GitWorktreeInfo(path=str(wt_external), branch="feat/external"),
        GitWorktreeInfo(path=str(wt_external), branch="feat/external"),
        GitWorktreeInfo(path=str(wt_detached), branch=None),
        GitWorktreeInfo(path="   ", branch="ignored"),
    ]

    roots = build_workspace_roots(str(main), channels, git_worktrees=git_worktrees)
    expected_ext_id = make_git_worktree_root_id(str(wt_external))
    expected_det_id = make_git_worktree_root_id(str(wt_detached))

    assert is_valid_git_worktree_root_id(expected_ext_id)
    assert not is_valid_git_worktree_root_id("worktree:")
    assert not is_valid_git_worktree_root_id("worktree:UPPERCASE123")
    assert not is_valid_git_worktree_root_id("worktree:1234")
    assert make_git_worktree_root_id(str(wt_external).replace("\\", "/")) == expected_ext_id

    assert [item.root_id for item in roots] == [
        "main",
        "channel:0CH0000000003",
        expected_ext_id,
        expected_det_id,
    ]
    # Active channel keeps its channel:<id> metadata and is not duplicated by git worktree entry
    assert roots[1].label == "渠道工作树"
    assert roots[1].channel_id == "0CH0000000003"
    # Unbound / archived-channel git worktree is discovered as worktree:<hash12>
    assert roots[2].kind == "worktree"
    assert roots[2].label == "wt-external"
    assert roots[2].branch == "feat/external"
    assert roots[2].channel_id is None
    assert roots[2].channel_name is None
    assert roots[2].is_git_repo is True
    assert roots[3].branch is None
    assert roots[3].is_git_repo is True

    assert resolve_workspace_root(roots, expected_ext_id) == roots[2]
    with pytest.raises(WorkspaceFilesError) as forged_exc:
        resolve_workspace_root(roots, "worktree:deadbeef0000")
    assert forged_exc.value.status_code == 404
    assert forged_exc.value.code == "workspace_root_not_found"


@pytest.mark.parametrize(
    ("raw", "expected"),
    [
        ("", ""),
        ("   ", ""),
        (".", ""),
        ("src/app.py", "src/app.py"),
        (r"src\sub\app.py", "src/sub/app.py"),
        ("./src/./app.py", "src/app.py"),
        ("docs/plan/", "docs/plan"),
    ],
)
def test_normalize_relative_path_accepts_safe_paths(raw: str, expected: str) -> None:
    assert normalize_relative_path(raw, allow_empty=True) == expected


@pytest.mark.parametrize(
    ("raw", "expected_status", "expected_code"),
    [
        ("/etc/passwd", 422, "workspace_path_invalid"),
        (r"\Windows\System32", 422, "workspace_path_invalid"),
        (r"\\server\share\file", 422, "workspace_path_invalid"),
        ("C:/secret.txt", 422, "workspace_path_invalid"),
        ("C:relative.txt", 422, "workspace_path_invalid"),
        ("../outside.txt", 422, "workspace_path_invalid"),
        ("src/../../outside.txt", 422, "workspace_path_invalid"),
        ("bad\x00file.txt", 422, "workspace_path_invalid"),
        ("bad\nfile.txt", 422, "workspace_path_invalid"),
        (".git", 403, "workspace_path_forbidden"),
        (".git/config", 403, "workspace_path_forbidden"),
        (".GIT/HEAD", 403, "workspace_path_forbidden"),
        ("sub/.git/config", 403, "workspace_path_forbidden"),
    ],
)
def test_normalize_relative_path_rejects_unsafe_paths(
    raw: str, expected_status: int, expected_code: str
) -> None:
    with pytest.raises(WorkspaceFilesError) as exc_info:
        normalize_relative_path(raw, allow_empty=True)
    assert exc_info.value.status_code == expected_status
    assert exc_info.value.code == expected_code


def test_normalize_relative_path_requires_non_empty_when_disallowed() -> None:
    for raw in ("", ".", "   "):
        with pytest.raises(WorkspaceFilesError) as exc_info:
            normalize_relative_path(raw, allow_empty=False)
        assert exc_info.value.status_code == 422
        assert exc_info.value.code == "workspace_path_invalid"


def test_resolve_sandboxed_path_blocks_symlink_and_junction_escape(tmp_path: Path) -> None:
    root = tmp_path / "root"
    outside = tmp_path / "outside"
    root.mkdir()
    outside.mkdir()
    (root / "ok.txt").write_text("ok", encoding="utf-8")
    (root / ".git").mkdir()
    (root / ".git" / "config").write_text("secret", encoding="utf-8")
    (outside / "secret.txt").write_text("top-secret", encoding="utf-8")

    _root_res, target, rel = resolve_sandboxed_path(root, "ok.txt", allow_empty=False)
    assert rel == "ok.txt"
    assert target.read_text(encoding="utf-8") == "ok"

    with pytest.raises(WorkspaceFilesError) as missing_exc:
        resolve_sandboxed_path(root, "gone.txt", allow_empty=False, allow_missing=False)
    assert missing_exc.value.status_code == 404

    _, missing_target, missing_rel = resolve_sandboxed_path(
        root, "gone.txt", allow_empty=False, allow_missing=True
    )
    assert missing_rel == "gone.txt"
    assert missing_target == root.resolve() / "gone.txt"

    symlink_path = root / "escape-link.txt"
    try:
        symlink_path.symlink_to(outside / "secret.txt")
    except OSError:
        symlink_created = False
    else:
        symlink_created = True
    if symlink_created:
        with pytest.raises(WorkspaceFilesError) as sym_exc:
            resolve_sandboxed_path(root, "escape-link.txt", allow_empty=False)
        assert sym_exc.value.status_code == 403
        assert sym_exc.value.code == "workspace_path_forbidden"

    git_symlink = root / "git-link"
    try:
        git_symlink.symlink_to(root / ".git" / "config")
    except OSError:
        git_sym_created = False
    else:
        git_sym_created = True
    if git_sym_created:
        with pytest.raises(WorkspaceFilesError) as git_exc:
            resolve_sandboxed_path(root, "git-link", allow_empty=False)
        assert git_exc.value.status_code == 403
        assert git_exc.value.code == "workspace_path_forbidden"

    if os.name == "nt":
        junction_path = root / "escape-junction"
        result = subprocess.run(
            ["cmd", "/c", "mklink", "/J", str(junction_path), str(outside)],
            capture_output=True,
            check=False,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
        if result.returncode == 0:
            with pytest.raises(WorkspaceFilesError) as junc_exc:
                resolve_sandboxed_path(root, "escape-junction/secret.txt", allow_empty=False)
            assert junc_exc.value.status_code == 403
            assert junc_exc.value.code == "workspace_path_forbidden"


def test_detect_binary_line_ending_and_language_hint() -> None:
    assert detect_binary(b"hello world") is False
    assert detect_binary(b"hello\x00world") is True
    assert detect_binary(b"a" * 9000 + b"\x00") is True
    assert detect_binary(b"\xff\xfe\xfd") is True
    # Split 3-byte UTF-8 character at end of prefix buffer should not be flagged as binary
    chinese_prefix = ("a" * 8190 + "中").encode()[:8192]
    assert detect_binary(chinese_prefix, is_prefix=True) is False

    assert detect_line_ending("single") == "none"
    assert detect_line_ending("a\nb\n") == "lf"
    assert detect_line_ending("a\r\nb\r\n") == "crlf"
    assert detect_line_ending("a\rb\r") == "cr"
    assert detect_line_ending("a\r\nb\n") == "mixed"

    assert infer_language_hint("src/app.py") == "python"
    assert infer_language_hint("web/src/App.vue") == "html"
    assert infer_language_hint("Dockerfile") == "dockerfile"
    assert infer_language_hint(".env.local") == "dotenv"
    assert infer_language_hint("notes.unknownext") == "plaintext"

    assert raw_image_media_type("assets/a.PNG") == "image/png"
    assert raw_image_media_type("a.jpg") == "image/jpeg"
    assert raw_image_media_type("a.jpeg") == "image/jpeg"
    assert raw_image_media_type("a.gif") == "image/gif"
    assert raw_image_media_type("a.webp") == "image/webp"
    assert raw_image_media_type("a.svg") == "image/svg+xml"
    assert raw_image_media_type("a.ico") == "image/x-icon"
    assert raw_image_media_type("a.bmp") == "image/bmp"
    assert raw_image_media_type("a.avif") == "image/avif"
    for non_img in ("app.py", ".env", "index.html", "bundle.js", "README.md"):
        assert raw_image_media_type(non_img) is None

    assert delivery_raster_image_media_type("shot.png") == "image/png"
    assert delivery_raster_image_media_type("shot.JPG") == "image/jpeg"
    assert delivery_raster_image_media_type("shot.jpeg") == "image/jpeg"
    assert delivery_raster_image_media_type("shot.webp") == "image/webp"
    assert delivery_raster_image_media_type("shot.gif") == "image/gif"
    for excluded in ("logo.svg", "fav.ico", "pic.bmp", "pic.avif", "app.py"):
        assert delivery_raster_image_media_type(excluded) is None


class _FakeFileReader:
    def __init__(self) -> None:
        self.searched_root_ids: list[str] = []

    def list_tree(
        self, root: WorkspaceRoot, path: str, *, include_hidden: bool, limit: int
    ) -> WorkspaceTreeResponse:
        return WorkspaceTreeResponse(
            root_id=root.root_id,
            root_path=root.path,
            current_path=path,
            entries=[],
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
        self.searched_root_ids = [item.root_id for item in roots]
        return WorkspaceSearchResponse(
            query=query,
            matches=[
                WorkspaceSearchMatch(
                    root_id=item.root_id,
                    root_label=item.label,
                    path="README.md",
                    name="README.md",
                    directory="",
                )
                for item in roots
            ][:limit],
            truncated=False,
        )

    def read_file(self, root: WorkspaceRoot, path: str, *, max_bytes: int) -> WorkspaceFileResponse:
        return WorkspaceFileResponse(
            root_id=root.root_id,
            path=path,
            content="hi",
            size=2,
            mtime_ms=1,
            is_binary=False,
            truncated=False,
            encoding="utf-8",
            line_ending="none",
            language_hint="plaintext",
        )

    def read_raw_image(
        self, root: WorkspaceRoot, path: str, *, max_bytes: int
    ) -> WorkspaceRawImage:
        return WorkspaceRawImage(path=Path(root.path) / path, media_type="image/png", size=16)


class _FakeGitReader:
    def probe_root(self, root_path: str) -> tuple[bool, str | None]:
        return (True, "develop") if root_path.endswith("main") else (False, None)

    def list_worktrees(self, root_path: str) -> list[GitWorktreeInfo]:
        return []

    def changes(self, root: WorkspaceRoot, *, max_files: int) -> WorkspaceGitRootChanges:
        files = (
            [WorkspaceGitFileChange(path="a.py", status="M", insertions=2, deletions=1)]
            if root.root_id == "main"
            else []
        )
        return WorkspaceGitRootChanges(
            root_id=root.root_id,
            root_label=root.label,
            kind=root.kind,
            channel_id=root.channel_id,
            channel_name=root.channel_name,
            is_git_repo=root.root_id == "main",
            branch="develop" if root.root_id == "main" else None,
            head_sha="abc123" if root.root_id == "main" else None,
            files=files,
            truncated=False,
        )

    def diff(
        self, root: WorkspaceRoot, path: str, *, max_bytes: int, max_unified_chars: int
    ) -> WorkspaceGitDiffResponse:
        return WorkspaceGitDiffResponse(
            root_id=root.root_id,
            path=path,
            old_path=None,
            status="M",
            language_hint="python",
            original_exists=True,
            modified_exists=True,
            original_content="old",
            modified_content="new",
            is_binary=False,
            truncated=False,
            unified_diff="--- a/a.py\n+++ b/a.py\n",
        )


def test_service_aggregates_multi_root_search_and_git_changes() -> None:
    roots = [
        WorkspaceRoot(
            root_id="main",
            kind="main",
            label="main",
            branch=None,
            channel_id=None,
            channel_name=None,
            path="D:/repo/main",
        ),
        WorkspaceRoot(
            root_id="channel:0CH1",
            kind="worktree",
            label="wt",
            branch="feat/wt",
            channel_id="0CH1",
            channel_name="wt",
            path="D:/repo/wt",
        ),
    ]
    file_reader = _FakeFileReader()
    git_reader = _FakeGitReader()
    service = WorkspaceFilesService(file_reader, git_reader)

    listed = service.list_roots("0R1", roots)
    assert listed.room_id == "0R1"
    assert [(r.root_id, r.is_git_repo, r.branch) for r in listed.roots] == [
        ("main", True, "develop"),
        ("channel:0CH1", False, None),
    ]

    all_search = service.search(roots, query="read", root_id=None, limit=10)
    assert file_reader.searched_root_ids == ["main", "channel:0CH1"]
    assert len(all_search.matches) == 2

    one_search = service.search(roots, query="read", root_id="channel:0CH1", limit=10)
    assert file_reader.searched_root_ids == ["channel:0CH1"]
    assert len(one_search.matches) == 1

    all_changes = service.git_changes("0R1", roots, root_id=None)
    assert all_changes.total_count == 1
    assert [r.root_id for r in all_changes.roots] == ["main", "channel:0CH1"]
    assert all_changes.roots[1].is_git_repo is False
    assert all_changes.roots[1].files == []

    one_changes = service.git_changes("0R1", roots, root_id="main")
    assert one_changes.total_count == 1
    assert len(one_changes.roots) == 1
