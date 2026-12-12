from conflua.infrastructure.git.worktrees import GitWorktrees
from conflua.infrastructure.timeouts import GIT_WORKTREE_TIMEOUT_SECONDS


def create_git_worktrees(*, timeout_seconds: float = GIT_WORKTREE_TIMEOUT_SECONDS) -> GitWorktrees:
    return GitWorktrees(timeout_seconds=timeout_seconds)
