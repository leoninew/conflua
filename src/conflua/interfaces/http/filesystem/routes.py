from typing import Annotated

from fastapi import APIRouter, Depends, Query

from conflua.application.dto.filesystem import DirectoryListing
from conflua.application.filesystem.service import DirectoryBrowseService
from conflua.domain.rooms.text import NulFreeText

router = APIRouter(prefix="/filesystem", tags=["filesystem"])


def get_directory_browse_service() -> DirectoryBrowseService:
    return DirectoryBrowseService()


DirectoryBrowseServiceDependency = Annotated[
    DirectoryBrowseService, Depends(get_directory_browse_service)
]


@router.get("/directories", response_model=DirectoryListing)
def list_directories(
    service: DirectoryBrowseServiceDependency,
    path: Annotated[NulFreeText | None, Query(max_length=1000)] = None,
    include_hidden: Annotated[bool, Query()] = False,
    limit: Annotated[int, Query(ge=1, le=500)] = 200,
) -> DirectoryListing:
    return service.browse(path, include_hidden=include_hidden, limit=limit)
