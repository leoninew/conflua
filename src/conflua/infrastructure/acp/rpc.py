from __future__ import annotations

import json
import logging
import shutil
import subprocess
import sys
from collections.abc import Callable, Mapping, Sequence
from concurrent.futures import Future
from concurrent.futures import TimeoutError as FutureTimeoutError
from contextlib import suppress
from pathlib import Path
from threading import Lock, Thread
from typing import Any, cast

from conflua.infrastructure.acp.errors import (
    AcpConfigurationError,
    AcpDisconnectedError,
    AcpRejectedError,
)
from conflua.infrastructure.runtimes.network import child_environment

logger = logging.getLogger(__name__)

type NotificationHandler = Callable[[str, dict[str, Any]], None]
type ServerRequestHandler = Callable[[str, dict[str, Any]], dict[str, Any]]


def _fallback_acp_executable(command_name: str) -> str | None:
    home = Path.home()
    candidates: tuple[Path, ...] = ()
    if command_name == "grok":
        candidates = (home / ".grok" / "bin" / "grok",)
    elif command_name == "agy":
        candidates = (
            (
                home / ".gemini" / "antigravity" / "bin" / "agy",
                home / "Library" / "Application Support" / "Antigravity" / "bin" / "agy",
            )
            if sys.platform == "darwin"
            else (home / ".gemini" / "antigravity" / "bin" / "agy",)
        )
    for candidate in candidates:
        resolved = shutil.which(str(candidate))
        if resolved is not None:
            return resolved
    return None


def resolve_acp_command(command: Sequence[str], *, runtime_label: str = "ACP") -> list[str]:
    if not command or not command[0].strip():
        raise AcpConfigurationError(f"{runtime_label} ACP command cannot be blank")
    executable = shutil.which(command[0]) or _fallback_acp_executable(command[0]) or command[0]
    path = Path(executable)
    if path.suffix.lower() in {".ps1"}:
        raise AcpConfigurationError(
            f"Expected a native {runtime_label} CLI executable rather than a PowerShell script"
        )
    return [executable, *command[1:]]


