from __future__ import annotations

import ctypes
import http.client
import json
import os
import sys
import urllib.error
import urllib.parse
import urllib.request
from contextlib import suppress
from dataclasses import dataclass
from pathlib import Path
from tempfile import NamedTemporaryFile
from types import TracebackType

LOCK_FILENAME = "desktop.lock"
RUNTIME_FILENAME = "runtime.json"
ACTIVATION_TOKEN_HEADER = "X-Conflua-Activation-Token"
_LOOPBACK_HOSTS = frozenset({"127.0.0.1", "localhost", "::1"})
_PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
_ERROR_ACCESS_DENIED = 5
_STILL_ACTIVE = 259


@dataclass(frozen=True)
class RuntimeEndpoint:
    pid: int
    url: str
    activation_token: str | None = None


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


def write_runtime_endpoint(
    user_root: Path,
    url: str,
    *,
    pid: int | None = None,
    activation_token: str | None = None,
) -> Path:
    """Atomically publish the active desktop server URL, owner PID, and activation token."""
    user_root.mkdir(parents=True, exist_ok=True)
    target = user_root / RUNTIME_FILENAME
    payload: dict[str, object] = {
        "pid": os.getpid() if pid is None else pid,
        "url": url.rstrip("/"),
    }
    if activation_token:
        payload["activationToken"] = activation_token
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
        if os.name != "nt":
            with suppress(OSError):
                os.chmod(temp_path, 0o600)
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


def read_runtime_endpoint_info(user_root: Path) -> RuntimeEndpoint | None:
    """Return active desktop endpoint metadata if ``runtime.json`` references a live PID."""
    target = user_root / RUNTIME_FILENAME
    try:
        payload = json.loads(target.read_text(encoding="utf-8"))
    except (OSError, UnicodeError, json.JSONDecodeError):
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
    raw_token = payload.get("activationToken")
    token = raw_token.strip() if isinstance(raw_token, str) and raw_token.strip() else None
    return RuntimeEndpoint(pid=pid, url=normalized, activation_token=token)


def read_runtime_endpoint(user_root: Path) -> str | None:
    """Return the active desktop base URL if ``runtime.json`` references a live PID."""
    info = read_runtime_endpoint_info(user_root)
    return info.url if info is not None else None


def _is_loopback_http_url(url: str) -> bool:
    try:
        parsed = urllib.parse.urlsplit(url)
    except ValueError:
        return False
    if parsed.scheme not in {"http", "https"}:
        return False
    host = (parsed.hostname or "").lower()
    if host not in _LOOPBACK_HOSTS:
        return False
    try:
        port = parsed.port
    except ValueError:
        return False
    return port is None or 1 <= port <= 65535


def request_existing_instance_activation(user_root: Path, *, timeout_seconds: float = 2.0) -> bool:
    """Request an already-running local desktop instance to restore and focus its window."""
    info = read_runtime_endpoint_info(user_root)
    if info is None or not info.activation_token or not _is_loopback_http_url(info.url):
        return False
    request = urllib.request.Request(
        f"{info.url}/local/desktop/activate",
        data=b"",
        method="POST",
        headers={
            ACTIVATION_TOKEN_HEADER: info.activation_token,
            "Content-Length": "0",
        },
    )
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    try:
        with opener.open(request, timeout=timeout_seconds) as response:
            return int(getattr(response, "status", 0)) == 200
    except (OSError, ValueError, urllib.error.URLError, http.client.HTTPException):
        return False
