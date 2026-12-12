from typing import Annotated

from fastapi import APIRouter, Query

from conflua.application.dto.filesystem import DirectoryListing
from conflua.domain.rooms.text import NulFreeText
from conflua.interfaces.http.filesystem.dependencies import DirectoryBrowseServiceDependency

router = APIRouter(prefix="/filesystem", tags=["filesystem"])


@router.get("/directories", response_model=DirectoryListing)
def list_directories(
    service: DirectoryBrowseServiceDependency,
    path: Annotated[NulFreeText | None, Query(max_length=1000)] = None,
    include_hidden: Annotated[bool, Query()] = False,
    limit: Annotated[int, Query(ge=1, le=500)] = 200,
) -> DirectoryListing:
    return service.browse(path, include_hidden=include_hidden, limit=limit)
