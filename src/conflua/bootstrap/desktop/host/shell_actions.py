from __future__ import annotations

import logging
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path, PurePosixPath, PureWindowsPath
from typing import Any

from fastapi import FastAPI

from conflua.application.dto.preferences import (
    DEFAULT_EXTERNAL_EDITOR,
    DEFAULT_EXTERNAL_EDITOR_COMMAND,
    ExternalEditorPreference,
)
from conflua.application.persistence import resolve_channel
from conflua.application.preferences.service import PreferencesService
from conflua.application.workspace_files.models import (
    build_workspace_roots,
    is_valid_git_worktree_root_id,
)
from conflua.application.workspace_files.ports import WorkspaceGitReader
from conflua.bootstrap.desktop.host.server import DesktopAppServices
from conflua.domain.rooms.errors import RoomConflictError, RoomNotFoundError
from conflua.infrastructure.persistence.dependencies import create_repository_scope
from conflua.infrastructure.runtimes.network import sanitize_host_terminal_env
from conflua.infrastructure.workspace_files.local_git import LocalWorkspaceGitReader

logger = logging.getLogger("conflua.desktop")
_LINUX_TERMINAL_CANDIDATES: tuple[str, ...] = (
    "x-terminal-emulator",
    "gnome-terminal",
    "konsole",
    "xfce4-terminal",
    "xterm",
)
_WINDOWS_DRIVE_RE = re.compile(r"^[A-Za-z]:")
_AUTO_EDITOR_ORDER: tuple[str, ...] = ("vscode", "cursor", "windsurf")
_VSCODE_FAMILY_BASENAMES = frozenset(
    {"code", "code-insiders", "codium", "vscodium", "cursor", "windsurf"}
)
_EDITOR_CLI_CANDIDATES: dict[str, dict[str, tuple[str, ...]]] = {
    "vscode": {
        "win32": ("code.cmd", "code", "Code.exe"),
        "darwin": ("code",),
        "linux": ("code",),
    },
    "cursor": {
        "win32": ("cursor.cmd", "cursor", "Cursor.exe"),
        "darwin": ("cursor",),
        "linux": ("cursor",),
    },
    "windsurf": {
        "win32": ("windsurf.cmd", "windsurf", "Windsurf.exe"),
        "darwin": ("windsurf",),
        "linux": ("windsurf",),
    },
}
_MACOS_EDITOR_APP_PATHS: dict[str, tuple[str, ...]] = {
    "vscode": (
        "/Applications/Visual Studio Code.app/Contents/Resources/app/bin/code",
        "~/Applications/Visual Studio Code.app/Contents/Resources/app/bin/code",
    ),
    "cursor": (
        "/Applications/Cursor.app/Contents/Resources/app/bin/cursor",
        "~/Applications/Cursor.app/Contents/Resources/app/bin/cursor",
    ),
    "windsurf": (
        "/Applications/Windsurf.app/Contents/Resources/app/bin/windsurf",
        "~/Applications/Windsurf.app/Contents/Resources/app/bin/windsurf",
    ),
}
_WINDOWS_EDITOR_SUBPATHS: dict[str, tuple[tuple[str, tuple[str, ...]], ...]] = {
    "vscode": (
        ("LOCALAPPDATA", ("Programs", "Microsoft VS Code", "Code.exe")),
        ("LOCALAPPDATA", ("Programs", "Microsoft VS Code", "bin", "code.cmd")),
        ("ProgramFiles", ("Microsoft VS Code", "Code.exe")),
        ("ProgramFiles", ("Microsoft VS Code", "bin", "code.cmd")),
        ("ProgramFiles(x86)", ("Microsoft VS Code", "Code.exe")),
        ("ProgramFiles(x86)", ("Microsoft VS Code", "bin", "code.cmd")),
    ),
    "cursor": (
        ("LOCALAPPDATA", ("Programs", "cursor", "Cursor.exe")),
        ("LOCALAPPDATA", ("Programs", "cursor", "resources", "app", "bin", "cursor.cmd")),
        ("ProgramFiles", ("Cursor", "Cursor.exe")),
        ("ProgramFiles", ("Cursor", "resources", "app", "bin", "cursor.cmd")),
    ),
    "windsurf": (
        ("LOCALAPPDATA", ("Programs", "Windsurf", "Windsurf.exe")),
        ("LOCALAPPDATA", ("Programs", "Windsurf", "bin", "windsurf.cmd")),
        ("ProgramFiles", ("Windsurf", "Windsurf.exe")),
        ("ProgramFiles", ("Windsurf", "bin", "windsurf.cmd")),
    ),
}


