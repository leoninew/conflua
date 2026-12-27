import hashlib
import re
from collections.abc import Sequence
from dataclasses import dataclass
from pathlib import Path, PurePosixPath
from typing import Literal

from conflua.application.workspace_files.errors import WorkspaceFilesError
from conflua.domain.rooms.errors import RoomInputError
from conflua.domain.rooms.models import Channel
from conflua.domain.rooms.rules import normalize_workspace_identity, normalize_workspace_path

type WorkspaceRootKind = Literal["main", "worktree", "extra"]
type WorkspaceEntryKind = Literal["dir", "file"]
type WorkspaceLineEnding = Literal["lf", "crlf", "cr", "mixed", "none"]
type WorkspaceGitFileStatus = Literal["M", "A", "D", "R", "C", "U", "?", "T"]


_WORKTREE_ROOT_ID_RE = re.compile(r"^worktree:[0-9a-f]{12}$")


@dataclass(frozen=True)
class GitWorktreeInfo:
    """Read-only descriptor for an existing Git linked worktree."""

    path: str
    branch: str | None = None


@dataclass(frozen=True)
class WorkspaceRawImage:
    """Resolved read-only workspace image file ready for streaming."""

    path: Path
    media_type: str
    size: int


@dataclass(frozen=True)
class WorkspaceRoot:
    """Registered workspace root scoped to a single room."""

    root_id: str
    kind: WorkspaceRootKind
    label: str
    branch: str | None
    channel_id: str | None
    channel_name: str | None
    path: str
    is_git_repo: bool = False


def _safe_normalize_path(raw: str) -> str:
    try:
        return normalize_workspace_path(raw)
    except RoomInputError:
        return raw.replace("\\", "/").rstrip("/") or raw


def _safe_identity(raw: str) -> str:
    try:
        return normalize_workspace_identity(raw)
    except RoomInputError:
        return _safe_normalize_path(raw).casefold()


def _path_label(normalized_path: str, *, fallback: str) -> str:
    name = PurePosixPath(normalized_path).name
    return name or fallback


def make_git_worktree_root_id(path: str) -> str:
    """Build a deterministic URL-safe root_id from a worktree path's canonical identity."""
    identity = _safe_identity(path)
    digest = hashlib.sha256(identity.encode("utf-8")).hexdigest()[:12]
    return f"worktree:{digest}"


def is_valid_git_worktree_root_id(root_id: str) -> bool:
    return bool(_WORKTREE_ROOT_ID_RE.fullmatch(root_id))


def build_workspace_roots(
    room_workspace_path: str,
    channels: Sequence[Channel],
    *,
    git_worktrees: Sequence[GitWorktreeInfo] = (),
) -> list[WorkspaceRoot]:
    """Build deduplicated room-scoped roots: main, active worktree channels, then Git worktrees."""
    main_path = _safe_normalize_path(room_workspace_path)
    main_identity = _safe_identity(room_workspace_path)
    roots = [
        WorkspaceRoot(
            root_id="main",
            kind="main",
            label=_path_label(main_path, fallback="main"),
            branch=None,
            channel_id=None,
            channel_name=None,
            path=main_path,
        )
    ]
    seen_identities: set[str] = {main_identity}
    for channel in channels:
        if channel.status != "active":
            continue
        working_path = _safe_normalize_path(channel.working_path)
        identity = _safe_identity(channel.working_path)
        if identity in seen_identities:
            continue
        seen_identities.add(identity)
        label = channel.name.strip() or _path_label(working_path, fallback=channel.id)
        roots.append(
            WorkspaceRoot(
                root_id=f"channel:{channel.id}",
                kind="worktree",
                label=label,
                branch=channel.branch,
                channel_id=channel.id,
                channel_name=channel.name,
                path=working_path,
            )
        )
    for worktree in git_worktrees:
        if not worktree.path or not worktree.path.strip():
            continue
        wt_path = _safe_normalize_path(worktree.path)
        identity = _safe_identity(worktree.path)
        if identity in seen_identities:
            continue
        seen_identities.add(identity)
        roots.append(
            WorkspaceRoot(
                root_id=make_git_worktree_root_id(identity),
                kind="worktree",
                label=_path_label(wt_path, fallback="worktree"),
                branch=worktree.branch,
                channel_id=None,
                channel_name=None,
                path=wt_path,
                is_git_repo=True,
            )
        )
    return roots


def resolve_workspace_root(
    roots: Sequence[WorkspaceRoot],
    root_id: str,
) -> WorkspaceRoot:
    """Resolve a registered root_id or reject unknown/cross-room roots."""
    normalized_id = root_id.strip()
    for root in roots:
        if root.root_id == normalized_id:
            return root
    raise WorkspaceFilesError(
        "Workspace root not found",
        code="workspace_root_not_found",
        status_code=404,
    )
