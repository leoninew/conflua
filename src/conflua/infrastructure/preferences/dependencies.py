from pathlib import Path

from conflua.infrastructure.preferences.store import FilePreferencesStore as FilePreferencesStore
from conflua.infrastructure.preferences.system_language import (
    detect_system_language as detect_system_language,
)

__all__ = [
    "FilePreferencesStore",
    "create_preferences_store",
    "detect_system_language",
]


def create_preferences_store(path: Path) -> FilePreferencesStore:
    return FilePreferencesStore(path)
