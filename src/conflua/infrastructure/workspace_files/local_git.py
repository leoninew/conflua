from __future__ import annotations

import difflib
import os
import stat
import subprocess
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path

from conflua.application.workspace_files.dto import (
    WorkspaceGitDiffResponse,
    WorkspaceGitFileChange,
    WorkspaceGitRootChanges,
)
from conflua.application.workspace_files.errors import WorkspaceFilesError
from conflua.application.workspace_files.models import (
    GitWorktreeInfo,
    WorkspaceGitFileStatus,
    WorkspaceRoot,
)
from conflua.application.workspace_files.path_policy import (
    BINARY_SNIFF_BYTES,
    DEFAULT_GIT_TIMEOUT_SECONDS,
    detect_binary,
    infer_language_hint,
    resolve_sandboxed_path,
)


@dataclass(frozen=True)
class _ParsedStatusEntry:
    path: str
    old_path: str | None
    status: WorkspaceGitFileStatus


def _collapse_status(index_code: str, worktree_code: str) -> WorkspaceGitFileStatus:
    pair = (index_code, worktree_code)
    if pair == ("?", "?"):
        return "?"
    if "U" in pair or pair in {("A", "A"), ("D", "D")}:
        return "U"
    if "R" in pair:
        return "R"
    if "C" in pair:
        return "C"
    if "A" in pair:
        return "D" if worktree_code == "D" else "A"
    if "D" in pair:
        return "D"
    if "T" in pair:
        return "T"
    return "M"


def _normalize_git_path(raw: str) -> str:
    return raw.replace("\\", "/").lstrip("/")


def _is_git_internal_path(path: str) -> bool:
    return any(segment.casefold() == ".git" for segment in path.split("/") if segment)


def parse_porcelain_z(payload: bytes) -> dict[str, _ParsedStatusEntry]:
    """Parse `git status --porcelain=v1 -z -uall` into deduplicated HEAD-relative entries."""
    tokens = payload.split(b"\x00")
    entries: dict[str, _ParsedStatusEntry] = {}
    index = 0
    total = len(tokens)
    while index < total:
        raw_entry = tokens[index]
        index += 1
        if not raw_entry or len(raw_entry) < 4:
            continue
        text = raw_entry.decode("utf-8", errors="surrogateescape")
        index_code = text[0]
        worktree_code = text[1]
        if text[2] != " ":
            continue
        path = _normalize_git_path(text[3:])
        old_path: str | None = None
        if ("R" in (index_code, worktree_code) or "C" in (index_code, worktree_code)) and (
            index < total
        ):
            raw_old = tokens[index]
            index += 1
            if raw_old:
                old_path = _normalize_git_path(raw_old.decode("utf-8", errors="surrogateescape"))
        if not path or _is_git_internal_path(path):
            continue
        if old_path and _is_git_internal_path(old_path):
            old_path = None
        status = _collapse_status(index_code, worktree_code)
        entries[path] = _ParsedStatusEntry(path=path, old_path=old_path, status=status)
    return entries


def parse_numstat_z(payload: bytes) -> dict[str, tuple[int | None, int | None]]:
    """Parse `git diff --numstat -z` output into path -> (insertions, deletions)."""
    tokens = payload.split(b"\x00")
    stats: dict[str, tuple[int | None, int | None]] = {}
    index = 0
    total = len(tokens)
    while index < total:
        raw_entry = tokens[index]
        index += 1
        if not raw_entry:
            continue
        parts = raw_entry.split(b"\t", 2)
        if len(parts) < 3:
            continue
        raw_ins, raw_del, raw_path = parts
        insertions = int(raw_ins) if raw_ins.isdigit() else None
        deletions = int(raw_del) if raw_del.isdigit() else None
        if not raw_path:
            # Rename entry in `-z` format: `<ins>\t<del>\t\0<old>\0<new>\0`
            if index + 1 < total:
                index += 1  # skip old path
                new_path_raw = tokens[index]
                index += 1
                path = _normalize_git_path(new_path_raw.decode("utf-8", errors="surrogateescape"))
            else:
                break
        else:
            path = _normalize_git_path(raw_path.decode("utf-8", errors="surrogateescape"))
        if path and not _is_git_internal_path(path):
            stats[path] = (insertions, deletions)
    return stats


def _merge_numstat(
    primary: dict[str, tuple[int | None, int | None]],
    secondary: dict[str, tuple[int | None, int | None]],
) -> dict[str, tuple[int | None, int | None]]:
    merged = dict(primary)
    for path, (ins, dele) in secondary.items():
        if path not in merged:
            merged[path] = (ins, dele)
            continue
        p_ins, p_del = merged[path]
        if p_ins is None or ins is None:
            merged_ins: int | None = None
        else:
            merged_ins = p_ins + ins
        if p_del is None or dele is None:
            merged_del: int | None = None
        else:
            merged_del = p_del + dele
        merged[path] = (merged_ins, merged_del)
    return merged


