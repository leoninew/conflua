from typing import Annotated, cast

from fastapi import Depends
from starlette.requests import HTTPConnection

from conflua.application.read_cursors.service import ReadCursorsService
from conflua.interfaces.http.dto import HttpDependencies


def get_read_cursors(connection: HTTPConnection) -> ReadCursorsService:
    dependencies = getattr(connection.app.state, "http_dependencies", None)
    if isinstance(dependencies, HttpDependencies) and dependencies.read_cursors is not None:
        return dependencies.read_cursors
    return cast(ReadCursorsService, connection.app.state.read_cursors)


ReadCursorsDependency = Annotated[ReadCursorsService, Depends(get_read_cursors)]
