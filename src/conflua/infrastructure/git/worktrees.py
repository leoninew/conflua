import subprocess
from pathlib import Path

from conflua.domain.rooms.errors import RoomConflictError, RoomInputError
from conflua.domain.rooms.rules import normalize_workspace_identity
from conflua.infrastructure.timeouts import GIT_WORKTREE_TIMEOUT_SECONDS


class GitWorktrees:
    def __init__(self, *, timeout_seconds: float = GIT_WORKTREE_TIMEOUT_SECONDS) -> None:
        self._timeout_seconds = timeout_seconds

    @staticmethod
    def run(
        source: str,
        *arguments: str,
        timeout_seconds: float = GIT_WORKTREE_TIMEOUT_SECONDS,
    ) -> str:
        try:
            result = subprocess.run(
                ["git", "-C", source, *arguments],
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=timeout_seconds,
                check=False,
            )
        except subprocess.TimeoutExpired as exc:
            raise RoomConflictError(
                "Git 操作超时，进程状态需要人工核对", code="worktree_operation_uncertain"
            ) from exc
        except OSError as exc:
            raise RoomInputError("无法完成 Git 操作", code="worktree_git_unavailable") from exc
        if result.returncode:
            raise RoomInputError("Git 操作失败，请核对仓库状态", code="worktree_git_failed")
        return result.stdout.strip()

    def _run(self, source: str, *arguments: str) -> str:
        return self.run(source, *arguments, timeout_seconds=self._timeout_seconds)

    def inspect(self, source: str) -> str:
        root = self._run(source, "rev-parse", "--show-toplevel")
        if normalize_workspace_identity(str(Path(root).resolve())) != normalize_workspace_identity(
            str(Path(source).resolve())
        ):
            raise RoomInputError(
                "创建 worktree 需要仓库根目录", code="worktree_repository_root_required"
            )
        return self._run(source, "rev-parse", "--verify", "HEAD^{commit}")

    def available(self, source: str, path: str, branch: str) -> None:
        if Path(path).exists() or Path(path).is_symlink():
            raise RoomConflictError("Worktree 目录已存在", code="worktree_path_exists")
        branches = self._run(source, "for-each-ref", "--format=%(refname)", f"refs/heads/{branch}")
        if branches:
            raise RoomConflictError("Worktree 分支已存在", code="worktree_branch_exists")

    def create(self, source: str, path: str, branch: str, commit: str) -> None:
        Path(path).parent.mkdir(parents=True, exist_ok=True)
        self._run(source, "worktree", "add", "-b", branch, "--", path, commit)

    def verify(self, source: str, path: str, branch: str, commit: str) -> None:
        common = self._run(source, "rev-parse", "--path-format=absolute", "--git-common-dir")
        target_common = self._run(path, "rev-parse", "--path-format=absolute", "--git-common-dir")
        root = self._run(path, "rev-parse", "--show-toplevel")
        same = normalize_workspace_identity(
            str(Path(common).resolve())
        ) == normalize_workspace_identity(str(Path(target_common).resolve()))
        if (
            not same
            or normalize_workspace_identity(str(Path(root).resolve()))
            != normalize_workspace_identity(str(Path(path).resolve()))
            or self._run(path, "rev-parse", "HEAD") != commit
            or self._run(path, "symbolic-ref", "HEAD") != f"refs/heads/{branch}"
        ):
            raise RoomConflictError("Worktree 身份不匹配", code="worktree_identity_mismatch")
