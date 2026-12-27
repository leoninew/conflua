from typing import Annotated

from fastapi import APIRouter, Query
from fastapi.responses import FileResponse

from conflua.application.workspace_files.dto import (
    WorkspaceFileResponse,
    WorkspaceGitChangesResponse,
    WorkspaceGitDiffResponse,
    WorkspaceRootsResponse,
    WorkspaceSearchResponse,
    WorkspaceTreeResponse,
)
from conflua.application.workspace_files.path_policy import (
    DEFAULT_SEARCH_LIMIT,
    DEFAULT_TREE_LIMIT,
    MAX_SEARCH_LIMIT,
    MAX_TREE_LIMIT,
)
from conflua.domain.rooms.text import NulFreeText
from conflua.interfaces.http.workspace_files.dependencies import (
    RoomWorkspaceRootsDependency,
    WorkspaceFilesServiceDependency,
)

router = APIRouter(prefix="/room/{room_id}/workspace", tags=["workspace-files"])


@router.get("/roots", response_model=WorkspaceRootsResponse)
def list_workspace_roots(
    room_id: str,
    roots: RoomWorkspaceRootsDependency,
    service: WorkspaceFilesServiceDependency,
) -> WorkspaceRootsResponse:
    return service.list_roots(room_id, roots)


@router.get("/tree", response_model=WorkspaceTreeResponse)
def list_workspace_tree(
    roots: RoomWorkspaceRootsDependency,
    service: WorkspaceFilesServiceDependency,
    root_id: Annotated[NulFreeText, Query(max_length=128)] = "main",
    path: Annotated[NulFreeText, Query(max_length=2000)] = "",
    include_hidden: Annotated[bool, Query()] = True,
    limit: Annotated[int, Query(ge=1, le=MAX_TREE_LIMIT)] = DEFAULT_TREE_LIMIT,
) -> WorkspaceTreeResponse:
    return service.tree(
        roots,
        root_id=root_id,
        path=path,
        include_hidden=include_hidden,
        limit=limit,
    )


@router.get("/search", response_model=WorkspaceSearchResponse)
def search_workspace_paths(
    roots: RoomWorkspaceRootsDependency,
    service: WorkspaceFilesServiceDependency,
    q: Annotated[NulFreeText, Query(max_length=500)] = "",
    root_id: Annotated[NulFreeText | None, Query(max_length=128)] = None,
    limit: Annotated[int, Query(ge=1, le=MAX_SEARCH_LIMIT)] = DEFAULT_SEARCH_LIMIT,
) -> WorkspaceSearchResponse:
    return service.search(
        roots,
        query=q,
        root_id=root_id,
        limit=limit,
    )


@router.get("/file", response_model=WorkspaceFileResponse)
def read_workspace_file(
    roots: RoomWorkspaceRootsDependency,
    service: WorkspaceFilesServiceDependency,
    root_id: Annotated[NulFreeText, Query(max_length=128)] = "main",
    path: Annotated[NulFreeText, Query(max_length=2000)] = "",
) -> WorkspaceFileResponse:
    return service.read_file(roots, root_id=root_id, path=path)


@router.get("/raw")
def read_workspace_raw_image(
    roots: RoomWorkspaceRootsDependency,
    service: WorkspaceFilesServiceDependency,
    root_id: Annotated[NulFreeText, Query(max_length=128)] = "main",
    path: Annotated[NulFreeText, Query(max_length=2000)] = "",
) -> FileResponse:
    image = service.read_raw_image(roots, root_id=root_id, path=path)
    headers = {
        "X-Content-Type-Options": "nosniff",
        "Cache-Control": "private, no-cache",
    }
    if image.media_type == "image/svg+xml":
        headers["Content-Security-Policy"] = "sandbox"
    return FileResponse(
        image.path,
        media_type=image.media_type,
        headers=headers,
    )


@router.get("/git/changes", response_model=WorkspaceGitChangesResponse)
def list_workspace_git_changes(
    room_id: str,
    roots: RoomWorkspaceRootsDependency,
    service: WorkspaceFilesServiceDependency,
    root_id: Annotated[NulFreeText | None, Query(max_length=128)] = None,
) -> WorkspaceGitChangesResponse:
    return service.git_changes(room_id, roots, root_id=root_id)


@router.get("/git/diff", response_model=WorkspaceGitDiffResponse)
def get_workspace_git_diff(
    roots: RoomWorkspaceRootsDependency,
    service: WorkspaceFilesServiceDependency,
    root_id: Annotated[NulFreeText, Query(max_length=128)] = "main",
    path: Annotated[NulFreeText, Query(max_length=2000)] = "",
) -> WorkspaceGitDiffResponse:
    return service.git_diff(roots, root_id=root_id, path=path)
