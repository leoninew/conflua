from __future__ import annotations

import subprocess
from pathlib import Path

import pytest

from conflua.application.workspace_files.errors import WorkspaceFilesError
from conflua.application.workspace_files.models import GitWorktreeInfo, WorkspaceRoot
from conflua.infrastructure.workspace_files.local_files import LocalWorkspaceFileReader
from conflua.infrastructure.workspace_files.local_git import (
    LocalWorkspaceGitReader,
    parse_numstat_z,
    parse_porcelain_z,
    parse_worktree_list_porcelain,
)


def _root(root_id: str, path: Path, *, label: str | None = None) -> WorkspaceRoot:
    return WorkspaceRoot(
        root_id=root_id,
        kind="main" if root_id == "main" else "worktree",
        label=label or path.name,
        branch=None,
        channel_id=None if root_id == "main" else root_id.removeprefix("channel:"),
        channel_name=None if root_id == "main" else label or path.name,
        path=path.as_posix(),
    )


def test_local_file_reader_tree_sorting_hidden_ignored_and_limit(tmp_path: Path) -> None:
    (tmp_path / "zeta.txt").write_text("z", encoding="utf-8")
    (tmp_path / "alpha.py").write_text("a", encoding="utf-8")
    (tmp_path / "src").mkdir()
    (tmp_path / "node_modules").mkdir()
    (tmp_path / ".github").mkdir()
    (tmp_path / ".git").mkdir()
    (tmp_path / ".git" / "config").write_text("secret", encoding="utf-8")
    (tmp_path / ".env").write_text("KEY=1", encoding="utf-8")
    (tmp_path / ".env.local").write_text("KEY=2", encoding="utf-8")

    reader = LocalWorkspaceFileReader(is_windows=False)
    root = _root("main", tmp_path)

    hidden_included = reader.list_tree(root, "", include_hidden=True, limit=50)
    assert hidden_included.truncated is False
    assert [(e.name, e.kind, e.hidden, e.ignored) for e in hidden_included.entries] == [
        (".github", "dir", True, False),
        ("node_modules", "dir", False, True),
        ("src", "dir", False, False),
        (".env", "file", True, False),
        (".env.local", "file", True, False),
        ("alpha.py", "file", False, False),
        ("zeta.txt", "file", False, False),
    ]
    assert all(e.name.casefold() != ".git" for e in hidden_included.entries)

    limited_tree = reader.list_tree(root, "", include_hidden=True, limit=3)
    assert limited_tree.truncated is True
    assert [(e.name, e.hidden, e.ignored) for e in limited_tree.entries] == [
        (".github", True, False),
        ("node_modules", False, True),
        ("src", False, False),
    ]

    hidden_excluded = reader.list_tree(root, "", include_hidden=False, limit=50)
    assert [(e.name, e.kind, e.ignored) for e in hidden_excluded.entries] == [
        ("node_modules", "dir", True),
        ("src", "dir", False),
        ("alpha.py", "file", False),
        ("zeta.txt", "file", False),
    ]
    assert hidden_excluded.truncated is False

    # Linked worktree uses a `.git` pointer file; exclude it even when include_hidden=True
    wt_dir = tmp_path / "linked-wt"
    wt_dir.mkdir()
    (wt_dir / ".git").write_text("gitdir: ../main/.git/worktrees/linked-wt\n", encoding="utf-8")
    (wt_dir / ".env.local").write_text("WT=1", encoding="utf-8")
    wt_tree = reader.list_tree(
        _root("worktree:0123456789ab", wt_dir), "", include_hidden=True, limit=50
    )
    assert [e.name for e in wt_tree.entries] == [".env.local"]

    with pytest.raises(WorkspaceFilesError) as git_exc:
        reader.list_tree(root, ".git", include_hidden=True, limit=50)
    assert git_exc.value.status_code == 403
    assert git_exc.value.code == "workspace_path_forbidden"

    with pytest.raises(WorkspaceFilesError) as not_dir_exc:
        reader.list_tree(root, "alpha.py", include_hidden=False, limit=50)
    assert not_dir_exc.value.status_code == 422
    assert not_dir_exc.value.code == "workspace_not_a_directory"


