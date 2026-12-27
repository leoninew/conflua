from collections.abc import Sequence
from typing import Protocol

from conflua.application.workspace_files.dto import (
    WorkspaceFileResponse,
    WorkspaceGitDiffResponse,
    WorkspaceGitRootChanges,
    WorkspaceSearchResponse,
    WorkspaceTreeResponse,
)
from conflua.application.workspace_files.models import (
    GitWorktreeInfo,
    WorkspaceRawImage,
    WorkspaceRoot,
)


class WorkspaceFileReader(Protocol):
    def list_tree(
        self,
        root: WorkspaceRoot,
        path: str,
        *,
        include_hidden: bool,
        limit: int,
    ) -> WorkspaceTreeResponse: ...

    def search_paths(
        self,
        roots: Sequence[WorkspaceRoot],
        query: str,
        *,
        limit: int,
        timeout_seconds: float,
    ) -> WorkspaceSearchResponse: ...

    def read_file(
        self,
        root: WorkspaceRoot,
        path: str,
        *,
        max_bytes: int,
    ) -> WorkspaceFileResponse: ...

    def read_raw_image(
        self,
        root: WorkspaceRoot,
        path: str,
        *,
        max_bytes: int,
    ) -> WorkspaceRawImage: ...


class WorkspaceGitReader(Protocol):
    def probe_root(self, root_path: str) -> tuple[bool, str | None]: ...

    def list_worktrees(self, root_path: str) -> list[GitWorktreeInfo]: ...

    def changes(
        self,
        root: WorkspaceRoot,
        *,
        max_files: int,
    ) -> WorkspaceGitRootChanges: ...

    def diff(
        self,
        root: WorkspaceRoot,
        path: str,
        *,
        max_bytes: int,
        max_unified_chars: int,
    ) -> WorkspaceGitDiffResponse: ...
