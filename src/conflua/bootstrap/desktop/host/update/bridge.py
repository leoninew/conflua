from __future__ import annotations

import json
import os
import sys
from pathlib import Path
from typing import Any

PORTABLE_MIGRATION_FILENAME = "portable-migration.json"


def detect_current_install_dir(
    *,
    frozen: bool | None = None,
    executable: Path | None = None,
) -> Path | None:
    """Return the resolved directory containing the frozen executable, or None in dev mode."""
    is_frozen = getattr(sys, "frozen", False) if frozen is None else frozen
    if not is_frozen:
        return None
    exe_path = (executable or Path(sys.executable)).resolve()
    return exe_path.parent


def _normalized_path_key(path: Path) -> str:
    return os.path.normcase(str(path.resolve()))


def read_portable_migration_marker(
    user_root: Path,
    *,
    current_install_dir: Path | None = None,
) -> dict[str, Any] | None:
    """Read migration hint if marker exists and current install dir differs from portable dir."""
    marker_path = user_root.resolve() / PORTABLE_MIGRATION_FILENAME
    if not marker_path.is_file():
        return None
    try:
        raw = json.loads(marker_path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None
    if not isinstance(raw, dict):
        return None
    raw_dir = raw.get("portableInstallDir")
    raw_version = raw.get("targetVersion")
    raw_created = raw.get("createdAt")
    if not isinstance(raw_dir, str) or not raw_dir.strip():
        return None
    portable_dir = Path(raw_dir.strip())
    if current_install_dir is not None and _normalized_path_key(
        current_install_dir
    ) == _normalized_path_key(portable_dir):
        return None
    return {
        "portableInstallDir": str(portable_dir),
        "targetVersion": raw_version.strip() if isinstance(raw_version, str) else None,
        "createdAt": raw_created.strip() if isinstance(raw_created, str) else None,
        "exists": portable_dir.exists(),
    }


def dismiss_portable_migration_marker(user_root: Path) -> bool:
    """Remove the migration hint marker file without touching the old portable directory."""
    marker_path = user_root.resolve() / PORTABLE_MIGRATION_FILENAME
    if not marker_path.exists():
        return False
    marker_path.unlink(missing_ok=True)
    return True
