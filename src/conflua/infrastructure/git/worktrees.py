import subprocess
from pathlib import Path

from conflua.application.channels.ports import (
    BranchBlockReason,
    ResolvedWorktreeBase,
    WorktreeBlockReason,
    WorktreeRemovalState,
    WorktreeRepositoryContext,
)
from conflua.domain.rooms.errors import RoomConflictError, RoomInputError
from conflua.domain.rooms.rules import normalize_workspace_identity
from conflua.infrastructure.timeouts import GIT_WORKTREE_TIMEOUT_SECONDS


class GitWorktrees:
    def __init__(self, *, timeout_seconds: float = GIT_WORKTREE_TIMEOUT_SECONDS) -> None:
        self._timeout_seconds = timeout_seconds

    @staticmethod
    def _run_subprocess(
        source: str,
        *arguments: str,
        timeout_seconds: float,
    ) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            ["git", "-C", source, *arguments],
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=timeout_seconds,
            check=False,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )

    @staticmethod
    def run(
        source: str,
        *arguments: str,
        timeout_seconds: float = GIT_WORKTREE_TIMEOUT_SECONDS,
    ) -> str:
        try:
            result = GitWorktrees._run_subprocess(
                source, *arguments, timeout_seconds=timeout_seconds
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

    def _run_raw(self, source: str, *arguments: str) -> subprocess.CompletedProcess[str]:
        return self._run_subprocess(source, *arguments, timeout_seconds=self._timeout_seconds)

    def _require_repository_root(self, source: str) -> None:
        root = self._run(source, "rev-parse", "--show-toplevel")
        if normalize_workspace_identity(str(Path(root).resolve())) != normalize_workspace_identity(
            str(Path(source).resolve())
        ):
            raise RoomInputError(
                "创建 worktree 需要仓库根目录", code="worktree_repository_root_required"
            )

    def inspect(self, source: str) -> str:
        self._require_repository_root(source)
        return self._run(source, "rev-parse", "--verify", "HEAD^{commit}")

    def context(self, source: str) -> WorktreeRepositoryContext:
        try:
            top_result = self._run_raw(source, "rev-parse", "--show-toplevel")
        except OSError:
            return WorktreeRepositoryContext(
                is_git_repo=False,
                is_repository_root=False,
                error_code="worktree_git_unavailable",
            )
        except subprocess.TimeoutExpired:
            return WorktreeRepositoryContext(
                is_git_repo=False,
                is_repository_root=False,
                error_code="worktree_git_failed",
            )
        if top_result.returncode != 0:
            return WorktreeRepositoryContext(
                is_git_repo=False,
                is_repository_root=False,
                error_code="worktree_git_failed",
            )
        top_level = top_result.stdout.strip()
        if normalize_workspace_identity(
            str(Path(top_level).resolve())
        ) != normalize_workspace_identity(str(Path(source).resolve())):
            return WorktreeRepositoryContext(
                is_git_repo=True,
                is_repository_root=False,
                error_code="worktree_repository_root_required",
            )
        try:
            head_result = self._run_raw(source, "rev-parse", "--verify", "HEAD^{commit}")
            if head_result.returncode != 0 or not head_result.stdout.strip():
                return WorktreeRepositoryContext(
                    is_git_repo=True,
                    is_repository_root=True,
                    error_code="worktree_git_failed",
                )
            head_commit = head_result.stdout.strip()
            short_result = self._run_raw(source, "rev-parse", "--short", "HEAD")
            head_short_commit = (
                short_result.stdout.strip()
                if short_result.returncode == 0 and short_result.stdout.strip()
                else head_commit[:7]
            )
            branch_result = self._run_raw(source, "symbolic-ref", "--quiet", "--short", "HEAD")
            current_branch = (
                branch_result.stdout.strip()
                if branch_result.returncode == 0 and branch_result.stdout.strip()
                else None
            )
            refs_result = self._run_raw(
                source,
                "for-each-ref",
                "--format=%(refname)",
                "--sort=refname",
                "refs/heads",
                "refs/remotes",
            )
            if refs_result.returncode != 0:
                return WorktreeRepositoryContext(
                    is_git_repo=True,
                    is_repository_root=True,
                    error_code="worktree_git_failed",
                )
        except OSError:
            return WorktreeRepositoryContext(
                is_git_repo=True,
                is_repository_root=True,
                error_code="worktree_git_unavailable",
            )
        except subprocess.TimeoutExpired:
            return WorktreeRepositoryContext(
                is_git_repo=True,
                is_repository_root=True,
                error_code="worktree_git_failed",
            )

        local_branches: list[str] = []
        remote_branches: list[str] = []
        for raw_ref in refs_result.stdout.splitlines():
            ref = raw_ref.strip()
            if not ref:
                continue
            if ref.startswith("refs/heads/"):
                local_branches.append(ref.removeprefix("refs/heads/"))
            elif ref.startswith("refs/remotes/") and not ref.endswith("/HEAD"):
                remote_branches.append(ref.removeprefix("refs/remotes/"))
        local_branches.sort()
        remote_branches.sort()

        ordered: list[str] = []
        seen: set[str] = set()
        if current_branch is not None:
            ordered.append(current_branch)
            seen.add(current_branch)
        for name in (*local_branches, *remote_branches):
            if name not in seen:
                ordered.append(name)
                seen.add(name)

        return WorktreeRepositoryContext(
            is_git_repo=True,
            is_repository_root=True,
            current_branch=current_branch,
            head_commit=head_commit,
            head_short_commit=head_short_commit,
            branches=tuple(ordered),
            error_code=None,
        )

    def resolve_base(self, source: str, base_branch: str | None) -> ResolvedWorktreeBase:
        self._require_repository_root(source)
        if base_branch is not None:
            try:
                result = self._run_raw(
                    source,
                    "rev-parse",
                    "--verify",
                    "--end-of-options",
                    f"{base_branch}^{{commit}}",
                )
            except subprocess.TimeoutExpired as exc:
                raise RoomConflictError(
                    "Git 操作超时，进程状态需要人工核对", code="worktree_operation_uncertain"
                ) from exc
            except OSError as exc:
                raise RoomInputError("无法完成 Git 操作", code="worktree_git_unavailable") from exc
            if result.returncode != 0 or not result.stdout.strip():
                raise RoomInputError(
                    f"基准分支或引用不存在：{base_branch}",
                    code="worktree_base_branch_not_found",
                )
            return ResolvedWorktreeBase(
                base_branch=base_branch,
                base_commit=result.stdout.strip(),
            )

        commit = self._run(source, "rev-parse", "--verify", "HEAD^{commit}")
        try:
            branch_result = self._run_raw(source, "symbolic-ref", "--quiet", "--short", "HEAD")
        except subprocess.TimeoutExpired as exc:
            raise RoomConflictError(
                "Git 操作超时，进程状态需要人工核对", code="worktree_operation_uncertain"
            ) from exc
        except OSError as exc:
            raise RoomInputError("无法完成 Git 操作", code="worktree_git_unavailable") from exc
        current_branch = (
            branch_result.stdout.strip()
            if branch_result.returncode == 0 and branch_result.stdout.strip()
            else None
        )
        return ResolvedWorktreeBase(base_branch=current_branch, base_commit=commit)

    def available(self, source: str, path: str, branch: str) -> None:
        if Path(path).exists() or Path(path).is_symlink():
            raise RoomConflictError("Worktree 目录已存在", code="worktree_path_exists")
        branches = self._run(
            source, "for-each-ref", "--format=%(refname)", "--", f"refs/heads/{branch}"
        )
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

    def _resolve_commit_optional(self, source: str, ref: str) -> str | None:
        result = self._run_raw(
            source,
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            f"{ref}^{{commit}}",
        )
        if result.returncode == 0 and result.stdout.strip():
            return result.stdout.strip()
        return None

    def _is_ancestor(self, source: str, ancestor: str, descendant: str) -> bool:
        result = self._run_raw(source, "merge-base", "--is-ancestor", ancestor, descendant)
        return result.returncode == 0

    def _branch_checked_out_elsewhere(
        self, source: str, branch: str, target_identity: str
    ) -> bool | None:
        result = self._run_raw(source, "worktree", "list", "--porcelain")
        if result.returncode != 0:
            return None
        target_ref = f"refs/heads/{branch}"
        current_worktree: str | None = None
        for raw_line in result.stdout.splitlines():
            line = raw_line.strip()
            if not line:
                current_worktree = None
                continue
            if line.startswith("worktree "):
                current_worktree = line.removeprefix("worktree ").strip()
            elif (
                line.startswith("branch ")
                and current_worktree is not None
                and line.removeprefix("branch ").strip() == target_ref
            ):
                wt_identity = normalize_workspace_identity(str(Path(current_worktree).resolve()))
                if wt_identity != target_identity:
                    return True
        return False

    def preview_removal(
        self,
        source: str,
        path: str,
        *,
        branch: str | None,
        base_branch: str | None,
        base_commit: str | None,
    ) -> WorktreeRemovalState:
        target_path = Path(path)
        directory_exists = target_path.exists() or target_path.is_symlink()
        try:
            source_common_result = self._run_raw(
                source, "rev-parse", "--path-format=absolute", "--git-common-dir"
            )
        except OSError:
            return WorktreeRemovalState(
                directory_exists=directory_exists,
                is_valid_worktree=False,
                is_dirty=False,
                uncommitted_changes_count=0,
                current_branch=None,
                branch_matches_channel=False,
                branch_exists=False,
                branch_checked_out_elsewhere=False,
                unmerged_commit_count=0,
                is_branch_merged_or_unchanged=False,
                can_remove_worktree=False,
                worktree_block_reason="worktree_git_unavailable",
                can_delete_branch=False,
                requires_force_delete_branch=False,
                branch_block_reason="worktree_git_unavailable",
            )
        except subprocess.TimeoutExpired:
            return WorktreeRemovalState(
                directory_exists=directory_exists,
                is_valid_worktree=False,
                is_dirty=False,
                uncommitted_changes_count=0,
                current_branch=None,
                branch_matches_channel=False,
                branch_exists=False,
                branch_checked_out_elsewhere=False,
                unmerged_commit_count=0,
                is_branch_merged_or_unchanged=False,
                can_remove_worktree=False,
                worktree_block_reason="worktree_git_failed",
                can_delete_branch=False,
                requires_force_delete_branch=False,
                branch_block_reason="worktree_git_failed",
            )
        if source_common_result.returncode != 0 or not source_common_result.stdout.strip():
            return WorktreeRemovalState(
                directory_exists=directory_exists,
                is_valid_worktree=False,
                is_dirty=False,
                uncommitted_changes_count=0,
                current_branch=None,
                branch_matches_channel=False,
                branch_exists=False,
                branch_checked_out_elsewhere=False,
                unmerged_commit_count=0,
                is_branch_merged_or_unchanged=False,
                can_remove_worktree=False,
                worktree_block_reason="worktree_git_failed",
                can_delete_branch=False,
                requires_force_delete_branch=False,
                branch_block_reason="worktree_git_failed",
            )

        source_common_identity = normalize_workspace_identity(
            str(Path(source_common_result.stdout.strip()).resolve())
        )
        source_identity = normalize_workspace_identity(str(Path(source).resolve()))
        target_identity = normalize_workspace_identity(str(target_path.resolve()))
        same_as_source = target_identity == source_identity

        is_valid_worktree = False
        is_dirty = False
        uncommitted_changes_count = 0
        current_branch: str | None = None
        branch_matches_channel = True
        can_remove_worktree = False
        worktree_block_reason: WorktreeBlockReason | None = None

        if same_as_source:
            worktree_block_reason = "worktree_identity_mismatch"
            branch_matches_channel = False
        elif not directory_exists:
            can_remove_worktree = True
            branch_matches_channel = True
        elif not target_path.is_dir():
            worktree_block_reason = "worktree_identity_mismatch"
            branch_matches_channel = False
        else:
            try:
                toplevel_result = self._run_raw(path, "rev-parse", "--show-toplevel")
                target_common_result = self._run_raw(
                    path, "rev-parse", "--path-format=absolute", "--git-common-dir"
                )
                target_git_dir_result = self._run_raw(
                    path, "rev-parse", "--path-format=absolute", "--git-dir"
                )
            except OSError:
                worktree_block_reason = "worktree_git_unavailable"
                branch_matches_channel = False
            except subprocess.TimeoutExpired:
                worktree_block_reason = "worktree_git_failed"
                branch_matches_channel = False
            else:
                if (
                    toplevel_result.returncode != 0
                    or target_common_result.returncode != 0
                    or target_git_dir_result.returncode != 0
                    or not toplevel_result.stdout.strip()
                    or not target_common_result.stdout.strip()
                    or not target_git_dir_result.stdout.strip()
                ):
                    worktree_block_reason = "worktree_identity_mismatch"
                    branch_matches_channel = False
                else:
                    toplevel_identity = normalize_workspace_identity(
                        str(Path(toplevel_result.stdout.strip()).resolve())
                    )
                    target_common_identity = normalize_workspace_identity(
                        str(Path(target_common_result.stdout.strip()).resolve())
                    )
                    target_git_dir_identity = normalize_workspace_identity(
                        str(Path(target_git_dir_result.stdout.strip()).resolve())
                    )
                    is_linked = target_git_dir_identity != source_common_identity
                    if (
                        toplevel_identity != target_identity
                        or target_common_identity != source_common_identity
                        or not is_linked
                    ):
                        worktree_block_reason = "worktree_identity_mismatch"
                        branch_matches_channel = False
                    else:
                        is_valid_worktree = True
                        try:
                            status_result = self._run_raw(
                                path, "status", "--porcelain=v1", "--untracked-files=normal"
                            )
                            head_branch_result = self._run_raw(
                                path, "symbolic-ref", "--quiet", "--short", "HEAD"
                            )
                        except OSError:
                            worktree_block_reason = "worktree_git_unavailable"
                            branch_matches_channel = False
                        except subprocess.TimeoutExpired:
                            worktree_block_reason = "worktree_git_failed"
                            branch_matches_channel = False
                        else:
                            if status_result.returncode != 0:
                                worktree_block_reason = "worktree_git_failed"
                            else:
                                dirty_lines = [
                                    line for line in status_result.stdout.splitlines() if line
                                ]
                                uncommitted_changes_count = len(dirty_lines)
                                is_dirty = uncommitted_changes_count > 0
                                if is_dirty:
                                    worktree_block_reason = "worktree_dirty"
                                else:
                                    can_remove_worktree = True
                            current_branch = (
                                head_branch_result.stdout.strip()
                                if head_branch_result.returncode == 0
                                and head_branch_result.stdout.strip()
                                else None
                            )
                            branch_matches_channel = branch is not None and current_branch == branch

        branch_exists = False
        branch_tip: str | None = None
        branch_checked_out_elsewhere = False
        unmerged_commit_count = 0
        is_branch_merged_or_unchanged = True
        can_delete_branch = False
        requires_force_delete_branch = False
        branch_block_reason: BranchBlockReason | None = None

        if not branch:
            branch_block_reason = "worktree_branch_missing"
        else:
            try:
                tip_result = self._run_raw(
                    source,
                    "rev-parse",
                    "--verify",
                    "--quiet",
                    "--end-of-options",
                    f"refs/heads/{branch}",
                )
            except OSError:
                branch_block_reason = "worktree_git_unavailable"
                is_branch_merged_or_unchanged = False
            except subprocess.TimeoutExpired:
                branch_block_reason = "worktree_git_failed"
                is_branch_merged_or_unchanged = False
            else:
                if tip_result.returncode != 0 or not tip_result.stdout.strip():
                    branch_exists = False
                    branch_block_reason = "worktree_branch_missing"
                else:
                    branch_exists = True
                    branch_tip = tip_result.stdout.strip()
                    try:
                        in_use = self._branch_checked_out_elsewhere(source, branch, target_identity)
                        if in_use is None:
                            branch_block_reason = "worktree_git_failed"
                            is_branch_merged_or_unchanged = False
                        else:
                            branch_checked_out_elsewhere = in_use
                            reference_commits: list[str] = []
                            head_commit = self._resolve_commit_optional(source, "HEAD")
                            if head_commit is not None:
                                reference_commits.append(head_commit)
                            base_branch_commit = (
                                self._resolve_commit_optional(source, base_branch)
                                if base_branch
                                else None
                            )
                            if base_branch_commit is not None:
                                reference_commits.append(base_branch_commit)
                            resolved_base_commit = (
                                self._resolve_commit_optional(source, base_commit)
                                if base_commit
                                else None
                            )
                            if resolved_base_commit is not None:
                                reference_commits.append(resolved_base_commit)

                            unchanged = bool(
                                (base_commit and branch_tip == base_commit)
                                or (resolved_base_commit and branch_tip == resolved_base_commit)
                            )
                            merged_into_head = head_commit is not None and self._is_ancestor(
                                source, branch_tip, head_commit
                            )
                            merged_into_base = base_branch_commit is not None and self._is_ancestor(
                                source, branch_tip, base_branch_commit
                            )

                            if unchanged or merged_into_head or merged_into_base:
                                is_branch_merged_or_unchanged = True
                                unmerged_commit_count = 0
                            else:
                                is_branch_merged_or_unchanged = False
                                unique_refs = list(dict.fromkeys(reference_commits))
                                count_args = (
                                    ["rev-list", "--count", branch_tip, "--not", *unique_refs]
                                    if unique_refs
                                    else ["rev-list", "--count", branch_tip]
                                )
                                count_result = self._run_raw(source, *count_args)
                                if (
                                    count_result.returncode == 0
                                    and count_result.stdout.strip().isdigit()
                                ):
                                    unmerged_commit_count = max(1, int(count_result.stdout.strip()))
                                else:
                                    unmerged_commit_count = 1

                            if branch_checked_out_elsewhere:
                                branch_block_reason = "worktree_branch_in_use"
                                can_delete_branch = False
                                requires_force_delete_branch = False
                            elif (
                                directory_exists
                                and is_valid_worktree
                                and not branch_matches_channel
                            ):
                                branch_block_reason = "worktree_branch_switched"
                                can_delete_branch = False
                                requires_force_delete_branch = False
                            else:
                                branch_block_reason = None
                                can_delete_branch = True
                                requires_force_delete_branch = not is_branch_merged_or_unchanged
                    except OSError:
                        branch_block_reason = "worktree_git_unavailable"
                        is_branch_merged_or_unchanged = False
                    except subprocess.TimeoutExpired:
                        branch_block_reason = "worktree_git_failed"
                        is_branch_merged_or_unchanged = False

        return WorktreeRemovalState(
            directory_exists=directory_exists,
            is_valid_worktree=is_valid_worktree,
            is_dirty=is_dirty,
            uncommitted_changes_count=uncommitted_changes_count,
            current_branch=current_branch,
            branch_matches_channel=branch_matches_channel,
            branch_exists=branch_exists,
            branch_checked_out_elsewhere=branch_checked_out_elsewhere,
            unmerged_commit_count=unmerged_commit_count,
            is_branch_merged_or_unchanged=is_branch_merged_or_unchanged,
            can_remove_worktree=can_remove_worktree,
            worktree_block_reason=worktree_block_reason,
            can_delete_branch=can_delete_branch,
            requires_force_delete_branch=requires_force_delete_branch,
            branch_block_reason=branch_block_reason,
            branch_tip=branch_tip,
        )

    def remove_worktree(self, source: str, path: str) -> None:
        target_path = Path(path)
        if target_path.exists() or target_path.is_symlink():
            if normalize_workspace_identity(
                str(target_path.resolve())
            ) == normalize_workspace_identity(str(Path(source).resolve())):
                raise RoomConflictError(
                    "Worktree 身份不匹配，已拦截删除", code="worktree_identity_mismatch"
                )
            try:
                result = self._run_raw(source, "worktree", "remove", "--", path)
            except subprocess.TimeoutExpired as exc:
                raise RoomConflictError(
                    "Git 移除 Worktree 超时，进程与目录状态需要人工核对",
                    code="worktree_operation_uncertain",
                ) from exc
            except OSError as exc:
                raise RoomInputError("无法完成 Git 操作", code="worktree_git_unavailable") from exc
            if result.returncode != 0:
                raise RoomConflictError(
                    "移除 Worktree 目录失败，请确认目录无未提交改动且未被进程占用",
                    code="worktree_remove_failed",
                )
            return

        try:
            prune_result = self._run_raw(source, "worktree", "prune")
        except subprocess.TimeoutExpired as exc:
            raise RoomConflictError(
                "Git 清理 Worktree 元数据超时，状态需要人工核对",
                code="worktree_operation_uncertain",
            ) from exc
        except OSError as exc:
            raise RoomInputError("无法完成 Git 操作", code="worktree_git_unavailable") from exc
        if prune_result.returncode != 0:
            raise RoomConflictError(
                "清理已缺失 Worktree 的 Git 元数据失败",
                code="worktree_remove_failed",
            )

    def delete_branch(
        self,
        source: str,
        branch: str,
        *,
        force: bool,
        safe_verified_tip: str | None = None,
    ) -> None:
        try:
            tip_result = self._run_raw(
                source,
                "rev-parse",
                "--verify",
                "--quiet",
                "--end-of-options",
                f"refs/heads/{branch}",
            )
        except subprocess.TimeoutExpired as exc:
            raise RoomConflictError(
                "Git 操作超时，进程状态需要人工核对", code="worktree_operation_uncertain"
            ) from exc
        except OSError as exc:
            raise RoomInputError("无法完成 Git 操作", code="worktree_git_unavailable") from exc
        if tip_result.returncode != 0 or not tip_result.stdout.strip():
            return

        if force:
            try:
                delete_result = self._run_raw(source, "branch", "-D", "--", branch)
            except subprocess.TimeoutExpired as exc:
                raise RoomConflictError(
                    "Git 删除分支超时，分支状态需要人工核对",
                    code="worktree_operation_uncertain",
                ) from exc
            except OSError as exc:
                raise RoomInputError("无法完成 Git 操作", code="worktree_git_unavailable") from exc
            if delete_result.returncode != 0:
                raise RoomConflictError(
                    "删除 Worktree 关联分支失败", code="worktree_branch_delete_failed"
                )
            return

        try:
            safe_result = self._run_raw(source, "branch", "-d", "--", branch)
        except subprocess.TimeoutExpired as exc:
            raise RoomConflictError(
                "Git 删除分支超时，分支状态需要人工核对",
                code="worktree_operation_uncertain",
            ) from exc
        except OSError as exc:
            raise RoomInputError("无法完成 Git 操作", code="worktree_git_unavailable") from exc
        if safe_result.returncode == 0:
            return

        if safe_verified_tip is not None:
            try:
                recheck_result = self._run_raw(
                    source,
                    "rev-parse",
                    "--verify",
                    "--quiet",
                    "--end-of-options",
                    f"refs/heads/{branch}",
                )
            except subprocess.TimeoutExpired as exc:
                raise RoomConflictError(
                    "Git 操作超时，进程状态需要人工核对", code="worktree_operation_uncertain"
                ) from exc
            except OSError as exc:
                raise RoomInputError("无法完成 Git 操作", code="worktree_git_unavailable") from exc
            if recheck_result.returncode != 0 or not recheck_result.stdout.strip():
                return
            if recheck_result.stdout.strip() == safe_verified_tip:
                try:
                    verified_delete = self._run_raw(source, "branch", "-D", "--", branch)
                except subprocess.TimeoutExpired as exc:
                    raise RoomConflictError(
                        "Git 删除分支超时，分支状态需要人工核对",
                        code="worktree_operation_uncertain",
                    ) from exc
                except OSError as exc:
                    raise RoomInputError(
                        "无法完成 Git 操作", code="worktree_git_unavailable"
                    ) from exc
                if verified_delete.returncode == 0:
                    return

        raise RoomConflictError("删除 Worktree 关联分支失败", code="worktree_branch_delete_failed")
