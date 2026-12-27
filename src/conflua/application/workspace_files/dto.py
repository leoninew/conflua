from conflua.application.workspace_files.models import (
    WorkspaceEntryKind,
    WorkspaceGitFileStatus,
    WorkspaceLineEnding,
    WorkspaceRootKind,
)
from conflua.domain.rooms.models import RoomModel


class WorkspaceRootItem(RoomModel):
    root_id: str
    kind: WorkspaceRootKind
    label: str
    branch: str | None = None
    channel_id: str | None = None
    channel_name: str | None = None
    path: str
    is_git_repo: bool


class WorkspaceRootsResponse(RoomModel):
    room_id: str
    roots: list[WorkspaceRootItem]


class WorkspaceTreeEntry(RoomModel):
    name: str
    path: str
    kind: WorkspaceEntryKind
    size: int
    mtime_ms: int
    hidden: bool
    ignored: bool


class WorkspaceTreeResponse(RoomModel):
    root_id: str
    root_path: str
    current_path: str
    entries: list[WorkspaceTreeEntry]
    truncated: bool


class WorkspaceSearchMatch(RoomModel):
    root_id: str
    root_label: str
    path: str
    name: str
    directory: str


class WorkspaceSearchResponse(RoomModel):
    query: str
    matches: list[WorkspaceSearchMatch]
    truncated: bool


class WorkspaceFileResponse(RoomModel):
    root_id: str
    path: str
    content: str
    size: int
    mtime_ms: int
    is_binary: bool
    truncated: bool
    encoding: str
    line_ending: WorkspaceLineEnding
    language_hint: str


class WorkspaceGitFileChange(RoomModel):
    path: str
    old_path: str | None = None
    status: WorkspaceGitFileStatus
    insertions: int | None = None
    deletions: int | None = None


class WorkspaceGitRootChanges(RoomModel):
    root_id: str
    root_label: str
    kind: WorkspaceRootKind
    channel_id: str | None = None
    channel_name: str | None = None
    is_git_repo: bool
    branch: str | None = None
    head_sha: str | None = None
    files: list[WorkspaceGitFileChange]
    truncated: bool


class WorkspaceGitChangesResponse(RoomModel):
    room_id: str
    total_count: int
    roots: list[WorkspaceGitRootChanges]


class WorkspaceGitDiffResponse(RoomModel):
    root_id: str
    path: str
    old_path: str | None = None
    status: WorkspaceGitFileStatus
    language_hint: str
    original_exists: bool
    modified_exists: bool
    original_content: str
    modified_content: str
    is_binary: bool
    truncated: bool
    unified_diff: str
