import re
import warnings
from io import BytesIO
from pathlib import Path
from uuid import uuid4

from PIL import Image, UnidentifiedImageError

from conflua.application.dto.images import StoredImage
from conflua.application.images.ports import MAX_IMAGE_BYTES
from conflua.domain.identifiers import is_tsid
from conflua.domain.rooms.errors import RoomInputError, RoomNotFoundError

_FORMATS = {
    "PNG": ("png", "image/png"),
    "JPEG": ("jpg", "image/jpeg"),
    "WEBP": ("webp", "image/webp"),
}


class FileImageStore:
    """Store images under <rooms root>/<room ID>/channels/<channel ID>/images."""

    def __init__(
        self, root: Path, channel_id: str | None = None, *, max_bytes: int = MAX_IMAGE_BYTES
    ) -> None:
        self.root = root.expanduser().resolve()
        if channel_id is not None and not is_tsid(channel_id):
            raise RoomNotFoundError("频道不存在", code="channel_not_found")
        self.channel_id = channel_id
        self.max_bytes = max_bytes

    def for_channel(self, channel_id: str) -> "FileImageStore":
        return FileImageStore(self.root, channel_id, max_bytes=self.max_bytes)

    def _directory(self, room_id: str) -> Path:
        if not is_tsid(room_id):
            raise RoomNotFoundError("Room not found", code="room_not_found")
        if self.channel_id is None:
            raise RuntimeError("Image storage requires an explicit channel")
        return self.root / room_id / "channels" / self.channel_id / "images"

    def save(self, room_id: str, content: bytes) -> StoredImage:
        if not content:
            raise RoomInputError("Empty image content", code="image_invalid")
        if len(content) > self.max_bytes:
            raise RoomInputError("Image exceeds the size limit", code="image_too_large")
        try:
            with warnings.catch_warnings():
                warnings.simplefilter("error", Image.DecompressionBombWarning)
                with Image.open(BytesIO(content)) as image:
                    image_format = image.format or ""
                    if image_format not in _FORMATS or getattr(image, "is_animated", False):
                        raise RoomInputError("Use a PNG, JPEG or WebP image", code="image_invalid")
                    image.load()
        except (
            UnidentifiedImageError,
            OSError,
            SyntaxError,
            ValueError,
            Image.DecompressionBombError,
            Image.DecompressionBombWarning,
        ) as exc:
            raise RoomInputError("Invalid image content", code="image_invalid") from exc
        extension, media_type = _FORMATS[image_format]
        image_id = f"img-{uuid4().hex}"
        directory = self._directory(room_id)
        directory.mkdir(parents=True, exist_ok=True)
        path = directory / f"{image_id}.{extension}"
        with path.open("xb") as output:
            output.write(content)
        return StoredImage(image_id, path, media_type, len(content))

    def read(self, room_id: str, image_id: str) -> StoredImage:
        directory = self._directory(room_id)
        if re.fullmatch(r"img-[a-f0-9]{32}", image_id):
            for extension, media_type in _FORMATS.values():
                path = directory / f"{image_id}.{extension}"
                if path.is_file():
                    return StoredImage(image_id, path, media_type, path.stat().st_size)
        raise RoomNotFoundError("Image not found", code="image_not_found")
