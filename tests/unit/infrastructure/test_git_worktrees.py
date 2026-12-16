import subprocess
from pathlib import Path

import pytest

from conflua.domain.rooms.errors import RoomConflictError, RoomInputError
from conflua.infrastructure.git.worktrees import GitWorktrees


def _git(cwd: Path, *args: str) -> str:
    result = subprocess.run(
        ["git", "-C", str(cwd), *args],
        capture_output=True,
        text=True,
        encoding="utf-8",
        check=True,
    )
    return result.stdout.strip()


def _init_repo(repo: Path, *, initial_branch: str = "main") -> str:
    repo.mkdir(parents=True, exist_ok=True)
    _git(repo, "init", "-b", initial_branch)
    _git(repo, "config", "user.name", "Conflua Test")
    _git(repo, "config", "user.email", "test@conflua.local")
    (repo / "README.md").write_text("hello\n", encoding="utf-8")
    _git(repo, "add", "README.md")
    _git(repo, "commit", "-m", "initial")
    return _git(repo, "rev-parse", "HEAD")


def _commit_file(repo: Path, filename: str, content: str, message: str) -> str:
    target = repo / filename
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(content, encoding="utf-8")
    _git(repo, "add", filename)
    _git(repo, "commit", "-m", message)
    return _git(repo, "rev-parse", "HEAD")


