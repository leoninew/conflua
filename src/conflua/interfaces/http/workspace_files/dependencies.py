from collections.abc import Callable, Sequence
from typing import Annotated

from fastapi import Depends

from conflua.application.persistence import Repositories
from conflua.application.transactions import RepositoryScope
from conflua.application.workspace_files.models import (
    GitWorktreeInfo,
    WorkspaceRoot,
    build_workspace_roots,
)
from conflua.application.workspace_files.service import WorkspaceFilesService
from conflua.infrastructure.workspace_files.local_files import LocalWorkspaceFileReader
from conflua.infrastructure.workspace_files.local_git import LocalWorkspaceGitReader
from conflua.interfaces.http.persistence import IndependentManagementScopeDependency


def get_workspace_files_service() -> WorkspaceFilesService:
    return WorkspaceFilesService(
        LocalWorkspaceFileReader(),
        LocalWorkspaceGitReader(),
    )


def resolve_room_workspace_roots(
    room_id: str,
    scope: RepositoryScope[Repositories],
    *,
    git_worktrees_provider: Callable[[str], Sequence[GitWorktreeInfo]] | None = None,
) -> list[WorkspaceRoot]:
    """Load and deduplicate room workspace roots in a short read-only DB transaction."""
    with scope.read() as repos:
        room = repos.rooms.room(room_id)
        channels = repos.channels.list_active(room_id, workspace_path=room.workspace_path)
    provider = git_worktrees_provider or LocalWorkspaceGitReader().list_worktrees
    git_worktrees = provider(room.workspace_path)
    return build_workspace_roots(room.workspace_path, channels, git_worktrees=git_worktrees)


WorkspaceFilesServiceDependency = Annotated[
    WorkspaceFilesService, Depends(get_workspace_files_service)
]


def get_workspace_room_roots(
    room_id: str,
    scope: IndependentManagementScopeDependency,
    service: WorkspaceFilesServiceDependency,
) -> list[WorkspaceRoot]:
    return resolve_room_workspace_roots(
        room_id,
        scope,
        git_worktrees_provider=service.discover_git_worktrees,
    )


RoomWorkspaceRootsDependency = Annotated[list[WorkspaceRoot], Depends(get_workspace_room_roots)]
