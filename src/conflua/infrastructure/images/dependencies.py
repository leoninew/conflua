from pathlib import Path

from conflua.application.images.ports import ImageStore
from conflua.infrastructure.images.files import FileImageStore


def create_image_store(root: Path, *, max_bytes: int | None = None) -> ImageStore:
    if max_bytes is None:
        return FileImageStore(root)
    return FileImageStore(root, max_bytes=max_bytes)