def test_local_file_reader_search_multi_root_ignores_and_bounds(tmp_path: Path) -> None:
    main = tmp_path / "main"
    wt = tmp_path / "wt"
    (main / "src").mkdir(parents=True)
    (main / "node_modules" / "pkg").mkdir(parents=True)
    (main / ".git").mkdir(parents=True)
    (wt / "src").mkdir(parents=True)
    (main / "src" / "router.py").write_text("r", encoding="utf-8")
    (main / "node_modules" / "pkg" / "router.js").write_text("x", encoding="utf-8")
    (main / ".git" / "router").write_text("x", encoding="utf-8")
    (wt / ".git").write_text("gitdir: ../main/.git/worktrees/wt\n", encoding="utf-8")
    (wt / ".gitignore").write_text("*.pyc\n", encoding="utf-8")
    (wt / "src" / "router_wt.py").write_text("w", encoding="utf-8")

    reader = LocalWorkspaceFileReader(is_windows=False)
    roots = [_root("main", main, label="main"), _root("channel:0CH1", wt, label="wt")]

    git_search = reader.search_paths(roots, "git", limit=10, timeout_seconds=2.0)
    assert [(m.root_id, m.path) for m in git_search.matches] == [("channel:0CH1", ".gitignore")]

    result = reader.search_paths(roots, "router", limit=10, timeout_seconds=2.0)
    assert result.truncated is False
    assert [(m.root_id, m.path, m.directory) for m in result.matches] == [
        ("main", "src/router.py", "src"),
        ("channel:0CH1", "src/router_wt.py", "src"),
    ]

    limited = reader.search_paths(roots, "router", limit=1, timeout_seconds=2.0)
    assert limited.truncated is True
    assert len(limited.matches) == 1

    ticks = iter([0.0, 0.0, 5.0, 5.0])
    timeout_reader = LocalWorkspaceFileReader(is_windows=False, monotonic_fn=lambda: next(ticks))
    timed_out = timeout_reader.search_paths(roots, "router", limit=10, timeout_seconds=2.0)
    assert timed_out.truncated is True

    capped_reader = LocalWorkspaceFileReader(is_windows=False, max_search_nodes=1)
    capped = capped_reader.search_paths(roots, "router", limit=10, timeout_seconds=2.0)
    assert capped.truncated is True


def test_local_file_reader_read_file_limits_and_binary(tmp_path: Path) -> None:
    (tmp_path / "hello.py").write_bytes(b"print('hi')\r\n")
    (tmp_path / "big.txt").write_text("x" * 200, encoding="utf-8")
    (tmp_path / "bin.dat").write_bytes(b"\x89PNG\r\n\x1a\n\x00\x00")
    (tmp_path / "big.bin").write_bytes(b"\x00" * 200)
    (tmp_path / "latin1.txt").write_bytes(b"\xff\xfehello")
    (tmp_path / "dir").mkdir()

    reader = LocalWorkspaceFileReader(is_windows=False)
    root = _root("main", tmp_path)

    text_resp = reader.read_file(root, "hello.py", max_bytes=1024)
    assert text_resp.content == "print('hi')\r\n"
    assert text_resp.is_binary is False
    assert text_resp.truncated is False
    assert text_resp.encoding == "utf-8"
    assert text_resp.line_ending == "crlf"
    assert text_resp.language_hint == "python"

    big_resp = reader.read_file(root, "big.txt", max_bytes=100)
    assert big_resp.content == ""
    assert big_resp.truncated is True
    assert big_resp.is_binary is False
    assert big_resp.size == 200

    bin_resp = reader.read_file(root, "bin.dat", max_bytes=1024)
    assert bin_resp.content == ""
    assert bin_resp.is_binary is True
    assert bin_resp.truncated is False
    assert bin_resp.encoding == "binary"

    big_bin = reader.read_file(root, "big.bin", max_bytes=100)
    assert big_bin.content == ""
    assert big_bin.is_binary is True
    assert big_bin.truncated is True

    non_utf8 = reader.read_file(root, "latin1.txt", max_bytes=1024)
    assert non_utf8.content == ""
    assert non_utf8.is_binary is True

    with pytest.raises(WorkspaceFilesError) as dir_exc:
        reader.read_file(root, "dir", max_bytes=1024)
    assert dir_exc.value.status_code == 422
    assert dir_exc.value.code == "workspace_not_a_file"


