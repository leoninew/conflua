from __future__ import annotations

from pathlib import Path
from typing import Protocol

from conflua.application.channels.ports import WorktreeDriver
from conflua.domain.rooms.errors import RoomConflictError, RoomInputError
from conflua.domain.rooms.rules import normalize_workspace_path
from conflua.domain.rooms.worktrees import (
    normalize_worktree_base_branch,
    normalize_worktree_branch_name,
    normalize_worktree_name,
    sibling_worktree_path,
    worktree_branch_name,
)
from conflua.interfaces.errors import ConfluaClientError


class LocalWorktreeDriver(WorktreeDriver, Protocol):
    def run(self, source: str, *arguments: str) -> str: ...


def _default_worktree_driver() -> LocalWorktreeDriver:
    from conflua.infrastructure.git.dependencies import create_git_worktrees

    return create_git_worktrees()


def _primary_repo_root(checkout_root: str, common_dir: str) -> str:
    common_path = Path(common_dir).resolve()
    if common_path.name.lower() == ".git" and common_path.parent != common_path:
        return normalize_workspace_path(str(common_path.parent))
    return checkout_root


def create_sibling_worktree(
    name: str,
    *,
    repo: Path,
    branch: str | None = None,
    base_branch: str | None = None,
    git: LocalWorktreeDriver | None = None,
) -> dict[str, str | None]:
    driver = git or _default_worktree_driver()
    try:
        slug = normalize_worktree_name(name)
        resolved_branch = (
            normalize_worktree_branch_name(branch)
            if branch is not None
            else worktree_branch_name(slug)
        )
        raw_base_branch = base_branch.strip() if base_branch else ""
        explicit_base_branch = (
            normalize_worktree_base_branch(raw_base_branch) if raw_base_branch else None
        )
        top_level = driver.run(str(repo), "rev-parse", "--show-toplevel")
        checkout_root = normalize_workspace_path(str(Path(top_level).resolve()))
        common_dir = driver.run(
            checkout_root, "rev-parse", "--path-format=absolute", "--git-common-dir"
        )
        repo_root = _primary_repo_root(checkout_root, common_dir)
        target_path = sibling_worktree_path(repo_root, slug)
        resolved_base = driver.resolve_base(checkout_root, explicit_base_branch)
        commit = resolved_base.base_commit
        driver.available(checkout_root, target_path, resolved_branch)
        driver.create(checkout_root, target_path, resolved_branch, commit)
        driver.verify(checkout_root, target_path, resolved_branch, commit)
    except RoomInputError as exc:
        raise ConfluaClientError(2, exc.code, str(exc)) from exc
    except RoomConflictError as exc:
        raise ConfluaClientError(3, exc.code, str(exc)) from exc
    return {
        "name": slug,
        "repoRoot": repo_root,
        "sourceCheckout": checkout_root,
        "path": target_path,
        "branch": resolved_branch,
        "baseBranch": resolved_base.base_branch,
        "baseCommit": commit,
    }