def _build_unified_diff(
    rel_path: str,
    old_path: str | None,
    *,
    original_exists: bool,
    modified_exists: bool,
    original_content: str,
    modified_content: str,
    max_chars: int,
) -> tuple[str, bool]:
    if original_content == modified_content and original_exists == modified_exists:
        return "", False
    from_name = f"a/{old_path or rel_path}" if original_exists else "/dev/null"
    to_name = f"b/{rel_path}" if modified_exists else "/dev/null"
    lines = difflib.unified_diff(
        original_content.splitlines(keepends=True) if original_exists else [],
        modified_content.splitlines(keepends=True) if modified_exists else [],
        fromfile=from_name,
        tofile=to_name,
    )
    chunks: list[str] = []
    size = 0
    truncated = False
    for line in lines:
        if size + len(line) > max_chars:
            remaining = max(0, max_chars - size)
            if remaining:
                chunks.append(line[:remaining])
            truncated = True
            break
        chunks.append(line)
        size += len(line)
    return "".join(chunks), truncated


def _is_existing_directory(path: Path) -> bool:
    try:
        return path.is_dir()
    except OSError:
        return False


def parse_worktree_list_porcelain(
    payload: bytes,
    *,
    is_dir: Callable[[Path], bool] = _is_existing_directory,
) -> list[GitWorktreeInfo]:
    """Parse `git worktree list --porcelain`, keeping existing non-bare/non-prunable worktrees."""
    text = payload.decode("utf-8", errors="replace")
    worktrees: list[GitWorktreeInfo] = []
    current_path: str | None = None
    current_branch: str | None = None
    is_bare = False
    is_prunable = False

    def _flush() -> None:
        nonlocal current_path, current_branch, is_bare, is_prunable
        if current_path and not is_bare and not is_prunable and is_dir(Path(current_path)):
            worktrees.append(GitWorktreeInfo(path=current_path, branch=current_branch))
        current_path = None
        current_branch = None
        is_bare = False
        is_prunable = False

    for line in text.splitlines():
        if not line.strip():
            _flush()
            continue
        if line.startswith("worktree "):
            if current_path is not None:
                _flush()
            candidate = line[len("worktree ") :]
            current_path = candidate if candidate.strip() else None
            continue
        if current_path is None:
            continue
        if line == "bare":
            is_bare = True
        elif line == "prunable" or line.startswith("prunable "):
            is_prunable = True
        elif line == "detached":
            current_branch = None
        elif line.startswith("branch "):
            ref = line[len("branch ") :].strip()
            if ref.startswith("refs/heads/"):
                branch_name = ref.removeprefix("refs/heads/").strip()
                current_branch = branch_name or None
            else:
                current_branch = None

    _flush()
    return worktrees