def test_local_file_reader_read_raw_image_security_and_limits(tmp_path: Path) -> None:
    (tmp_path / "assets").mkdir()
    (tmp_path / ".git").mkdir()
    png_file = tmp_path / "assets" / "shot.PNG"
    png_file.write_bytes(b"\x89PNG\r\n\x1a\n1234")
    svg_file = tmp_path / "assets" / "logo.svg"
    svg_file.write_text("<svg xmlns='http://www.w3.org/2000/svg'/>", encoding="utf-8")
    big_png = tmp_path / "assets" / "huge.png"
    big_png.write_bytes(b"\x89PNG" + b"0" * 128)
    py_file = tmp_path / "app.py"
    py_file.write_text("print(1)\n", encoding="utf-8")
    html_file = tmp_path / "page.html"
    html_file.write_text("<script>alert(1)</script>", encoding="utf-8")
    (tmp_path / ".git" / "logo.png").write_bytes(b"\x89PNG")

    reader = LocalWorkspaceFileReader(is_windows=False)
    root = _root("main", tmp_path)

    resolved_png = reader.read_raw_image(root, "assets/shot.PNG", max_bytes=1024)
    assert resolved_png.path == png_file.resolve()
    assert resolved_png.media_type == "image/png"
    assert resolved_png.size == 12

    resolved_svg = reader.read_raw_image(root, "assets/logo.svg", max_bytes=1024)
    assert resolved_svg.path == svg_file.resolve()
    assert resolved_svg.media_type == "image/svg+xml"

    for unsupported in ("app.py", "page.html"):
        with pytest.raises(WorkspaceFilesError) as media_exc:
            reader.read_raw_image(root, unsupported, max_bytes=1024)
        assert media_exc.value.status_code == 415
        assert media_exc.value.code == "workspace_unsupported_media_type"

    with pytest.raises(WorkspaceFilesError) as large_exc:
        reader.read_raw_image(root, "assets/huge.png", max_bytes=64)
    assert large_exc.value.status_code == 413
    assert large_exc.value.code == "workspace_file_too_large"

    with pytest.raises(WorkspaceFilesError) as dir_exc:
        reader.read_raw_image(root, "assets", max_bytes=1024)
    assert dir_exc.value.status_code == 422
    assert dir_exc.value.code == "workspace_not_a_file"

    with pytest.raises(WorkspaceFilesError) as missing_exc:
        reader.read_raw_image(root, "assets/missing.png", max_bytes=1024)
    assert missing_exc.value.status_code == 404
    assert missing_exc.value.code == "workspace_file_not_found"

    with pytest.raises(WorkspaceFilesError) as git_exc:
        reader.read_raw_image(root, ".git/logo.png", max_bytes=1024)
    assert git_exc.value.status_code == 403
    assert git_exc.value.code == "workspace_path_forbidden"

    with pytest.raises(WorkspaceFilesError) as traversal_exc:
        reader.read_raw_image(root, "../escape.png", max_bytes=1024)
    assert traversal_exc.value.status_code == 422
    assert traversal_exc.value.code == "workspace_path_invalid"