def _validate_position(value: int | None) -> bool:
    return value is None or (isinstance(value, int) and not isinstance(value, bool) and value >= 1)


def _is_vscode_family_executable(executable: str) -> bool:
    name = Path(executable).name.lower()
    for suffix in (".exe", ".cmd", ".bat"):
        if name.endswith(suffix):
            name = name[: -len(suffix)]
            break
    return name in _VSCODE_FAMILY_BASENAMES


def _build_editor_command(
    executable: str,
    root_dir: Path,
    target_path: Path,
    *,
    is_file_target: bool,
    editor_id: str,
    line: int | None,
    column: int | None,
) -> list[str]:
    is_vscode_family = editor_id in _AUTO_EDITOR_ORDER or _is_vscode_family_executable(executable)
    if is_vscode_family:
        if is_file_target:
            goto = str(target_path)
            if line is not None:
                goto = f"{goto}:{line}:{column}" if column is not None else f"{goto}:{line}"
            return [executable, str(root_dir), "--goto", goto]
        return [executable, str(target_path)]
    return [executable, str(target_path)]


class DesktopWorkspaceActionService:
    """Open registered room/channel workspace directories safely without arbitrary paths."""

    def __init__(
        self,
        app: FastAPI | None,
        *,
        git_reader: WorkspaceGitReader | None = None,
    ) -> None:
        self._app = app
        self._git_reader: WorkspaceGitReader = git_reader or LocalWorkspaceGitReader()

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
                    env=sanitize_host_terminal_env(),
                    close_fds=True,
                    shell=False,
                )
                return {"status": "ok"}
            return self._open_linux_terminal(resolved)
        except (OSError, subprocess.SubprocessError):
            logger.exception("Failed to open workspace directory in terminal")
            return {"status": "error", "code": "open_failed"}

    def open_in_editor(
        self,
        room_id: str,
        channel_id: str | None = None,
        root_id: str | None = None,
        relative_path: str | None = None,
        line: int | None = None,
        column: int | None = None,
    ) -> dict[str, Any]:
        if not _validate_position(line) or not _validate_position(column):
            return {"status": "invalid_request", "code": "invalid_position"}

        effective_channel_id, git_worktree_root_id, root_failure = self._resolve_root_target(
            channel_id, root_id
        )
        if root_failure is not None:
            return root_failure

        if git_worktree_root_id is not None:
            root_dir, dir_failure = self._resolve_git_worktree_directory(
                room_id, git_worktree_root_id
            )
        else:
            root_dir, dir_failure = self._resolve_workspace_directory(room_id, effective_channel_id)
        if dir_failure is not None:
            return dir_failure
        assert root_dir is not None

        target_path, is_file_target, path_failure = self._resolve_target_path(
            root_dir, relative_path
        )
        if path_failure is not None:
            return path_failure
        assert target_path is not None

        editor_preference, custom_command = self._get_editor_preferences()
        resolved_editor, executable, unavailable = self._resolve_editor_executable(
            editor_preference, custom_command
        )
        if unavailable is not None:
            return unavailable
        assert resolved_editor is not None and executable is not None

        command = _build_editor_command(
            executable,
            root_dir,
            target_path,
            is_file_target=is_file_target,
            editor_id=resolved_editor,
            line=line,
            column=column,
        )
        popen_kwargs: dict[str, Any] = {
            "cwd": str(root_dir),
            "env": sanitize_host_terminal_env(),
            "shell": False,
            "stdin": subprocess.DEVNULL,
            "stdout": subprocess.DEVNULL,
            "stderr": subprocess.DEVNULL,
        }
        if sys.platform == "win32":
            popen_kwargs["creationflags"] = getattr(subprocess, "CREATE_NO_WINDOW", 0)
        else:
            popen_kwargs["close_fds"] = True
        try:
            subprocess.Popen(command, **popen_kwargs)
        except (OSError, subprocess.SubprocessError):
            logger.exception("Failed to open workspace target in external editor")
            return {"status": "error", "code": "open_failed"}
        return {"status": "ok", "editor": resolved_editor}

    def _resolve_root_target(
        self, channel_id: str | None, root_id: str | None
    ) -> tuple[str | None, str | None, dict[str, Any] | None]:
        if root_id is not None:
            if not isinstance(root_id, str):
                return None, None, {"status": "invalid_request", "code": "invalid_root"}
            clean_root_id = root_id.strip()
            if clean_root_id:
                if clean_root_id == "main":
                    return None, None, None
                if clean_root_id.startswith("channel:"):
                    parsed = clean_root_id.removeprefix("channel:").strip()
                    if not parsed:
                        return None, None, {"status": "invalid_request", "code": "invalid_root"}
                    return parsed, None, None
                if clean_root_id.startswith("worktree:"):
                    if not is_valid_git_worktree_root_id(clean_root_id):
                        return None, None, {"status": "invalid_request", "code": "invalid_root"}
                    return None, clean_root_id, None
                return None, None, {"status": "invalid_request", "code": "invalid_root"}
        return channel_id, None, None

    def _resolve_target_path(
        self, root_dir: Path, relative_path: str | None
    ) -> tuple[Path | None, bool, dict[str, Any] | None]:
        if relative_path is None:
            return root_dir, False, None
        if not isinstance(relative_path, str):
            return None, False, {"status": "invalid_path", "code": "invalid_relative_path"}
        if any(ord(char) < 32 for char in relative_path):
            return None, False, {"status": "invalid_path", "code": "invalid_relative_path"}
        if not relative_path.strip():
            return root_dir, False, None
        if relative_path.startswith(("/", "\\")) or _WINDOWS_DRIVE_RE.match(relative_path):
            return None, False, {"status": "invalid_path", "code": "invalid_relative_path"}
        normalized = relative_path.replace("\\", "/")
        if (
            PurePosixPath(normalized).is_absolute()
            or Path(relative_path).is_absolute()
            or PureWindowsPath(relative_path).is_absolute()
        ):
            return None, False, {"status": "invalid_path", "code": "invalid_relative_path"}
        raw_parts = normalized.split("/")
        if any(part == ".." for part in raw_parts):
            return None, False, {"status": "invalid_path", "code": "invalid_relative_path"}
        clean_parts = [part for part in raw_parts if part and part != "."]
        if not clean_parts:
            return root_dir, False, None

        try:
            root_resolved = root_dir.resolve()
            resolved = root_resolved.joinpath(*clean_parts).resolve(strict=False)
            if not resolved.is_relative_to(root_resolved):
                return None, False, {"status": "invalid_path", "code": "path_escape"}
            if not resolved.exists():
                return None, False, {"status": "missing_path", "code": "file_not_found"}
            return resolved, resolved.is_file(), None
        except (OSError, RuntimeError, ValueError):
            return None, False, {"status": "invalid_path", "code": "invalid_relative_path"}

    def _get_editor_preferences(self) -> tuple[ExternalEditorPreference, str]:
        services = DesktopAppServices.from_app(self._app)
        prefs_service: PreferencesService | None = None
        if (
            services.http_dependencies is not None
            and services.http_dependencies.preferences is not None
        ):
            prefs_service = services.http_dependencies.preferences
        elif self._app is not None:
            candidate = getattr(self._app.state, "preferences", None)
            if isinstance(candidate, PreferencesService):
                prefs_service = candidate
        if prefs_service is None:
            return DEFAULT_EXTERNAL_EDITOR, DEFAULT_EXTERNAL_EDITOR_COMMAND
        prefs = prefs_service.get()
        return prefs.external_editor, prefs.external_editor_command

    def _resolve_editor_executable(
        self, preference: ExternalEditorPreference, custom_command: str
    ) -> tuple[str | None, str | None, dict[str, Any] | None]:
        if preference == "custom":
            command = custom_command.strip()
            if not command or any(ord(char) < 32 for char in command):
                return (
                    None,
                    None,
                    {
                        "status": "unsupported",
                        "code": "editor_unavailable",
                        "editor": "custom",
                        "message": "Custom external editor command is not configured.",
                    },
                )
            executable = self._locate_custom_executable(command)
            if executable is not None:
                return "custom", executable, None
            return (
                None,
                None,
                {
                    "status": "unsupported",
                    "code": "editor_unavailable",
                    "editor": "custom",
                    "message": f"Custom external editor executable not found: {command}",
                },
            )

        candidates = _AUTO_EDITOR_ORDER if preference == "auto" else (preference,)
        for editor_id in candidates:
            executable = self._locate_known_editor(editor_id)
            if executable is not None:
                return editor_id, executable, None
        tried = ", ".join(candidates)
        return (
            None,
            None,
            {
                "status": "unsupported",
                "code": "editor_unavailable",
                "editor": preference,
                "message": (
                    f"No supported external editor executable was found (tried: {tried}). "
                    "Install VS Code, Cursor, or Windsurf, or configure a custom editor command."
                ),
            },
        )

    def _locate_custom_executable(self, command: str) -> str | None:
        candidate = Path(command).expanduser()
        if candidate.is_file():
            return str(candidate)
        return shutil.which(command)

    def _locate_known_editor(self, editor_id: str) -> str | None:
        platform_key = (
            "win32"
            if sys.platform == "win32"
            else ("darwin" if sys.platform == "darwin" else "linux")
        )
        for name in _EDITOR_CLI_CANDIDATES[editor_id][platform_key]:
            found = shutil.which(name)
            if found:
                return found
        if platform_key == "win32":
            for env_key, subparts in _WINDOWS_EDITOR_SUBPATHS[editor_id]:
                base = os.environ.get(env_key, "")
                if not base:
                    continue
                candidate = Path(base).joinpath(*subparts)
                if candidate.is_file():
                    return str(candidate)
        elif platform_key == "darwin":
            for raw_path in _MACOS_EDITOR_APP_PATHS[editor_id]:
                candidate = Path(raw_path).expanduser()
                if candidate.is_file():
                    return str(candidate)
        return None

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
                    env=sanitize_host_terminal_env(),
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
                    env=sanitize_host_terminal_env(),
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

    def _resolve_git_worktree_directory(
        self, room_id: str, worktree_root_id: str
    ) -> tuple[Path | None, dict[str, Any] | None]:
        clean_room_id = room_id.strip() if isinstance(room_id, str) else ""
        if not clean_room_id:
            return None, {"status": "not_found", "code": "room_not_found"}

        database = DesktopAppServices.from_app(self._app).database
        if database is None:
            return None, {"status": "error", "code": "database_unavailable"}

        scope = create_repository_scope(database)
        try:
            with scope.read() as repos:
                room = repos.rooms.room(clean_room_id)
                channels = repos.channels.list_active(
                    clean_room_id, workspace_path=room.workspace_path
                )
        except RoomNotFoundError as exc:
            code = (
                exc.code
                if exc.code in {"room_not_found", "channel_not_found"}
                else "room_not_found"
            )
            return None, {"status": "not_found", "code": code}

        raw_main = room.workspace_path
        if not raw_main or not raw_main.strip() or "\x00" in raw_main:
            return None, {"status": "missing_path", "code": "workspace_path_not_found"}

        worktrees = self._git_reader.list_worktrees(raw_main)
        roots = build_workspace_roots(raw_main, channels, git_worktrees=worktrees)
        matched = next((item for item in roots if item.root_id == worktree_root_id), None)
        if matched is None:
            return None, {"status": "not_found", "code": "workspace_root_not_found"}

        if not matched.path or "\x00" in matched.path:
            return None, {"status": "missing_path", "code": "workspace_path_not_found"}

        try:
            resolved = Path(matched.path).expanduser().resolve()
            if not resolved.is_dir():
                return None, {"status": "missing_path", "code": "workspace_path_not_found"}
        except (OSError, RuntimeError, ValueError):
            return None, {"status": "missing_path", "code": "workspace_path_not_found"}

        return resolved, None
