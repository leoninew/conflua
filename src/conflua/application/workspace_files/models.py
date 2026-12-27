from collections.abc import Sequence
from dataclasses import dataclass
from pathlib import PurePosixPath
from typing import Literal

from conflua.application.workspace_files.errors import WorkspaceFilesError
from conflua.domain.rooms.errors import RoomInputError
from conflua.domain.rooms.models import Channel
from conflua.domain.rooms.rules import normalize_workspace_identity, normalize_workspace_path

type WorkspaceRootKind = Literal["main", "worktree", "extra"]
type WorkspaceEntryKind = Literal["dir", "file"]
type WorkspaceLineEnding = Literal["lf", "crlf", "cr", "mixed", "none"]
type WorkspaceGitFileStatus = Literal["M", "A", "D", "R", "C", "U", "?", "T"]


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


def build_workspace_roots(
    room_workspace_path: str,
    channels: Sequence[Channel],
) -> list[WorkspaceRoot]:
    """Build deduplicated room-scoped roots: main first, then distinct active worktrees."""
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
