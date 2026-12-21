from pathlib import Path

from conflua.application.config import ImageStorageConfig
from conflua.application.images.ports import ImageStore
from conflua.infrastructure.images.files import FileImageStore


def resolve_local_image_directory(
    default_root: Path,
    config: ImageStorageConfig | None = None,
) -> Path:
    active_config = config or ImageStorageConfig()
    if active_config.backend == "local":
        return (active_config.local_directory or default_root).expanduser().resolve()
    raise ValueError(f"Unsupported image storage backend: {active_config.backend!r}")


def create_image_store(
    root: Path,
    *,
    config: ImageStorageConfig | None = None,
    max_bytes: int | None = None,
) -> ImageStore:
    directory = resolve_local_image_directory(root, config)
    if max_bytes is None:
        return FileImageStore(directory)
    return FileImageStore(directory, max_bytes=max_bytes)
