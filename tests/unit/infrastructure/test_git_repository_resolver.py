from __future__ import annotations

import os
import subprocess
from pathlib import Path
from unittest.mock import Mock

import pytest

from conflua.infrastructure.git.repository import GitRepositoryResolver


def test_resolver_prefers_origin_and_refreshes_on_config_mtime_change(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    repo = tmp_path / "repo"
    git_dir = repo / ".git"
    git_dir.mkdir(parents=True)
    config = git_dir / "config"
    config.write_text(
        '[remote "upstream"]\n'
        "\turl = https://github.com/other/upstream.git\n"
        '[remote "origin"]\n'
        "\turl = git@github.com:Preflite/Conflua.git\n",
        encoding="utf-8",
    )

    run_mock = Mock(side_effect=AssertionError("git subprocess should not run for standard config"))
    monkeypatch.setattr(subprocess, "run", run_mock)

    resolver = GitRepositoryResolver()
    assert resolver.resolve(str(repo)) == "github.com/preflite/conflua"
    # Second read hits cache
    assert resolver.resolve(str(repo)) == "github.com/preflite/conflua"

    # Update remote URL and bump mtime
    config.write_text(
        '[remote "origin"]\n\turl = https://user:pat_secret@gitlab.example.com:8443/Team/App.git\n',
        encoding="utf-8",
    )
    stat = os.stat(config)
    os.utime(config, ns=(stat.st_atime_ns, stat.st_mtime_ns + 5_000_000_000))

    assert resolver.resolve(str(repo)) == "gitlab.example.com:8443/team/app"
    run_mock.assert_not_called()


def test_resolver_falls_back_to_lexicographically_first_valid_remote_when_no_origin(
    tmp_path: Path,
) -> None:
    repo = tmp_path / "repo"
    (repo / ".git").mkdir(parents=True)
    (repo / ".git" / "config").write_text(
        '[remote "aaa-local"]\n'
        "\turl = /local/path/repo.git\n"
        '[remote "zeta"]\n'
        "\turl = https://github.com/org/zeta.git\n"
        '[remote "beta"]\n'
        "\turl = git@github.com:Org/Beta.git\n",
        encoding="utf-8",
    )

    resolver = GitRepositoryResolver()
    assert resolver.resolve(str(repo)) == "github.com/org/beta"


def test_resolver_supports_linked_worktree_gitdir_and_commondir_and_subdirectories(
    tmp_path: Path,
) -> None:
    main_git = tmp_path / "main" / ".git"
    worktree_meta = main_git / "worktrees" / "wt-1"
    worktree_meta.mkdir(parents=True)
    (main_git / "config").write_text(
        '[remote "origin"]\n\turl = ssh://git@github.com:22/Preflite/Conflua.git\n',
        encoding="utf-8",
    )
    (worktree_meta / "commondir").write_text("../..\n", encoding="utf-8")

    worktree_dir = tmp_path / "worktree-1"
    nested = worktree_dir / "src" / "pkg"
    nested.mkdir(parents=True)
    (worktree_dir / ".git").write_text(f"gitdir: {worktree_meta}\n", encoding="utf-8")

    resolver = GitRepositoryResolver()
    assert resolver.resolve(str(worktree_dir)) == "github.com/preflite/conflua"
    assert resolver.resolve(str(nested)) == "github.com/preflite/conflua"


def test_resolver_caches_non_git_and_missing_dirs_with_ttl(tmp_path: Path) -> None:
    now = 100.0
    resolver = GitRepositoryResolver(negative_ttl_seconds=10.0, monotonic_fn=lambda: now)

    missing = tmp_path / "missing"
    assert resolver.resolve(str(missing)) is None

    # Create git repo while negative cache TTL is still active -> cached None
    (missing / ".git").mkdir(parents=True)
    (missing / ".git" / "config").write_text(
        '[remote "origin"]\n\turl = https://github.com/preflite/conflua.git\n',
        encoding="utf-8",
    )
    now = 105.0
    assert resolver.resolve(str(missing)) is None

    # Advance beyond TTL -> detects newly created repo
    now = 111.0
    assert resolver.resolve(str(missing)) == "github.com/preflite/conflua"


def test_resolver_local_repo_without_remotes_returns_none_without_spawning_git(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    repo = tmp_path / "local-only"
    (repo / ".git").mkdir(parents=True)
    (repo / ".git" / "config").write_text(
        "[core]\n\trepositoryformatversion = 0\n\tbare = false\n",
        encoding="utf-8",
    )

    run_mock = Mock(side_effect=AssertionError("git subprocess should not run without includes"))
    monkeypatch.setattr(subprocess, "run", run_mock)

    resolver = GitRepositoryResolver()
    assert resolver.resolve(str(repo)) is None
    run_mock.assert_not_called()


def test_resolver_falls_back_to_git_config_with_create_no_window_on_includes(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    repo = tmp_path / "included-repo"
    (repo / ".git").mkdir(parents=True)
    (repo / ".git" / "config").write_text(
        "[include]\n\tpath = ~/.gitconfig.extra\n",
        encoding="utf-8",
    )

    calls: list[dict[str, object]] = []

    def fake_run(cmd: list[str], **kwargs: object) -> subprocess.CompletedProcess[str]:
        calls.append({"cmd": cmd, **kwargs})
        return subprocess.CompletedProcess(
            args=cmd,
            returncode=0,
            stdout="remote.origin.url https://github.com/preflite/conflua.git\n",
            stderr="",
        )

    monkeypatch.setattr(subprocess, "run", fake_run)

    resolver = GitRepositoryResolver(timeout_seconds=1.5)
    assert resolver.resolve(str(repo)) == "github.com/preflite/conflua"
    assert len(calls) == 1
    assert calls[0]["creationflags"] == getattr(subprocess, "CREATE_NO_WINDOW", 0)
    assert calls[0]["timeout"] == 1.5
    assert calls[0]["stdin"] is subprocess.DEVNULL
