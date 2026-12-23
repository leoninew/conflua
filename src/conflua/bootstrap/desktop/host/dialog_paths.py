from __future__ import annotations

import shutil
from pathlib import Path


def resolve_initial_directory(raw_path: str, *, resolve_command: bool = False) -> str:
    text = raw_path.strip()
    if len(text) >= 2 and text[0] in ('"', "'") and text[-1] == text[0]:
        text = text[1:-1].strip()
    if not text or "\x00" in text:
        return str(Path.home())
    try:
        if (
            resolve_command
            and "/" not in text
            and "\\" not in text
            and not Path(text).is_absolute()
        ):
            command_path = shutil.which(text)
            if command_path:
                text = str(Path(command_path).parent)
        candidate = Path(text).expanduser()
    except (OSError, ValueError, RuntimeError):
        return str(Path.home())
    for directory in (candidate, *candidate.parents):
        try:
            if directory.is_dir():
                return str(directory)
        except OSError:
            continue
    return str(Path.home())
