from __future__ import annotations

import os
import subprocess
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from unittest.mock import Mock

import pytest

from conflua.infrastructure.git import repository as git_repository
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


def test_resolver_times_out_deduplicates_singleflight_and_heals_on_unblock(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    repo = tmp_path / "blocked-repo"
    (repo / ".git").mkdir(parents=True)
    (repo / ".git" / "config").write_text(
        '[remote "origin"]\n\turl = https://github.com/example/blocked.git\n',
        encoding="utf-8",
    )

    entered = threading.Event()
    release = threading.Event()
    probe_calls = 0
    worker_daemons: list[bool] = []
    probe_lock = threading.Lock()
    original_find = git_repository._find_dot_git

    def blocking_find(start: Path) -> Path | None:
        nonlocal probe_calls
        with probe_lock:
            probe_calls += 1
            worker_daemons.append(threading.current_thread().daemon)
        entered.set()
        release.wait(timeout=5.0)
        return original_find(start)

    monkeypatch.setattr(git_repository, "_find_dot_git", blocking_find)

    now = 100.0
    resolver = GitRepositoryResolver(
        fs_timeout_seconds=0.05,
        blocked_cooldown_seconds=30.0,
        max_workers=2,
        monotonic_fn=lambda: now,
    )

    try:
        # 8 concurrent callers for the same hung path share 1 Singleflight probe and degrade fast
        started = time.monotonic()
        with ThreadPoolExecutor(max_workers=8) as pool:
            results = list(pool.map(lambda _: resolver.resolve(str(repo)), range(8)))
        elapsed = time.monotonic() - started

        assert results == [None] * 8
        assert elapsed < 1.0
        assert entered.is_set()
        assert probe_calls == 1
        assert worker_daemons == [True]

        # During cooldown, repeated calls short-circuit immediately without spawning new probes
        cooldown_start = time.monotonic()
        assert resolver.resolve(str(repo)) is None
        assert (time.monotonic() - cooldown_start) < 0.03
        assert probe_calls == 1

        # Even if cooldown expires while the original probe is still hung, never spawn a duplicate
        now = 140.0
        assert resolver.resolve(str(repo)) is None
        assert probe_calls == 1
    finally:
        release.set()

    # Wait briefly for the unblocked daemon probe to write back the real result and clear cooldown
    deadline = time.monotonic() + 2.0
    while time.monotonic() < deadline:
        with resolver._lock:
            if resolver._active_probes == 0:
                break
        time.sleep(0.01)

    assert resolver.resolve(str(repo)) == "github.com/example/blocked"


def test_resolver_returns_stale_cached_key_when_stat_blocks(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    repo = tmp_path / "stale-repo"
    (repo / ".git").mkdir(parents=True)
    config = repo / ".git" / "config"
    config.write_text(
        '[remote "origin"]\n\turl = https://github.com/example/stale.git\n',
        encoding="utf-8",
    )

    resolver = GitRepositoryResolver(fs_timeout_seconds=0.05, blocked_cooldown_seconds=30.0)
    assert resolver.resolve(str(repo)) == "github.com/example/stale"

    release = threading.Event()
    original_stat = os.stat

    def blocking_stat(
        path: int | str | bytes | os.PathLike[str] | os.PathLike[bytes],
        *,
        dir_fd: int | None = None,
        follow_symlinks: bool = True,
    ) -> os.stat_result:
        if str(path) == str(config):
            release.wait(timeout=5.0)
        return original_stat(path, dir_fd=dir_fd, follow_symlinks=follow_symlinks)

    monkeypatch.setattr(os, "stat", blocking_stat)
    try:
        assert resolver.resolve(str(repo)) == "github.com/example/stale"
    finally:
        release.set()


def test_resolver_fast_fails_when_probe_pool_is_saturated(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    repos = []
    for idx in range(3):
        repo = tmp_path / f"sat-{idx}"
        (repo / ".git").mkdir(parents=True)
        (repo / ".git" / "config").write_text(
            f'[remote "origin"]\n\turl = https://github.com/example/sat-{idx}.git\n',
            encoding="utf-8",
        )
        repos.append(repo)

    release = threading.Event()
    started_count = 0
    count_lock = threading.Lock()
    original_find = git_repository._find_dot_git

    def blocking_find(start: Path) -> Path | None:
        nonlocal started_count
        with count_lock:
            started_count += 1
        release.wait(timeout=5.0)
        return original_find(start)

    monkeypatch.setattr(git_repository, "_find_dot_git", blocking_find)

    resolver = GitRepositoryResolver(
        fs_timeout_seconds=0.04,
        blocked_cooldown_seconds=30.0,
        max_workers=2,
    )
    try:
        assert resolver.resolve(str(repos[0])) is None
        assert resolver.resolve(str(repos[1])) is None
        # Third distinct path hits saturation and returns immediately without spawning a 3rd thread
        sat_start = time.monotonic()
        assert resolver.resolve(str(repos[2])) is None
        assert (time.monotonic() - sat_start) < 0.03
        assert started_count == 2
    finally:
        release.set()

    deadline = time.monotonic() + 2.0
    while time.monotonic() < deadline:
        with resolver._lock:
            if resolver._active_probes == 0:
                break
        time.sleep(0.01)

    assert resolver.resolve(str(repos[2])) == "github.com/example/sat-2"
