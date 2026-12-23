from conflua.infrastructure.git.repository import (
    DEFAULT_BLOCKED_COOLDOWN_SECONDS,
    DEFAULT_FS_PROBE_TIMEOUT_SECONDS,
    DEFAULT_GIT_CONFIG_TIMEOUT_SECONDS,
    DEFAULT_MAX_CONCURRENT_PROBES,
    GitRepositoryResolver,
)
from conflua.infrastructure.git.worktrees import GitWorktrees
from conflua.infrastructure.timeouts import GIT_WORKTREE_TIMEOUT_SECONDS


def create_git_worktrees(*, timeout_seconds: float = GIT_WORKTREE_TIMEOUT_SECONDS) -> GitWorktrees:
    return GitWorktrees(timeout_seconds=timeout_seconds)


def create_git_repository_resolver(
    *,
    timeout_seconds: float = DEFAULT_GIT_CONFIG_TIMEOUT_SECONDS,
    fs_timeout_seconds: float | None = DEFAULT_FS_PROBE_TIMEOUT_SECONDS,
    blocked_cooldown_seconds: float = DEFAULT_BLOCKED_COOLDOWN_SECONDS,
    max_workers: int = DEFAULT_MAX_CONCURRENT_PROBES,
) -> GitRepositoryResolver:
    return GitRepositoryResolver(
        timeout_seconds=timeout_seconds,
        fs_timeout_seconds=fs_timeout_seconds,
        blocked_cooldown_seconds=blocked_cooldown_seconds,
        max_workers=max_workers,
    )