def test_parse_porcelain_z_and_numstat_z_deduplicates_head_relative() -> None:
    porcelain = (
        b"MM src/app.py\x00"
        b"A  src/new.py\x00"
        b"AD src/temp.py\x00"
        b" D src/old.py\x00"
        b"?? docs/note.md\x00"
        b"RM src/renamed.py\x00src/before.py\x00"
        b"UU src/conflict.py\x00"
        b"M  .git/config\x00"
    )
    entries = parse_porcelain_z(porcelain)
    assert sorted(entries) == [
        "docs/note.md",
        "src/app.py",
        "src/conflict.py",
        "src/new.py",
        "src/old.py",
        "src/renamed.py",
        "src/temp.py",
    ]
    assert entries["src/app.py"].status == "M"
    assert entries["src/new.py"].status == "A"
    assert entries["src/temp.py"].status == "D"
    assert entries["src/old.py"].status == "D"
    assert entries["docs/note.md"].status == "?"
    assert entries["src/renamed.py"].status == "R"
    assert entries["src/renamed.py"].old_path == "src/before.py"
    assert entries["src/conflict.py"].status == "U"

    numstat = (
        b"5\t2\tsrc/app.py\x00"
        b"-\t-\tassets/logo.png\x00"
        b"3\t1\t\x00src/before.py\x00src/renamed.py\x00"
    )
    stats = parse_numstat_z(numstat)
    assert stats == {
        "src/app.py": (5, 2),
        "assets/logo.png": (None, None),
        "src/renamed.py": (3, 1),
    }


