from __future__ import annotations

import subprocess
from pathlib import Path

import pytest

from conflua.application.workspace_files.errors import WorkspaceFilesError
from conflua.application.workspace_files.models import WorkspaceRoot
from conflua.infrastructure.workspace_files.local_files import LocalWorkspaceFileReader
from conflua.infrastructure.workspace_files.local_git import (
    LocalWorkspaceGitReader,
    parse_numstat_z,
    parse_porcelain_z,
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
    (tmp_path / ".git").mkdir()
    (tmp_path / ".git" / "config").write_text("secret", encoding="utf-8")
    (tmp_path / ".env").write_text("KEY=1", encoding="utf-8")

    reader = LocalWorkspaceFileReader(is_windows=False)
    root = _root("main", tmp_path)

    default_tree = reader.list_tree(root, "", include_hidden=False, limit=50)
    assert [(e.name, e.kind, e.ignored) for e in default_tree.entries] == [
        ("node_modules", "dir", True),
        ("src", "dir", False),
        ("alpha.py", "file", False),
        ("zeta.txt", "file", False),
    ]
    assert default_tree.truncated is False

    hidden_tree = reader.list_tree(root, "", include_hidden=True, limit=3)
    assert hidden_tree.truncated is True
    assert [(e.name, e.hidden, e.ignored) for e in hidden_tree.entries] == [
        (".git", True, True),
        ("node_modules", False, True),
        ("src", False, False),
    ]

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
    (wt / "src" / "router_wt.py").write_text("w", encoding="utf-8")

    reader = LocalWorkspaceFileReader(is_windows=False)
    roots = [_root("main", main, label="main"), _root("channel:0CH1", wt, label="wt")]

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
