from pathlib import Path

from conflua.application.read_cursors.service import ReadCursorsService
from conflua.bootstrap.paths import user_data_root
from conflua.bootstrap.settings import Settings
from conflua.infrastructure.read_cursors.dependencies import create_read_cursors_store

READ_CURSORS_FILENAME = "read-cursors.json"


def resolve_read_cursors_path(settings: Settings, *, user_root: Path | None = None) -> Path:
    if user_root is not None:
        return user_root / READ_CURSORS_FILENAME
    if settings.profile == "debug":
        return settings.data.directory / READ_CURSORS_FILENAME
    return user_data_root() / READ_CURSORS_FILENAME


def create_read_cursors_service(
    settings: Settings, *, user_root: Path | None = None
) -> ReadCursorsService:
    return ReadCursorsService(
        create_read_cursors_store(resolve_read_cursors_path(settings, user_root=user_root))
    )