def test_context_lists_branches_handles_detached_and_non_repo_states(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    driver = GitWorktrees()

    plain_dir = tmp_path / "plain"
    plain_dir.mkdir()
    plain_ctx = driver.context(str(plain_dir))
    assert not plain_ctx.is_git_repo
    assert not plain_ctx.is_repository_root
    assert plain_ctx.error_code == "worktree_git_failed"

    unborn_repo = tmp_path / "unborn"
    unborn_repo.mkdir()
    _git(unborn_repo, "init", "-b", "main")
    unborn_ctx = driver.context(str(unborn_repo))
    assert unborn_ctx.is_git_repo
    assert unborn_ctx.is_repository_root
    assert unborn_ctx.error_code == "worktree_git_failed"

    repo = tmp_path / "repo"
    head_sha = _init_repo(repo, initial_branch="main")
    _git(repo, "branch", "develop")
    _git(repo, "branch", "release/v1")
    _git(repo, "update-ref", "refs/remotes/origin/develop", head_sha)
    _git(repo, "symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/develop")

    sub_dir = repo / "nested"
    sub_dir.mkdir()
    sub_ctx = driver.context(str(sub_dir))
    assert sub_ctx.is_git_repo
    assert not sub_ctx.is_repository_root
    assert sub_ctx.error_code == "worktree_repository_root_required"

    _git(repo, "checkout", "release/v1")
    ctx = driver.context(str(repo))
    assert ctx.is_git_repo
    assert ctx.is_repository_root
    assert ctx.error_code is None
    assert ctx.current_branch == "release/v1"
    assert ctx.head_commit == head_sha
    assert ctx.head_short_commit is not None and head_sha.startswith(ctx.head_short_commit)
    assert ctx.branches == ("release/v1", "develop", "main", "origin/develop")

    _git(repo, "checkout", "--detach", head_sha)
    detached_ctx = driver.context(str(repo))
    assert detached_ctx.error_code is None
    assert detached_ctx.current_branch is None
    assert detached_ctx.head_commit == head_sha
    assert detached_ctx.branches == ("develop", "main", "release/v1", "origin/develop")

    def raise_os_error(*_args: object, **_kwargs: object) -> object:
        raise FileNotFoundError("git")

    monkeypatch.setattr(subprocess, "run", raise_os_error)
    unavailable_ctx = driver.context(str(repo))
    assert unavailable_ctx.error_code == "worktree_git_unavailable"


def test_resolve_base_supports_explicit_ref_default_branch_detached_and_missing(
    tmp_path: Path,
) -> None:
    driver = GitWorktrees()
    repo = tmp_path / "repo"
    main_sha = _init_repo(repo, initial_branch="main")
    _git(repo, "checkout", "-b", "develop")
    develop_sha = _commit_file(repo, "dev.txt", "dev\n", "dev commit")
    _git(repo, "checkout", "main")

    default_resolved = driver.resolve_base(str(repo), None)
    assert default_resolved.base_branch == "main"
    assert default_resolved.base_commit == main_sha

    explicit_resolved = driver.resolve_base(str(repo), "develop")
    assert explicit_resolved.base_branch == "develop"
    assert explicit_resolved.base_commit == develop_sha

    with pytest.raises(RoomInputError) as missing:
        driver.resolve_base(str(repo), "does-not-exist")
    assert missing.value.code == "worktree_base_branch_not_found"

    _git(repo, "checkout", "--detach", develop_sha)
    detached_resolved = driver.resolve_base(str(repo), None)
    assert detached_resolved.base_branch is None
    assert detached_resolved.base_commit == develop_sha


def test_preview_and_cleanup_handle_unchanged_dirty_unmerged_and_cross_base_merges(
    tmp_path: Path,
) -> None:
    driver = GitWorktrees()
    repo = tmp_path / "repo"
    main_sha = _init_repo(repo, initial_branch="main")

    # 1. Unchanged branch (tip == base_commit) -> safe remove + safe delete
    wt_unchanged = tmp_path / "repo-unchanged"
    driver.create(str(repo), str(wt_unchanged), "conflua/unchanged", main_sha)
    driver.verify(str(repo), str(wt_unchanged), "conflua/unchanged", main_sha)
    preview = driver.preview_removal(
        str(repo),
        str(wt_unchanged),
        branch="conflua/unchanged",
        base_branch="main",
        base_commit=main_sha,
    )
    assert preview.directory_exists
    assert preview.is_valid_worktree
    assert not preview.is_dirty
    assert preview.branch_matches_channel
    assert preview.branch_exists
    assert not preview.branch_checked_out_elsewhere
    assert preview.is_branch_merged_or_unchanged
    assert preview.unmerged_commit_count == 0
    assert preview.can_remove_worktree
    assert preview.can_delete_branch
    assert not preview.requires_force_delete_branch

    driver.remove_worktree(str(repo), str(wt_unchanged))
    assert not wt_unchanged.exists()
    driver.delete_branch(
        str(repo),
        "conflua/unchanged",
        force=False,
        safe_verified_tip=preview.branch_tip,
    )
    assert _git(repo, "branch", "--list", "conflua/unchanged") == ""

    # 2. Dirty worktree -> blocked in preview and refused by remove_worktree without --force
    wt_dirty = tmp_path / "repo-dirty"
    driver.create(str(repo), str(wt_dirty), "conflua/dirty", main_sha)
    (wt_dirty / "untracked.txt").write_text("wip\n", encoding="utf-8")
    dirty_preview = driver.preview_removal(
        str(repo),
        str(wt_dirty),
        branch="conflua/dirty",
        base_branch="main",
        base_commit=main_sha,
    )
    assert dirty_preview.is_dirty
    assert dirty_preview.uncommitted_changes_count == 1
    assert not dirty_preview.can_remove_worktree
    assert dirty_preview.worktree_block_reason == "worktree_dirty"
    with pytest.raises(RoomConflictError) as dirty_err:
        driver.remove_worktree(str(repo), str(wt_dirty))
    assert dirty_err.value.code == "worktree_remove_failed"
    assert (wt_dirty / "untracked.txt").exists()
    (wt_dirty / "untracked.txt").unlink()
    driver.remove_worktree(str(repo), str(wt_dirty))
    driver.delete_branch(str(repo), "conflua/dirty", force=False)

    # 3. Unmerged commits -> requires force delete
    wt_unmerged = tmp_path / "repo-unmerged"
    driver.create(str(repo), str(wt_unmerged), "conflua/unmerged", main_sha)
    _commit_file(wt_unmerged, "a.txt", "a\n", "commit 1")
    _commit_file(wt_unmerged, "b.txt", "b\n", "commit 2")
    unmerged_preview = driver.preview_removal(
        str(repo),
        str(wt_unmerged),
        branch="conflua/unmerged",
        base_branch="main",
        base_commit=main_sha,
    )
    assert not unmerged_preview.is_branch_merged_or_unchanged
    assert unmerged_preview.unmerged_commit_count == 2
    assert unmerged_preview.can_delete_branch
    assert unmerged_preview.requires_force_delete_branch
    driver.remove_worktree(str(repo), str(wt_unmerged))
    with pytest.raises(RoomConflictError) as safe_reject:
        driver.delete_branch(str(repo), "conflua/unmerged", force=False)
    assert safe_reject.value.code == "worktree_branch_delete_failed"
    driver.delete_branch(str(repo), "conflua/unmerged", force=True)
    assert _git(repo, "branch", "--list", "conflua/unmerged") == ""

    # 4. Cross-base-branch merge: merged into base_branch ("release") while HEAD is on "main"
    _git(repo, "checkout", "-b", "release")
    release_sha = _commit_file(repo, "rel.txt", "r\n", "release base")
    wt_cross = tmp_path / "repo-cross"
    driver.create(str(repo), str(wt_cross), "conflua/cross", release_sha)
    _commit_file(wt_cross, "feature.txt", "f\n", "feature commit")
    _git(repo, "merge", "--no-ff", "conflua/cross", "-m", "merge into release")
    _git(repo, "checkout", "main")
    _commit_file(repo, "main-only.txt", "m\n", "diverge main")

    cross_preview = driver.preview_removal(
        str(repo),
        str(wt_cross),
        branch="conflua/cross",
        base_branch="release",
        base_commit=release_sha,
    )
    assert cross_preview.is_branch_merged_or_unchanged
    assert cross_preview.unmerged_commit_count == 0
    assert cross_preview.can_delete_branch
    assert not cross_preview.requires_force_delete_branch

    driver.remove_worktree(str(repo), str(wt_cross))
    # Tip mismatch must refuse safe delete fallback
    with pytest.raises(RoomConflictError) as mismatch_err:
        driver.delete_branch(
            str(repo),
            "conflua/cross",
            force=False,
            safe_verified_tip="0" * 40,
        )
    assert mismatch_err.value.code == "worktree_branch_delete_failed"

    driver.delete_branch(
        str(repo),
        "conflua/cross",
        force=False,
        safe_verified_tip=cross_preview.branch_tip,
    )
    assert _git(repo, "branch", "--list", "conflua/cross") == ""


def test_preview_and_cleanup_handle_switched_in_use_identity_and_missing_idempotency(
    tmp_path: Path,
) -> None:
    driver = GitWorktrees()
    repo = tmp_path / "repo"
    main_sha = _init_repo(repo, initial_branch="main")
    _git(repo, "branch", "other")

    # Identity mismatch: main repo path or unrelated folder
    main_preview = driver.preview_removal(
        str(repo),
        str(repo),
        branch="main",
        base_branch="main",
        base_commit=main_sha,
    )
    assert not main_preview.can_remove_worktree
    assert main_preview.worktree_block_reason == "worktree_identity_mismatch"
    with pytest.raises(RoomConflictError) as main_err:
        driver.remove_worktree(str(repo), str(repo))
    assert main_err.value.code == "worktree_identity_mismatch"

    unrelated = tmp_path / "unrelated"
    unrelated.mkdir()
    unrelated_preview = driver.preview_removal(
        str(repo),
        str(unrelated),
        branch="conflua/x",
        base_branch="main",
        base_commit=main_sha,
    )
    assert not unrelated_preview.is_valid_worktree
    assert not unrelated_preview.can_remove_worktree
    assert unrelated_preview.worktree_block_reason == "worktree_identity_mismatch"

    # Branch manually switched inside worktree -> worktree_branch_switched
    wt_switched = tmp_path / "repo-switched"
    driver.create(str(repo), str(wt_switched), "conflua/switched", main_sha)
    _git(wt_switched, "checkout", "other")
    switched_preview = driver.preview_removal(
        str(repo),
        str(wt_switched),
        branch="conflua/switched",
        base_branch="main",
        base_commit=main_sha,
    )
    assert switched_preview.can_remove_worktree
    assert switched_preview.current_branch == "other"
    assert not switched_preview.branch_matches_channel
    assert not switched_preview.can_delete_branch
    assert switched_preview.branch_block_reason == "worktree_branch_switched"

    # Branch checked out in main repo -> worktree_branch_in_use
    _git(repo, "checkout", "conflua/switched")
    in_use_preview = driver.preview_removal(
        str(repo),
        str(wt_switched),
        branch="conflua/switched",
        base_branch="main",
        base_commit=main_sha,
    )
    assert in_use_preview.branch_checked_out_elsewhere
    assert not in_use_preview.can_delete_branch
    assert in_use_preview.branch_block_reason == "worktree_branch_in_use"
    _git(repo, "checkout", "main")
    driver.remove_worktree(str(repo), str(wt_switched))
    driver.delete_branch(str(repo), "conflua/switched", force=False)

    # Missing directory and missing branch -> idempotent prune & noop branch delete
    missing_path = tmp_path / "repo-already-deleted"
    missing_preview = driver.preview_removal(
        str(repo),
        str(missing_path),
        branch="conflua/already-deleted",
        base_branch="main",
        base_commit=main_sha,
    )
    assert not missing_preview.directory_exists
    assert missing_preview.can_remove_worktree
    assert missing_preview.worktree_block_reason is None
    assert not missing_preview.branch_exists
    assert not missing_preview.can_delete_branch
    assert missing_preview.branch_block_reason == "worktree_branch_missing"

    driver.remove_worktree(str(repo), str(missing_path))
    driver.delete_branch(str(repo), "conflua/already-deleted", force=False)


def test_git_worktrees_suppresses_windows_console_for_run_and_raw(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    calls: list[dict[str, object]] = []
    no_window_flag = 0x08000000

    def fake_run(args: list[str], **kwargs: object) -> subprocess.CompletedProcess[str]:
        calls.append({"args": args, **kwargs})
        return subprocess.CompletedProcess(args, 0, stdout="ok\n", stderr="")

    monkeypatch.setattr(subprocess, "CREATE_NO_WINDOW", no_window_flag, raising=False)
    monkeypatch.setattr(subprocess, "run", fake_run)

    driver = GitWorktrees(timeout_seconds=12.0)
    assert driver.run(str(tmp_path), "rev-parse", "--show-toplevel") == "ok"
    raw = driver._run_raw(str(tmp_path), "status", "--porcelain=v1")
    assert raw.returncode == 0

    assert len(calls) == 2
    for call in calls:
        assert call["stdin"] == subprocess.DEVNULL
        assert call["creationflags"] == no_window_flag
        assert call["capture_output"] is True
        assert call["check"] is False
    assert calls[1]["timeout"] == 12.0
