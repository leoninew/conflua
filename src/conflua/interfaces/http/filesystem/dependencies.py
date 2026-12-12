from typing import Annotated

from fastapi import Depends

from conflua.application.filesystem.service import DirectoryBrowseService


def get_directory_browse_service() -> DirectoryBrowseService:
    return DirectoryBrowseService()


DirectoryBrowseServiceDependency = Annotated[
    DirectoryBrowseService, Depends(get_directory_browse_service)
]
