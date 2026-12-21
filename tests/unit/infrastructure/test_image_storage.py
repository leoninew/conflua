from io import BytesIO
from pathlib import Path
from typing import Literal, cast
from unittest.mock import Mock

import pytest
from PIL import Image

from conflua.application.config import AppConfig, ImageStorageConfig, LimitsConfig
from conflua.bootstrap.dependencies import create_http_dependencies
from conflua.bootstrap.paths import LocalStoragePaths
from conflua.bootstrap.settings import (
    BodyLoggingSettings,
    LoggingSettings,
    RequestLogMessages,
    ResponseLogMessages,
)
from conflua.domain.rooms.errors import RoomInputError
from conflua.infrastructure.images.dependencies import (
    create_image_store,
    resolve_local_image_directory,
)
from conflua.infrastructure.images.files import FileImageStore


def _png_bytes() -> bytes:
    buffer = BytesIO()
    Image.new("RGB", (2, 2)).save(buffer, format="PNG")
    return buffer.getvalue()


def _logging_settings() -> LoggingSettings:
    return LoggingSettings(
        body=BodyLoggingSettings(limit=1024),
        request=RequestLogMessages(begin="b", body="rb", end="e", failed="f"),
        response=ResponseLogMessages(body="rs"),
    )


def test_create_image_store_defaults_to_fallback_root(tmp_path: Path) -> None:
    room_id = "0000000000123"
    channel_id = "0000000000124"
    payload = _png_bytes()
    fallback_root = tmp_path / "rooms"

    for config in (None, ImageStorageConfig(backend="local", local_directory=None)):
        assert resolve_local_image_directory(fallback_root, config) == fallback_root.resolve()
        store = create_image_store(fallback_root, config=config).for_channel(channel_id)
        stored = store.save(room_id, payload)
        assert stored.path.is_relative_to(fallback_root.resolve())
        assert store.read(room_id, stored.id).path.read_bytes() == payload


def test_create_image_store_uses_custom_local_directory_and_max_bytes(tmp_path: Path) -> None:
    room_id = "0000000000123"
    channel_id = "0000000000124"
    payload = _png_bytes()
    fallback_root = tmp_path / "rooms"
    custom_dir = tmp_path / "custom-images"
    config = ImageStorageConfig(backend="local", local_directory=custom_dir)

    assert resolve_local_image_directory(fallback_root, config) == custom_dir.resolve()
    store = create_image_store(fallback_root, config=config).for_channel(channel_id)
    stored = store.save(room_id, payload)

    assert stored.path == (
        custom_dir.resolve() / room_id / "channels" / channel_id / "images" / f"{stored.id}.png"
    )
    assert store.read(room_id, stored.id).path.read_bytes() == payload

    limited_store = create_image_store(fallback_root, config=config, max_bytes=len(payload) - 1)
    with pytest.raises(RoomInputError, match="size limit"):
        limited_store.for_channel(channel_id).save(room_id, payload)


@pytest.mark.parametrize("backend", ["s3", "minio"])
def test_image_storage_factory_rejects_unknown_backend(tmp_path: Path, backend: str) -> None:
    invalid_config = ImageStorageConfig(backend=cast(Literal["local"], backend))
    with pytest.raises(ValueError, match=f"Unsupported image storage backend: {backend!r}"):
        resolve_local_image_directory(tmp_path / "rooms", invalid_config)
    with pytest.raises(ValueError, match=f"Unsupported image storage backend: {backend!r}"):
        create_image_store(tmp_path / "rooms", config=invalid_config)


def test_create_http_dependencies_forwards_images_config(tmp_path: Path) -> None:
    paths = LocalStoragePaths.resolve(tmp_path / "data")
    custom_dir = (tmp_path / "object-cache").resolve()
    config = AppConfig(
        limits=LimitsConfig(image_max_bytes=2048),
        images=ImageStorageConfig(backend="local", local_directory=custom_dir),
    )

    deps = create_http_dependencies(
        Mock(),
        Mock(),
        Mock(),
        Mock(),
        _logging_settings(),
        paths=paths,
        guard=Mock(),
        allowed_models_provider=lambda _: (),
        config=config,
    )
    assert isinstance(deps.image_store, FileImageStore)
    assert deps.image_store.root == custom_dir
    assert deps.image_store.max_bytes == 2048

    default_deps = create_http_dependencies(
        Mock(),
        Mock(),
        Mock(),
        Mock(),
        _logging_settings(),
        paths=paths,
        guard=Mock(),
        allowed_models_provider=lambda _: (),
    )
    assert isinstance(default_deps.image_store, FileImageStore)
    assert default_deps.image_store.root == paths.rooms