class LocalWorkspaceGitReader:
    """Read-only Git subprocess adapter with bounded timeout and no optional locks."""

    def __init__(self, *, timeout_seconds: float = DEFAULT_GIT_TIMEOUT_SECONDS) -> None:
        self._timeout_seconds = max(0.2, timeout_seconds)

    def _run_git(self, root_path: str, *args: str) -> subprocess.CompletedProcess[bytes]:
        env = os.environ.copy()
        env["GIT_OPTIONAL_LOCKS"] = "0"
        env["GIT_TERMINAL_PROMPT"] = "0"
        return subprocess.run(
            ["git", "-C", root_path, *args],
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=False,
            timeout=self._timeout_seconds,
            check=False,
            env=env,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )

    def _run_git_checked(self, root_path: str, *args: str) -> subprocess.CompletedProcess[bytes]:
        try:
            return self._run_git(root_path, *args)
        except subprocess.TimeoutExpired as exc:
            raise WorkspaceFilesError(
                "Git command timed out",
                code="workspace_git_timeout",
                status_code=503,
            ) from exc
        except OSError as exc:
            raise WorkspaceFilesError(
                "Git executable is unavailable",
                code="workspace_git_unavailable",
                status_code=503,
            ) from exc

    def _is_git_repo(self, root_path: str) -> bool:
        path = Path(root_path)
        try:
            if not path.exists() or not path.is_dir():
                return False
            result = self._run_git(root_path, "rev-parse", "--is-inside-work-tree")
        except (OSError, subprocess.TimeoutExpired):
            return False
        return result.returncode == 0 and result.stdout.strip() == b"true"

    def _read_branch(self, root_path: str) -> str | None:
        try:
            result = self._run_git(root_path, "symbolic-ref", "--quiet", "--short", "HEAD")
        except (OSError, subprocess.TimeoutExpired):
            return None
        if result.returncode != 0:
            return None
        branch = result.stdout.decode("utf-8", errors="replace").strip()
        return branch or None

    def _read_head_sha(self, root_path: str) -> str | None:
        result = self._run_git_checked(
            root_path, "rev-parse", "--verify", "--quiet", "HEAD^{commit}"
        )
        if result.returncode != 0:
            return None
        sha = result.stdout.decode("utf-8", errors="replace").strip()
        return sha or None

    def probe_root(self, root_path: str) -> tuple[bool, str | None]:
        if not self._is_git_repo(root_path):
            return False, None
        return True, self._read_branch(root_path)

    def list_worktrees(self, root_path: str) -> list[GitWorktreeInfo]:
        if not self._is_git_repo(root_path):
            return []
        try:
            result = self._run_git(root_path, "worktree", "list", "--porcelain")
        except (OSError, subprocess.TimeoutExpired):
            return []
        if result.returncode != 0:
            return []
        return parse_worktree_list_porcelain(result.stdout)

    def changes(
        self,
        root: WorkspaceRoot,
        *,
        max_files: int,
    ) -> WorkspaceGitRootChanges:
        if not self._is_git_repo(root.path):
            return WorkspaceGitRootChanges(
                root_id=root.root_id,
                root_label=root.label,
                kind=root.kind,
                channel_id=root.channel_id,
                channel_name=root.channel_name,
                is_git_repo=False,
                branch=None,
                head_sha=None,
                files=[],
                truncated=False,
            )

        branch = self._read_branch(root.path)
        head_sha = self._read_head_sha(root.path)

        status_result = self._run_git_checked(
            root.path,
            "-c",
            "core.quotepath=false",
            "status",
            "--porcelain=v1",
            "-z",
            "-uall",
        )
        if status_result.returncode != 0:
            raise WorkspaceFilesError(
                "Failed to read Git status",
                code="workspace_git_failed",
                status_code=502,
            )

        parsed = parse_porcelain_z(status_result.stdout)
        numstat: dict[str, tuple[int | None, int | None]] = {}
        if head_sha is not None:
            diff_result = self._run_git_checked(
                root.path,
                "-c",
                "core.quotepath=false",
                "diff",
                "HEAD",
                "--numstat",
                "-z",
            )
            if diff_result.returncode == 0:
                numstat = parse_numstat_z(diff_result.stdout)
        else:
            cached_result = self._run_git_checked(
                root.path,
                "-c",
                "core.quotepath=false",
                "diff",
                "--cached",
                "--numstat",
                "-z",
            )
            worktree_result = self._run_git_checked(
                root.path,
                "-c",
                "core.quotepath=false",
                "diff",
                "--numstat",
                "-z",
            )
            cached_stats = (
                parse_numstat_z(cached_result.stdout) if cached_result.returncode == 0 else {}
            )
            worktree_stats = (
                parse_numstat_z(worktree_result.stdout) if worktree_result.returncode == 0 else {}
            )
            numstat = _merge_numstat(cached_stats, worktree_stats)

        files: list[WorkspaceGitFileChange] = []
        for entry in sorted(parsed.values(), key=lambda item: (item.path.casefold(), item.path)):
            insertions, deletions = numstat.get(entry.path, (None, None))
            files.append(
                WorkspaceGitFileChange(
                    path=entry.path,
                    old_path=entry.old_path,
                    status=entry.status,
                    insertions=insertions,
                    deletions=deletions,
                )
            )

        truncated = len(files) > max_files
        return WorkspaceGitRootChanges(
            root_id=root.root_id,
            root_label=root.label,
            kind=root.kind,
            channel_id=root.channel_id,
            channel_name=root.channel_name,
            is_git_repo=True,
            branch=branch,
            head_sha=head_sha,
            files=files[:max_files],
            truncated=truncated,
        )

    def _read_head_blob(
        self,
        root_path: str,
        rel_path: str,
        *,
        max_bytes: int,
    ) -> tuple[bool, bytes, bool]:
        spec = f"HEAD:{rel_path}"
        type_result = self._run_git_checked(root_path, "cat-file", "-t", spec)
        if type_result.returncode != 0 or type_result.stdout.strip() != b"blob":
            return False, b"", False
        size_result = self._run_git_checked(root_path, "cat-file", "-s", spec)
        if size_result.returncode != 0:
            return False, b"", False
        raw_size = size_result.stdout.strip()
        if raw_size.isdigit() and int(raw_size) > max_bytes:
            return True, b"", True
        show_result = self._run_git_checked(root_path, "show", spec)
        if show_result.returncode != 0:
            return False, b"", False
        if len(show_result.stdout) > max_bytes:
            return True, show_result.stdout[:BINARY_SNIFF_BYTES], True
        return True, show_result.stdout, False

    def _read_worktree_blob(
        self,
        target: Path,
        *,
        max_bytes: int,
    ) -> tuple[bool, bytes, bool]:
        try:
            file_stat = target.stat()
        except FileNotFoundError:
            return False, b"", False
        except PermissionError as exc:
            raise WorkspaceFilesError(
                "File permission denied",
                code="workspace_permission_denied",
                status_code=403,
            ) from exc
        except OSError:
            return False, b"", False

        if not stat.S_ISREG(file_stat.st_mode):
            return False, b"", False

        try:
            with target.open("rb") as handle:
                if file_stat.st_size > max_bytes:
                    return True, handle.read(BINARY_SNIFF_BYTES), True
                raw = handle.read(max_bytes + 1)
        except PermissionError as exc:
            raise WorkspaceFilesError(
                "File permission denied",
                code="workspace_permission_denied",
                status_code=403,
            ) from exc
        except OSError as exc:
            raise WorkspaceFilesError(
                "File cannot be read",
                code="workspace_io_error",
                status_code=422,
            ) from exc

        if len(raw) > max_bytes:
            return True, raw[:BINARY_SNIFF_BYTES], True
        return True, raw, False

    def diff(
        self,
        root: WorkspaceRoot,
        path: str,
        *,
        max_bytes: int,
        max_unified_chars: int,
    ) -> WorkspaceGitDiffResponse:
        _root_resolved, target, rel_path = resolve_sandboxed_path(
            root.path,
            path,
            allow_empty=False,
            allow_missing=True,
        )
        if not self._is_git_repo(root.path):
            raise WorkspaceFilesError(
                "Workspace root is not a Git repository",
                code="workspace_not_git_repo",
                status_code=422,
            )

        language_hint = infer_language_hint(rel_path)
        head_sha = self._read_head_sha(root.path)

        status_result = self._run_git_checked(
            root.path,
            "-c",
            "core.quotepath=false",
            "status",
            "--porcelain=v1",
            "-z",
            "-uall",
        )
        parsed = parse_porcelain_z(status_result.stdout) if status_result.returncode == 0 else {}
        status_entry = parsed.get(rel_path)
        old_path = status_entry.old_path if status_entry is not None else None

        original_exists = False
        original_bytes = b""
        original_truncated = False
        if head_sha is not None:
            lookup_path = old_path or rel_path
            original_exists, original_bytes, original_truncated = self._read_head_blob(
                root.path, lookup_path, max_bytes=max_bytes
            )

        modified_exists, modified_bytes, modified_truncated = self._read_worktree_blob(
            target, max_bytes=max_bytes
        )

        if not original_exists and not modified_exists:
            if target.exists() and target.is_dir():
                raise WorkspaceFilesError(
                    "Target path is not a regular file",
                    code="workspace_not_a_file",
                    status_code=422,
                )
            raise WorkspaceFilesError(
                "File not found in HEAD or working tree",
                code="workspace_file_not_found",
                status_code=404,
            )

        status: WorkspaceGitFileStatus
        if status_entry is not None:
            status = status_entry.status
        elif not original_exists and modified_exists:
            status = "A"
        elif original_exists and not modified_exists:
            status = "D"
        else:
            status = "M"

        truncated = original_truncated or modified_truncated
        is_binary = (
            original_exists and detect_binary(original_bytes, is_prefix=original_truncated)
        ) or (modified_exists and detect_binary(modified_bytes, is_prefix=modified_truncated))

        if is_binary or truncated:
            return WorkspaceGitDiffResponse(
                root_id=root.root_id,
                path=rel_path,
                old_path=old_path,
                status=status,
                language_hint=language_hint,
                original_exists=original_exists,
                modified_exists=modified_exists,
                original_content="",
                modified_content="",
                is_binary=is_binary,
                truncated=truncated,
                unified_diff="",
            )

        original_content = original_bytes.decode("utf-8") if original_exists else ""
        modified_content = modified_bytes.decode("utf-8") if modified_exists else ""
        unified_diff, diff_truncated = _build_unified_diff(
            rel_path,
            old_path,
            original_exists=original_exists,
            modified_exists=modified_exists,
            original_content=original_content,
            modified_content=modified_content,
            max_chars=max_unified_chars,
        )
        return WorkspaceGitDiffResponse(
            root_id=root.root_id,
            path=rel_path,
            old_path=old_path,
            status=status,
            language_hint=language_hint,
            original_exists=original_exists,
            modified_exists=modified_exists,
            original_content=original_content,
            modified_content=modified_content,
            is_binary=False,
            truncated=diff_truncated,
            unified_diff=unified_diff,
        )