class AcpRpcClient:
    """Protocol-only stdio JSON-RPC 2.0 client for hosted ACP servers."""

    def __init__(
        self,
        command: Sequence[str],
        timeout: float,
        *,
        env: Mapping[str, str] | None = None,
        on_notification: NotificationHandler | None = None,
        on_request: ServerRequestHandler | None = None,
        on_close: Callable[[], None] | None = None,
        runtime_label: str = "ACP",
    ) -> None:
        self._command = list(command)
        self.timeout = timeout
        self._env = dict(env) if env is not None else None
        self._on_notification = on_notification
        self._on_request = on_request
        self._on_close = on_close
        self._runtime_label = runtime_label

        self._process: subprocess.Popen[str] | None = None
        self._reader: Thread | None = None
        self._write_lock = Lock()
        self._state_lock = Lock()
        self._counter = 0
        self._pending: dict[int, Future[dict[str, Any]]] = {}
        self._closed = False

    @property
    def is_alive(self) -> bool:
        with self._state_lock:
            return not self._closed and self._process is not None and self._process.poll() is None

    def start(self) -> None:
        launch = resolve_acp_command(self._command, runtime_label=self._runtime_label)
        process = subprocess.Popen(
            launch,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            text=True,
            encoding="utf-8",
            errors="replace",
            bufsize=1,
            env=child_environment(self._env),
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
        self._process = process
        self._reader = Thread(
            target=self._read_loop,
            name="conflua-acp-read",
            daemon=True,
        )
        self._reader.start()

    def __enter__(self) -> AcpRpcClient:
        try:
            self.start()
            return self
        except BaseException:
            self.close()
            raise

    def __exit__(self, *args: object) -> None:
        self.close()

    def send_request(
        self, method: str, params: dict[str, Any]
    ) -> tuple[int, Future[dict[str, Any]]]:
        future: Future[dict[str, Any]] = Future()
        with self._state_lock:
            if self._closed or self._process is None or self._process.stdin is None:
                raise AcpDisconnectedError(f"{self._runtime_label} ACP transport is not connected")
            self._counter += 1
            request_id = self._counter
            self._pending[request_id] = future
            stdin = self._process.stdin
        payload = json.dumps(
            {"jsonrpc": "2.0", "id": request_id, "method": method, "params": params},
            ensure_ascii=False,
        )
        try:
            with self._write_lock:
                stdin.write(payload + "\n")
                stdin.flush()
        except OSError as exc:
            with self._state_lock:
                self._pending.pop(request_id, None)
            raise AcpDisconnectedError(
                f"Failed to write to {self._runtime_label} ACP stdin"
            ) from exc
        return request_id, future

    def call(
        self, method: str, params: dict[str, Any], *, timeout: float | None = None
    ) -> dict[str, Any]:
        request_id, future = self.send_request(method, params)
        effective_timeout = self.timeout if timeout is None else timeout
        try:
            return future.result(timeout=effective_timeout)
        except FutureTimeoutError as exc:
            with self._state_lock:
                self._pending.pop(request_id, None)
            raise TimeoutError(method) from exc

    def notify(self, method: str, params: dict[str, Any]) -> None:
        with self._state_lock:
            if self._closed or self._process is None or self._process.stdin is None:
                raise AcpDisconnectedError(f"{self._runtime_label} ACP transport is not connected")
            stdin = self._process.stdin
        payload = json.dumps(
            {"jsonrpc": "2.0", "method": method, "params": params},
            ensure_ascii=False,
        )
        try:
            with self._write_lock:
                stdin.write(payload + "\n")
                stdin.flush()
        except OSError as exc:
            raise AcpDisconnectedError(
                f"Failed to write notification to {self._runtime_label} ACP"
            ) from exc

    def _write_raw(self, payload: dict[str, Any]) -> None:
        with self._state_lock:
            if self._closed or self._process is None or self._process.stdin is None:
                return
            stdin = self._process.stdin
        encoded = json.dumps(payload, ensure_ascii=False)
        with suppress(OSError), self._write_lock:
            stdin.write(encoded + "\n")
            stdin.flush()

    def _read_loop(self) -> None:
        assert self._process is not None and self._process.stdout is not None
        stdout = self._process.stdout
        try:
            for raw_line in stdout:
                line = raw_line.strip()
                if not line:
                    continue
                try:
                    message = json.loads(line)
                except ValueError:
                    logger.debug("Ignoring non-JSON line from %s ACP stdout", self._runtime_label)
                    continue
                if not isinstance(message, dict):
                    continue
                self._dispatch_message(message)
        except OSError:
            pass
        finally:
            self._fail_pending(AcpDisconnectedError(f"{self._runtime_label} ACP transport closed"))
            if self._on_close is not None:
                with suppress(Exception):
                    self._on_close()

    def _dispatch_message(self, message: dict[str, Any]) -> None:
        if "method" in message:
            method = message.get("method")
            params = message.get("params")
            if not isinstance(method, str):
                return
            normalized_params = params if isinstance(params, dict) else {}
            if "id" in message:
                self._handle_server_request(message["id"], method, normalized_params)
            elif self._on_notification is not None:
                with suppress(Exception):
                    self._on_notification(method, normalized_params)
            return

        response_id = message.get("id")
        if not isinstance(response_id, int):
            return
        with self._state_lock:
            future = self._pending.pop(response_id, None)
        if future is None or future.done():
            return
        if "error" in message:
            error = message["error"]
            if (
                isinstance(error, dict)
                and type(error.get("code")) is int
                and isinstance(error.get("message"), str)
            ):
                future.set_exception(
                    AcpRejectedError(error["message"], error["code"], error.get("data"))
                )
            else:
                future.set_exception(
                    AcpDisconnectedError(f"Invalid {self._runtime_label} ACP error payload")
                )
            return
        result = message.get("result")
        if not isinstance(result, dict):
            future.set_exception(
                AcpDisconnectedError(f"Invalid {self._runtime_label} ACP result payload")
            )
            return
        future.set_result(cast(dict[str, Any], result))

    def _handle_server_request(self, request_id: Any, method: str, params: dict[str, Any]) -> None:
        if self._on_request is None:
            self._write_raw(
                {
                    "jsonrpc": "2.0",
                    "id": request_id,
                    "error": {"code": -32601, "message": f"Unsupported client method: {method}"},
                }
            )
            return
        try:
            result = self._on_request(method, params)
            self._write_raw({"jsonrpc": "2.0", "id": request_id, "result": result})
        except Exception as exc:
            self._write_raw(
                {
                    "jsonrpc": "2.0",
                    "id": request_id,
                    "error": {"code": -32000, "message": str(exc) or "Client handler failed"},
                }
            )

    def _fail_pending(self, error: Exception) -> None:
        with self._state_lock:
            self._closed = True
            pending = list(self._pending.values())
            self._pending.clear()
        for future in pending:
            if not future.done():
                future.set_exception(error)

    def close(self) -> None:
        with self._state_lock:
            self._closed = True
            process = self._process
            self._process = None
        if process is not None:
            if process.stdin is not None:
                with suppress(OSError):
                    process.stdin.close()
            try:
                process.wait(timeout=3)
            except subprocess.TimeoutExpired:
                with suppress(OSError):
                    process.terminate()
                try:
                    process.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    with suppress(OSError):
                        process.kill()
                    with suppress(subprocess.TimeoutExpired):
                        process.wait(timeout=3)
            if process.stdout is not None:
                with suppress(OSError):
                    process.stdout.close()
        if self._reader is not None and self._reader.is_alive():
            self._reader.join(timeout=3)
        self._fail_pending(AcpDisconnectedError(f"{self._runtime_label} ACP transport closed"))
