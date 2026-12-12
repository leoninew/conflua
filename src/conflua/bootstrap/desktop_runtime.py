from __future__ import annotations

import ctypes
import json
import os
import sys
from contextlib import suppress
from pathlib import Path
from tempfile import NamedTemporaryFile
from types import TracebackType

LOCK_FILENAME = "desktop.lock"
RUNTIME_FILENAME = "runtime.json"
_PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
_ERROR_ACCESS_DENIED = 5
_STILL_ACTIVE = 259


class DesktopInstanceAlreadyRunningError(RuntimeError):
    """Raised when another active Conflua desktop instance owns the user data root."""

    def __init__(self, url: str | None = None) -> None:
        self.url = url
        detail = f" at {url}" if url else ""
        super().__init__(f"Another Conflua desktop instance is already running{detail}")


def is_process_alive(pid: int) -> bool:
    """Return whether ``pid`` identifies a currently running OS process."""
    if pid <= 0:
        return False
    if sys.platform == "win32":
        kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
        handle = kernel32.OpenProcess(_PROCESS_QUERY_LIMITED_INFORMATION, False, pid)
        if not handle:
            return ctypes.get_last_error() == _ERROR_ACCESS_DENIED
        try:
            exit_code = ctypes.c_ulong()
            if not kernel32.GetExitCodeProcess(handle, ctypes.byref(exit_code)):
                return False
            return bool(exit_code.value == _STILL_ACTIVE)
        finally:
            kernel32.CloseHandle(handle)
    try:
        os.kill(pid, 0)
    except PermissionError:
        return True
    except OSError:
        return False
    return True


class DesktopInstanceLock:
    """Advisory single-instance OS file lock scoped to one Conflua user root."""

    def __init__(self, user_root: Path) -> None:
        self._user_root = user_root
        self.path = user_root / LOCK_FILENAME
        self._fd: int | None = None

    def acquire(self) -> None:
        self.path.parent.mkdir(parents=True, exist_ok=True)
        fd = os.open(self.path, os.O_CREAT | os.O_RDWR, 0o600)
        try:
            if sys.platform == "win32":
                import msvcrt

                if os.fstat(fd).st_size == 0:
                    os.write(fd, b"\0")
                os.lseek(fd, 0, os.SEEK_SET)
                msvcrt.locking(fd, msvcrt.LK_NBLCK, 1)
            else:
                import fcntl

                fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError:
            os.close(fd)
            raise DesktopInstanceAlreadyRunningError(
                read_runtime_endpoint(self._user_root)
            ) from None
        self._fd = fd

    def release(self) -> None:
        fd = self._fd
        if fd is None:
            return
        self._fd = None
        try:
            if sys.platform == "win32":
                import msvcrt

                with suppress(OSError):
                    os.lseek(fd, 0, os.SEEK_SET)
                    msvcrt.locking(fd, msvcrt.LK_UNLCK, 1)
            else:
                import fcntl

                with suppress(OSError):
                    fcntl.flock(fd, fcntl.LOCK_UN)
        finally:
            os.close(fd)

    def __enter__(self) -> DesktopInstanceLock:
        self.acquire()
        return self

    def __exit__(
        self,
        exc_type: type[BaseException] | None,
        exc: BaseException | None,
        traceback: TracebackType | None,
    ) -> None:
        self.release()


def write_runtime_endpoint(user_root: Path, url: str, *, pid: int | None = None) -> Path:
    """Atomically publish the active desktop server URL and owner PID."""
    user_root.mkdir(parents=True, exist_ok=True)
    target = user_root / RUNTIME_FILENAME
    payload = {"pid": os.getpid() if pid is None else pid, "url": url.rstrip("/")}
    temp_path: Path | None = None
    try:
        with NamedTemporaryFile(
            "w",
            encoding="utf-8",
            dir=user_root,
            prefix=".runtime-",
            suffix=".tmp",
            delete=False,
        ) as handle:
            temp_path = Path(handle.name)
            json.dump(payload, handle, ensure_ascii=False, indent=2)
            handle.write("\n")
        os.replace(temp_path, target)
    except BaseException:
        if temp_path is not None:
            with suppress(OSError):
                temp_path.unlink(missing_ok=True)
        raise
    return target


def clear_runtime_endpoint(user_root: Path, *, pid: int | None = None) -> None:
    """Remove ``runtime.json`` if it still belongs to the specified process."""
    target = user_root / RUNTIME_FILENAME
    expected_pid = os.getpid() if pid is None else pid
    try:
        payload = json.loads(target.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return
    if isinstance(payload, dict) and payload.get("pid") == expected_pid:
        with suppress(OSError):
            target.unlink(missing_ok=True)


def is_desktop_lock_held(user_root: Path) -> bool:
    """Return whether a live Conflua desktop instance currently holds ``desktop.lock``."""
    path = user_root / LOCK_FILENAME
    if not path.is_file():
        return False
    try:
        fd = os.open(path, os.O_RDWR)
    except OSError:
        return False
    try:
        if sys.platform == "win32":
            import msvcrt

            if os.fstat(fd).st_size == 0:
                return False
            os.lseek(fd, 0, os.SEEK_SET)
            try:
                msvcrt.locking(fd, msvcrt.LK_NBLCK, 1)
            except OSError:
                return True
            with suppress(OSError):
                os.lseek(fd, 0, os.SEEK_SET)
                msvcrt.locking(fd, msvcrt.LK_UNLCK, 1)
            return False
        import fcntl

        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError:
            return True
        with suppress(OSError):
            fcntl.flock(fd, fcntl.LOCK_UN)
        return False
    finally:
        os.close(fd)


def is_desktop_exited(user_root: Path) -> bool:
    """Return whether a desktop instance previously ran under ``user_root`` and has exited."""
    if read_runtime_endpoint(user_root) is not None:
        return False
    if not (user_root / LOCK_FILENAME).is_file():
        return False
    return not is_desktop_lock_held(user_root)


def read_runtime_endpoint(user_root: Path) -> str | None:
    """Return the active desktop base URL if ``runtime.json`` references a live PID."""
    target = user_root / RUNTIME_FILENAME
    try:
        payload = json.loads(target.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return None
    if not isinstance(payload, dict):
        return None
    pid = payload.get("pid")
    url = payload.get("url")
    if isinstance(pid, bool) or not isinstance(pid, int) or not is_process_alive(pid):
        return None
    if not isinstance(url, str):
        return None
    normalized = url.strip().rstrip("/")
    if not normalized.startswith(("http://", "https://")):
        return None
    return normalized
