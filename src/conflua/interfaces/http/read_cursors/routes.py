from fastapi import APIRouter

from conflua.application.dto.read_cursors import UpdatedReadCursors, UpdateReadCursors
from conflua.interfaces.http.read_cursors.dependencies import ReadCursorsDependency

router = APIRouter(prefix="/channel", tags=["read-cursors"])


@router.patch("/read-cursors")
def update_read_cursors(
    request: UpdateReadCursors, service: ReadCursorsDependency
) -> UpdatedReadCursors:
    return service.update(request)
