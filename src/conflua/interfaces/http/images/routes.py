from fastapi import APIRouter, UploadFile
from fastapi.responses import FileResponse
from starlette.concurrency import run_in_threadpool

from conflua.application.dto.images import UploadedImage
from conflua.interfaces.http.dependencies import LimitsConfigDependency
from conflua.interfaces.http.persistence import RequestRoomIdDependency
from conflua.interfaces.http.rooms.dependencies import ImageServiceDependency

router = APIRouter(prefix="/channel/{channel_id}/image", tags=["image"])


@router.post("", status_code=201)
async def upload_image(
    file: UploadFile,
    room_id: RequestRoomIdDependency,
    service: ImageServiceDependency,
    limits: LimitsConfigDependency,
) -> UploadedImage:
    try:
        content = await file.read(limits.image_max_bytes + 1)
        return await run_in_threadpool(service.upload, room_id, content)
    finally:
        await file.close()


@router.get("/{image_id}")
def read_image(
    image_id: str,
    room_id: RequestRoomIdDependency,
    service: ImageServiceDependency,
) -> FileResponse:
    image = service.read(room_id, image_id)
    return FileResponse(
        image.path,
        media_type=image.media_type,
        headers={
            "X-Content-Type-Options": "nosniff",
            "Cache-Control": "private, max-age=31536000, immutable",
        },
    )
