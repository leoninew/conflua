import errno
import os
import stat
from collections.abc import Callable, Sequence
from pathlib import Path, PureWindowsPath

from conflua.application.dto.filesystem import (
    DirectoryEntry,
    DirectoryListing,
    DirectoryRoot,
)
from conflua.application.errors.filesystem import DirectoryAccessError
from conflua.domain.rooms.errors import RoomInputError
from conflua.domain.rooms.rules import normalize_workspace_path

_DEFAULT_LIMIT = 200
_MAX_LIMIT = 500
_WIN_INVALID_PATH_ERRORS = frozenset({123, 161})


class DirectoryBrowseService:
    """Read-only host directory browser for project workspace selection."""

    def __init__(
        self,
        *,
        home_provider: Callable[[], Path] = Path.home,
        drives_provider: Callable[[], Sequence[str]] | None = None,
        is_windows: bool | None = None,
    ) -> None:
        self._home_provider = home_provider
        self._drives_provider = drives_provider
        self._is_windows_override = is_windows

    def browse(
        self,
        path: str | None = None,
        *,
        include_hidden: bool = False,
        limit: int = _DEFAULT_LIMIT,
    ) -> DirectoryListing:
        if limit < 1 or limit > _MAX_LIMIT:
            raise RoomInputError("Validation error", code="validation_error")

        is_windows = self._is_windows()
        home_dir = self._resolve_home_dir()
        target, fallback_from = self._resolve_target(path, home_dir, is_windows=is_windows)
        entries, truncated = self._scan_directory(
            target,
            include_hidden=include_hidden,
            limit=limit,
            is_windows=is_windows,
        )
        current_path = self._normalize_host_path(target)
        raw_current_path = self._format_raw_host_path(current_path, is_windows=is_windows)
        parent_path = None if target.parent == target else self._normalize_host_path(target.parent)
        return DirectoryListing(
            current_path=current_path,
            raw_current_path=raw_current_path,
            parent_path=parent_path,
            home_path=self._normalize_host_path(home_dir),
            roots=self._list_roots(is_windows=is_windows),
            entries=entries,
            truncated=truncated,
            fallback_from=fallback_from,
        )

    def _is_windows(self) -> bool:
        if self._is_windows_override is not None:
            return self._is_windows_override
        return os.name == "nt"

    def _resolve_home_dir(self) -> Path:
        home = self._home_provider()
        try:
            normalized = normalize_workspace_path(str(home))
        except RoomInputError:
            return home
        return Path(normalized)

    def _normalize_host_path(self, target: Path) -> str:
        try:
            return normalize_workspace_path(str(target))
        except RoomInputError:
            return target.as_posix()

    def _format_raw_host_path(self, normalized: str, *, is_windows: bool) -> str:
        if is_windows:
            return str(PureWindowsPath(normalized))
        return normalized

    def _resolve_target(
        self, path: str | None, home_dir: Path, *, is_windows: bool
    ) -> tuple[Path, str | None]:
        if path is None:
            return home_dir, None
        if "\x00" in path:
            raise RoomInputError("Validation error", code="validation_error")

        raw = path.strip()
        if len(raw) >= 2 and raw[0] in ('"', "'") and raw[-1] == raw[0]:
            raw = raw[1:-1].strip()
        if not raw:
            return home_dir, None
        if raw == "~":
            return home_dir, None
        if raw.startswith(("~/", "~\\")):
            raw = str(home_dir / raw[2:])
        if raw.startswith(("\\\\", "//")):
            raise DirectoryAccessError(
                "Windows UNC paths are not supported",
                code="directory_path_unsupported",
                status_code=422,
            )

        try:
            normalized_input = normalize_workspace_path(raw)
        except RoomInputError:
            return home_dir, raw

        fallback_display = self._format_raw_host_path(normalized_input, is_windows=is_windows)
        candidate = Path(normalized_input)
        if not candidate.is_absolute():
            return home_dir, fallback_display

        try:
            target_stat = os.stat(candidate)
        except PermissionError as exc:
            raise DirectoryAccessError(
                "Directory permission denied",
                code="directory_permission_denied",
                status_code=403,
            ) from exc
        except (FileNotFoundError, NotADirectoryError):
            return self._fallback_to_existing_parent(candidate, home_dir), fallback_display
        except OSError as exc:
            if self._is_invalid_path_os_error(exc):
                return self._fallback_to_existing_parent(candidate, home_dir), fallback_display
            raise DirectoryAccessError(
                "Directory cannot be read",
                code="directory_unreadable",
                status_code=422,
            ) from exc

        if not stat.S_ISDIR(target_stat.st_mode):
            return self._fallback_to_existing_parent(candidate, home_dir), fallback_display
        return candidate, None

    def _is_invalid_path_os_error(self, exc: OSError) -> bool:
        if exc.errno in {errno.EINVAL, errno.ENAMETOOLONG}:
            return True
        return getattr(exc, "winerror", None) in _WIN_INVALID_PATH_ERRORS

    def _fallback_to_existing_parent(self, candidate: Path, home_dir: Path) -> Path:
        for parent in candidate.parents:
            try:
                parent_stat = os.stat(parent)
            except PermissionError as exc:
                raise DirectoryAccessError(
                    "Directory permission denied",
                    code="directory_permission_denied",
                    status_code=403,
                ) from exc
            except OSError:
                continue
            if stat.S_ISDIR(parent_stat.st_mode):
                return parent
        return home_dir

    def _scan_directory(
        self,
        target: Path,
        *,
        include_hidden: bool,
        limit: int,
        is_windows: bool,
    ) -> tuple[list[DirectoryEntry], bool]:
        current_path = self._normalize_host_path(target)
        entries: list[DirectoryEntry] = []
        try:
            with os.scandir(target) as iterator:
                for item in iterator:
                    try:
                        if not item.is_dir(follow_symlinks=True):
                            continue
                    except OSError:
                        continue
                    hidden = self._is_hidden_entry(item, is_windows=is_windows)
                    if not include_hidden and hidden:
                        continue
                    entry_path = (
                        f"{current_path}{item.name}"
                        if current_path.endswith("/")
                        else f"{current_path}/{item.name}"
                    )
                    entries.append(DirectoryEntry(name=item.name, path=entry_path, hidden=hidden))
        except PermissionError as exc:
            raise DirectoryAccessError(
                "Directory permission denied",
                code="directory_permission_denied",
                status_code=403,
            ) from exc
        except OSError as exc:
            raise DirectoryAccessError(
                "Directory cannot be read",
                code="directory_unreadable",
                status_code=422,
            ) from exc

        entries.sort(key=lambda item: (item.name.casefold(), item.name))
        truncated = len(entries) > limit
        return entries[:limit], truncated

    def _is_hidden_entry(self, item: os.DirEntry[str], *, is_windows: bool) -> bool:
        if item.name.startswith("."):
            return True
        if not is_windows:
            return False
        try:
            entry_stat = item.stat(follow_symlinks=False)
        except OSError:
            return False
        attrs = getattr(entry_stat, "st_file_attributes", 0)
        hidden_mask = getattr(stat, "FILE_ATTRIBUTE_HIDDEN", 0x2) | getattr(
            stat, "FILE_ATTRIBUTE_SYSTEM", 0x4
        )
        return bool(attrs & hidden_mask)

    def _list_roots(self, *, is_windows: bool) -> list[DirectoryRoot]:
        if not is_windows:
            return [DirectoryRoot(name="/", path="/")]
        if self._drives_provider is not None:
            drives = self._drives_provider()
        else:
            listdrives = getattr(os, "listdrives", None)
            drives = listdrives() if callable(listdrives) else []

        roots: list[DirectoryRoot] = []
        for drive in drives:
            raw_drive = drive.strip()
            if not raw_drive:
                continue
            if not raw_drive.endswith(("\\", "/")):
                raw_drive = f"{raw_drive}/"
            try:
                normalized = normalize_workspace_path(raw_drive)
            except RoomInputError:
                continue
            name = normalized.rstrip("/") or normalized
            roots.append(DirectoryRoot(name=name, path=normalized))
        return roots
