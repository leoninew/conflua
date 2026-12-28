from pathlib import Path

from conflua.infrastructure.read_cursors.store import (
    FileReadCursorsStore as FileReadCursorsStore,
)

__all__ = ["FileReadCursorsStore", "create_read_cursors_store"]


def create_read_cursors_store(path: Path) -> FileReadCursorsStore:
    return FileReadCursorsStore(path)
