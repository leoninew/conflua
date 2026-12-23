from __future__ import annotations

import logging
import os
import shutil
import subprocess
import sys
from pathlib import Path
from typing import Any

from fastapi import FastAPI

from conflua.application.persistence import resolve_channel
from conflua.bootstrap.desktop.host.server import DesktopAppServices
from conflua.domain.rooms.errors import RoomConflictError, RoomNotFoundError
from conflua.infrastructure.persistence.dependencies import create_repository_scope

logger = logging.getLogger("conflua.desktop")
_LINUX_TERMINAL_CANDIDATES: tuple[str, ...] = (
    "x-terminal-emulator",
    "gnome-terminal",
    "konsole",
    "xfce4-terminal",
    "xterm",
)


class DesktopWorkspaceActionService:
    """Open registered room/channel workspace directories safely without arbitrary paths."""

    def __init__(self, app: FastAPI | None) -> None:
        self._app = app

    def open_in_explorer(self, room_id: str, channel_id: str | None = None) -> dict[str, Any]:
        resolved, failure = self._resolve_workspace_directory(room_id, channel_id)
        if failure is not None:
            return failure
        assert resolved is not None
        try:
            if sys.platform == "win32":
                startfile = getattr(os, "startfile", None)
                if not callable(startfile):
                    return {"status": "unsupported", "code": "explorer_unavailable"}
                startfile(str(resolved))
            elif sys.platform == "darwin":
                subprocess.Popen(["open", str(resolved)], close_fds=True, shell=False)
            else:
                subprocess.Popen(["xdg-open", str(resolved)], close_fds=True, shell=False)
        except (OSError, subprocess.SubprocessError):
            logger.exception("Failed to open workspace directory in explorer")
            return {"status": "error", "code": "open_failed"}
        return {"status": "ok"}

    def open_in_terminal(self, room_id: str, channel_id: str | None = None) -> dict[str, Any]:
        resolved, failure = self._resolve_workspace_directory(room_id, channel_id)
        if failure is not None:
            return failure
        assert resolved is not None
        try:
            if sys.platform == "win32":
                return self._open_windows_terminal(resolved)
            if sys.platform == "darwin":
                subprocess.Popen(
                    ["open", "-a", "Terminal", str(resolved)],
                    close_fds=True,
                    shell=False,
                )
                return {"status": "ok"}
            return self._open_linux_terminal(resolved)
        except (OSError, subprocess.SubprocessError):
            logger.exception("Failed to open workspace directory in terminal")
            return {"status": "error", "code": "open_failed"}

    def _open_windows_terminal(self, resolved: Path) -> dict[str, Any]:
        creationflags = getattr(subprocess, "CREATE_NEW_CONSOLE", 0)
        candidates: tuple[tuple[tuple[str, ...], list[str], bool], ...] = (
            (("wt.exe",), ["-d", str(resolved)], False),
            (("pwsh.exe", "pwsh"), ["-NoExit"], False),
            (("powershell.exe",), ["-NoExit"], False),
            (("cmd.exe",), ["/K"], True),
        )
        for names, args, allow_comspec in candidates:
            executable = next((path for name in names if (path := shutil.which(name))), None)
            if not executable and allow_comspec:
                executable = os.environ.get("COMSPEC")
            if executable:
                subprocess.Popen(
                    [executable, *args],
                    cwd=str(resolved),
                    shell=False,
                    creationflags=creationflags,
                )
                return {"status": "ok"}

        return {"status": "unsupported", "code": "terminal_unavailable"}

    def _open_linux_terminal(self, resolved: Path) -> dict[str, Any]:
        for candidate in _LINUX_TERMINAL_CANDIDATES:
            executable = shutil.which(candidate)
            if executable:
                subprocess.Popen(
                    [executable],
                    cwd=str(resolved),
                    close_fds=True,
                    shell=False,
                )
                return {"status": "ok"}
        return {"status": "unsupported", "code": "terminal_unavailable"}

    def _resolve_workspace_directory(
        self, room_id: str, channel_id: str | None
    ) -> tuple[Path | None, dict[str, Any] | None]:
        clean_room_id = room_id.strip() if isinstance(room_id, str) else ""
        if not clean_room_id:
            return None, {"status": "not_found", "code": "room_not_found"}

        clean_channel_id: str | None
        if channel_id is None:
            clean_channel_id = None
        elif isinstance(channel_id, str):
            stripped = channel_id.strip()
            clean_channel_id = stripped or None
        else:
            return None, {"status": "not_found", "code": "channel_not_found"}

        database = DesktopAppServices.from_app(self._app).database
        if database is None:
            return None, {"status": "error", "code": "database_unavailable"}

        scope = create_repository_scope(database)
        try:
            with scope.read() as repos:
                if clean_channel_id is not None:
                    room, channel = resolve_channel(repos, clean_room_id, clean_channel_id)
                    raw_path = channel.working_path or room.workspace_path
                else:
                    room = repos.rooms.room(clean_room_id)
                    raw_path = room.workspace_path
        except RoomNotFoundError as exc:
            code = (
                exc.code
                if exc.code in {"room_not_found", "channel_not_found"}
                else "room_not_found"
            )
            return None, {"status": "not_found", "code": code}
        except RoomConflictError:
            return None, {"status": "not_found", "code": "channel_not_found"}

        if not raw_path or not raw_path.strip() or "\x00" in raw_path:
            return None, {"status": "missing_path", "code": "workspace_path_not_found"}

        try:
            resolved = Path(raw_path.strip()).expanduser().resolve()
            if not resolved.is_dir():
                return None, {"status": "missing_path", "code": "workspace_path_not_found"}
        except (OSError, RuntimeError, ValueError):
            return None, {"status": "missing_path", "code": "workspace_path_not_found"}

        return resolved, None
