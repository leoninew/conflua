from collections.abc import Sequence

from conflua.application.workspace_files.dto import (
    WorkspaceFileResponse,
    WorkspaceGitChangesResponse,
    WorkspaceGitDiffResponse,
    WorkspaceRootItem,
    WorkspaceRootsResponse,
    WorkspaceSearchResponse,
    WorkspaceTreeResponse,
)
from conflua.application.workspace_files.models import (
    GitWorktreeInfo,
    WorkspaceRawImage,
    WorkspaceRoot,
    resolve_workspace_root,
)
from conflua.application.workspace_files.path_policy import (
    DEFAULT_FILE_MAX_BYTES,
    DEFAULT_GIT_MAX_FILES,
    DEFAULT_RAW_IMAGE_MAX_BYTES,
    DEFAULT_SEARCH_LIMIT,
    DEFAULT_SEARCH_TIMEOUT_SECONDS,
    DEFAULT_TREE_LIMIT,
    DEFAULT_UNIFIED_DIFF_MAX_CHARS,
)
from conflua.application.workspace_files.ports import WorkspaceFileReader, WorkspaceGitReader


class WorkspaceFilesService:
    """Read-only orchestration service for room-scoped multi-root workspace browsing and Git."""

    def __init__(
        self,
        file_reader: WorkspaceFileReader,
        git_reader: WorkspaceGitReader,
        *,
        max_file_bytes: int = DEFAULT_FILE_MAX_BYTES,
        max_raw_image_bytes: int = DEFAULT_RAW_IMAGE_MAX_BYTES,
        search_timeout_seconds: float = DEFAULT_SEARCH_TIMEOUT_SECONDS,
        max_git_files: int = DEFAULT_GIT_MAX_FILES,
        max_unified_diff_chars: int = DEFAULT_UNIFIED_DIFF_MAX_CHARS,
    ) -> None:
        self._file_reader = file_reader
        self._git_reader = git_reader
        self._max_file_bytes = max_file_bytes
        self._max_raw_image_bytes = max_raw_image_bytes
        self._search_timeout_seconds = search_timeout_seconds
        self._max_git_files = max_git_files
        self._max_unified_diff_chars = max_unified_diff_chars

    def discover_git_worktrees(self, root_path: str) -> list[GitWorktreeInfo]:
        return self._git_reader.list_worktrees(root_path)

    def list_roots(self, room_id: str, roots: Sequence[WorkspaceRoot]) -> WorkspaceRootsResponse:
        items: list[WorkspaceRootItem] = []
        for root in roots:
            if root.is_git_repo:
                is_git_repo, branch = True, root.branch
            else:
                is_git_repo, branch = self._git_reader.probe_root(root.path)
            items.append(
                WorkspaceRootItem(
                    root_id=root.root_id,
                    kind=root.kind,
                    label=root.label,
                    branch=branch,
                    channel_id=root.channel_id,
                    channel_name=root.channel_name,
                    path=root.path,
                    is_git_repo=is_git_repo,
                )
            )
        return WorkspaceRootsResponse(room_id=room_id, roots=items)

    def tree(
        self,
        roots: Sequence[WorkspaceRoot],
        *,
        root_id: str = "main",
        path: str = "",
        include_hidden: bool = True,
        limit: int = DEFAULT_TREE_LIMIT,
    ) -> WorkspaceTreeResponse:
        root = resolve_workspace_root(roots, root_id)
        return self._file_reader.list_tree(
            root,
            path,
            include_hidden=include_hidden,
            limit=limit,
        )

    def search(
        self,
        roots: Sequence[WorkspaceRoot],
        *,
        query: str,
        root_id: str | None = None,
        limit: int = DEFAULT_SEARCH_LIMIT,
    ) -> WorkspaceSearchResponse:
        target_roots = (
            [resolve_workspace_root(roots, root_id)]
            if root_id is not None and root_id.strip()
            else list(roots)
        )
        return self._file_reader.search_paths(
            target_roots,
            query,
            limit=limit,
            timeout_seconds=self._search_timeout_seconds,
        )

    def read_file(
        self,
        roots: Sequence[WorkspaceRoot],
        *,
        root_id: str = "main",
        path: str,
    ) -> WorkspaceFileResponse:
        root = resolve_workspace_root(roots, root_id)
        return self._file_reader.read_file(
            root,
            path,
            max_bytes=self._max_file_bytes,
        )

    def read_raw_image(
        self,
        roots: Sequence[WorkspaceRoot],
        *,
        root_id: str = "main",
        path: str,
    ) -> WorkspaceRawImage:
        root = resolve_workspace_root(roots, root_id)
        return self._file_reader.read_raw_image(
            root,
            path,
            max_bytes=self._max_raw_image_bytes,
        )

    def git_changes(
        self,
        room_id: str,
        roots: Sequence[WorkspaceRoot],
        *,
        root_id: str | None = None,
    ) -> WorkspaceGitChangesResponse:
        target_roots = (
            [resolve_workspace_root(roots, root_id)]
            if root_id is not None and root_id.strip()
            else list(roots)
        )
        root_results = [
            self._git_reader.changes(root, max_files=self._max_git_files) for root in target_roots
        ]
        total_count = sum(len(item.files) for item in root_results)
        return WorkspaceGitChangesResponse(
            room_id=room_id,
            total_count=total_count,
            roots=root_results,
        )

    def git_diff(
        self,
        roots: Sequence[WorkspaceRoot],
        *,
        root_id: str = "main",
        path: str,
    ) -> WorkspaceGitDiffResponse:
        root = resolve_workspace_root(roots, root_id)
        return self._git_reader.diff(
            root,
            path,
            max_bytes=self._max_file_bytes,
            max_unified_chars=self._max_unified_diff_chars,
        )