def test_local_git_reader_changes_diff_timeout_and_non_git(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    root = _root("main", tmp_path)
    (tmp_path / "src").mkdir()
    (tmp_path / "src" / "renamed.py").write_bytes(b"line1\nline2-new\n")
    (tmp_path / "untracked.txt").write_bytes(b"hello\n")

    calls: list[tuple[list[str], dict[str, str]]] = []

    def fake_run(
        cmd: list[str],
        **kwargs: object,
    ) -> subprocess.CompletedProcess[bytes]:
        env = kwargs.get("env")
        assert isinstance(env, dict)
        assert env.get("GIT_OPTIONAL_LOCKS") == "0"
        assert env.get("GIT_TERMINAL_PROMPT") == "0"
        assert kwargs.get("stdin") is subprocess.DEVNULL
        assert kwargs.get("shell", False) is False
        calls.append((cmd, env))
        args = cmd[3:]
        if args == ["rev-parse", "--is-inside-work-tree"]:
            return subprocess.CompletedProcess(cmd, 0, b"true\n", b"")
        if args == ["symbolic-ref", "--quiet", "--short", "HEAD"]:
            return subprocess.CompletedProcess(cmd, 0, b"develop\n", b"")
        if args == ["rev-parse", "--verify", "--quiet", "HEAD^{commit}"]:
            return subprocess.CompletedProcess(cmd, 0, b"deadbeef\n", b"")
        if "status" in args:
            return subprocess.CompletedProcess(
                cmd,
                0,
                b"RM src/renamed.py\x00src/original.py\x00?? untracked.txt\x00",
                b"",
            )
        if args == ["-c", "core.quotepath=false", "diff", "HEAD", "--numstat", "-z"]:
            return subprocess.CompletedProcess(
                cmd, 0, b"1\t1\t\x00src/original.py\x00src/renamed.py\x00", b""
            )
        if args == ["cat-file", "-t", "HEAD:src/original.py"]:
            return subprocess.CompletedProcess(cmd, 0, b"blob\n", b"")
        if args == ["cat-file", "-t", "HEAD:src"]:
            return subprocess.CompletedProcess(cmd, 0, b"tree\n", b"")
        if args == ["cat-file", "-s", "HEAD:src/original.py"]:
            return subprocess.CompletedProcess(cmd, 0, b"12\n", b"")
        if args == ["show", "HEAD:src/original.py"]:
            return subprocess.CompletedProcess(cmd, 0, b"line1\nline2\n", b"")
        return subprocess.CompletedProcess(cmd, 1, b"", b"not found")

    monkeypatch.setattr(subprocess, "run", fake_run)
    reader = LocalWorkspaceGitReader(timeout_seconds=5.0)

    is_git, branch = reader.probe_root(root.path)
    assert (is_git, branch) == (True, "develop")

    changes = reader.changes(root, max_files=100)
    assert changes.is_git_repo is True
    assert changes.branch == "develop"
    assert changes.head_sha == "deadbeef"
    assert [(f.path, f.old_path, f.status, f.insertions, f.deletions) for f in changes.files] == [
        ("src/renamed.py", "src/original.py", "R", 1, 1),
        ("untracked.txt", None, "?", None, None),
    ]

    rename_diff = reader.diff(root, "src/renamed.py", max_bytes=1024, max_unified_chars=4096)
    assert rename_diff.status == "R"
    assert rename_diff.old_path == "src/original.py"
    assert rename_diff.original_exists is True
    assert rename_diff.modified_exists is True
    assert rename_diff.original_content == "line1\nline2\n"
    assert rename_diff.modified_content == "line1\nline2-new\n"
    assert "-line2\n+line2-new\n" in rename_diff.unified_diff

    untracked_diff = reader.diff(root, "untracked.txt", max_bytes=1024, max_unified_chars=4096)
    assert untracked_diff.status == "?"
    assert untracked_diff.original_exists is False
    assert untracked_diff.original_content == ""
    assert untracked_diff.modified_exists is True
    assert untracked_diff.modified_content == "hello\n"
    assert "+hello\n" in untracked_diff.unified_diff

    with pytest.raises(WorkspaceFilesError) as dir_diff_exc:
        reader.diff(root, "src", max_bytes=1024, max_unified_chars=4096)
    assert dir_diff_exc.value.status_code == 422
    assert dir_diff_exc.value.code == "workspace_not_a_file"

    def timeout_run(cmd: list[str], **_kwargs: object) -> subprocess.CompletedProcess[bytes]:
        if cmd[3:] == ["rev-parse", "--is-inside-work-tree"]:
            return subprocess.CompletedProcess(cmd, 0, b"true\n", b"")
        raise subprocess.TimeoutExpired(cmd, timeout=5.0)

    monkeypatch.setattr(subprocess, "run", timeout_run)
    with pytest.raises(WorkspaceFilesError) as timeout_exc:
        reader.changes(root, max_files=100)
    assert timeout_exc.value.status_code == 503
    assert timeout_exc.value.code == "workspace_git_timeout"

    def missing_git(_cmd: list[str], **_kwargs: object) -> subprocess.CompletedProcess[bytes]:
        raise FileNotFoundError("git")

    monkeypatch.setattr(subprocess, "run", missing_git)
    non_git = reader.changes(root, max_files=100)
    assert non_git.is_git_repo is False
    assert non_git.files == []


def test_parse_worktree_list_porcelain_filters_and_parses_blocks(tmp_path: Path) -> None:
    main_dir = tmp_path / "main-repo"
    linked_dir = tmp_path / "wt with spaces"
    detached_dir = tmp_path / "wt-detached"
    bare_dir = tmp_path / "repo.git"
    prunable_dir = tmp_path / "wt-prunable"
    missing_dir = tmp_path / "does-not-exist"
    not_a_dir = tmp_path / "plain-file.txt"
    for directory in (main_dir, linked_dir, detached_dir, bare_dir, prunable_dir):
        directory.mkdir()
    not_a_dir.write_text("file", encoding="utf-8")

    porcelain = "\n".join(
        [
            f"worktree {main_dir.as_posix()}",
            "HEAD 1111111111111111111111111111111111111111",
            "branch refs/heads/develop",
            "",
            f"worktree {linked_dir.as_posix()}",
            "HEAD 2222222222222222222222222222222222222222",
            "branch refs/heads/conflua/file-workbench",
            "",
            f"worktree {detached_dir.as_posix()}",
            "HEAD 3333333333333333333333333333333333333333",
            "detached",
            "",
            f"worktree {bare_dir.as_posix()}",
            "bare",
            "",
            f"worktree {prunable_dir.as_posix()}",
            "HEAD 4444444444444444444444444444444444444444",
            "branch refs/heads/stale",
            "prunable gitdir file points to non-existent location",
            "",
            f"worktree {missing_dir.as_posix()}",
            "HEAD 5555555555555555555555555555555555555555",
            "branch refs/heads/missing",
            "",
            f"worktree {not_a_dir.as_posix()}",
            "HEAD 6666666666666666666666666666666666666666",
            "branch refs/heads/notdir",
            "",
        ]
    ).encode("utf-8")

    parsed = parse_worktree_list_porcelain(porcelain)
    assert parsed == [
        GitWorktreeInfo(path=main_dir.as_posix(), branch="develop"),
        GitWorktreeInfo(path=linked_dir.as_posix(), branch="conflua/file-workbench"),
        GitWorktreeInfo(path=detached_dir.as_posix(), branch=None),
    ]


def test_local_git_reader_list_worktrees_and_degradation(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    main_dir = tmp_path / "main"
    linked_dir = tmp_path / "linked-wt"
    main_dir.mkdir()
    linked_dir.mkdir()

    def fake_run(cmd: list[str], **kwargs: object) -> subprocess.CompletedProcess[bytes]:
        env = kwargs.get("env")
        assert isinstance(env, dict)
        assert env.get("GIT_OPTIONAL_LOCKS") == "0"
        assert env.get("GIT_TERMINAL_PROMPT") == "0"
        assert kwargs.get("stdin") is subprocess.DEVNULL
        assert kwargs.get("shell", False) is False
        args = cmd[3:]
        if args == ["rev-parse", "--is-inside-work-tree"]:
            return subprocess.CompletedProcess(cmd, 0, b"true\n", b"")
        if args == ["worktree", "list", "--porcelain"]:
            payload = (
                f"worktree {main_dir.as_posix()}\n"
                "HEAD aaa\n"
                "branch refs/heads/develop\n\n"
                f"worktree {linked_dir.as_posix()}\n"
                "HEAD bbb\n"
                "branch refs/heads/feat/linked\n"
            ).encode()
            return subprocess.CompletedProcess(cmd, 0, payload, b"")
        return subprocess.CompletedProcess(cmd, 1, b"", b"")

    monkeypatch.setattr(subprocess, "run", fake_run)
    reader = LocalWorkspaceGitReader(timeout_seconds=5.0)
    assert reader.list_worktrees(main_dir.as_posix()) == [
        GitWorktreeInfo(path=main_dir.as_posix(), branch="develop"),
        GitWorktreeInfo(path=linked_dir.as_posix(), branch="feat/linked"),
    ]

    # Timeout degrades gracefully to empty list
    def timeout_run(cmd: list[str], **_kwargs: object) -> subprocess.CompletedProcess[bytes]:
        if cmd[3:] == ["rev-parse", "--is-inside-work-tree"]:
            return subprocess.CompletedProcess(cmd, 0, b"true\n", b"")
        raise subprocess.TimeoutExpired(cmd, timeout=5.0)

    monkeypatch.setattr(subprocess, "run", timeout_run)
    assert reader.list_worktrees(main_dir.as_posix()) == []

    # Non-git repo / missing git degrades gracefully to empty list
    def missing_git(_cmd: list[str], **_kwargs: object) -> subprocess.CompletedProcess[bytes]:
        raise FileNotFoundError("git")

    monkeypatch.setattr(subprocess, "run", missing_git)
    assert reader.list_worktrees(main_dir.as_posix()) == []
