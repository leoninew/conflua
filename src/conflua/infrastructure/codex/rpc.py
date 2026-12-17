from __future__ import annotations

import json
import logging
import os
import shutil
import socket
import subprocess
from collections.abc import Callable, Mapping, Sequence
from concurrent.futures import Future
from concurrent.futures import TimeoutError as FutureTimeoutError
from contextlib import ExitStack, suppress
from pathlib import Path
from threading import Lock, Thread, current_thread
from time import monotonic
from typing import Any, Protocol, cast

from websockets.exceptions import InvalidMessage, WebSocketException
from websockets.sync.client import ClientConnection, connect

from conflua import __version__
from conflua.application.errors.members import CodexUnavailableError
from conflua.application.runtimes.ports import CodexRuntimeConfig
from conflua.infrastructure.acp.rpc import AcpRpcClient
from conflua.infrastructure.agent_setup.locator import fallback_agent_executable
from conflua.infrastructure.codex.errors import (
    CodexDaemonNotRunningError,
    ProxyConfigurationError,
    RpcDisconnectedError,
    RpcRejectedError,
)
from conflua.infrastructure.runtimes.network import child_environment, https_proxy_overrides
from conflua.infrastructure.timeouts import (
    CODEX_CONFIG_COMMAND_TIMEOUT_SECONDS,
    codex_daemon_restart_timeout,
    codex_daemon_start_timeout,
)

logger = logging.getLogger(__name__)


class CodexRpc(Protocol):
    timeout: float

    def call(
        self, method: str, params: dict[str, Any], *, timeout: float | None = None
    ) -> dict[str, Any]: ...


def _launch_command(command: Sequence[str]) -> list[str]:
    executable = shutil.which(command[0])
    if executable is None:
        executable = fallback_agent_executable("codex", command[0])
    executable = executable or command[0]
    path = Path(executable)
    if path.suffix.lower() not in {".cmd", ".bat", ".ps1"}:
        return [executable, *command[1:]]

    # npm's Windows shims aren't executable by CreateProcess. Start the official
    # package entry with Node, preserving argv without interpreting a shell script.
    if path.stem.lower() != "codex" or path.suffix.lower() == ".bat":
        raise ProxyConfigurationError(
            "Expected a native Codex executable, Node entry or official npm Codex shim"
        )
    entry = path.parent / "node_modules" / "@openai" / "codex" / "bin" / "codex.js"
    if not entry.is_file():
        raise FileNotFoundError(f"Codex npm entry point not found: {entry}")
    node = path.parent / "node.exe"
    if not node.is_file():
        found = shutil.which("node")
        if found is None or Path(found).suffix.lower() in {".cmd", ".bat", ".ps1"}:
            raise FileNotFoundError("Node executable not found for the Codex npm entry point")
        node = Path(found)
    return [str(node), str(entry), *command[1:]]


def resolve_codex_command(command: Sequence[str]) -> list[str]:
    """Resolve a Codex CLI invocation across native binaries and npm Windows shims."""
    return _launch_command(command)


def write_codex_config(
    executable: str,
    key: str,
    value: str | bool,
    *,
    env: Mapping[str, str] | None = None,
    timeout: Callable[[], float] | float = CODEX_CONFIG_COMMAND_TIMEOUT_SECONDS,
) -> None:
    """Persist a single Codex configuration key via the stdio app-server RPC."""
    next_timeout = timeout if callable(timeout) else (lambda: timeout)
    with AcpRpcClient(
        resolve_codex_command([executable, "app-server", "--listen", "stdio://"]),
        timeout=next_timeout(),
        env=env,
        runtime_label="Codex plugin settings",
    ) as rpc:
        rpc.call(
            "initialize",
            {"clientInfo": {"name": "conflua", "version": __version__}},
            timeout=next_timeout(),
        )
        rpc.notify("initialized", {})
        result = rpc.call(
            "config/batchWrite",
            {"edits": [{"keyPath": key, "value": value, "mergeStrategy": "replace"}]},
            timeout=next_timeout(),
        )
        if result.get("status") != "ok":
            raise RuntimeError(f"Codex settings write was overridden for {key}")


_STDERR_CAPTURE_LIMIT = 4096
_STDERR_SUMMARY_LIMIT = 300
_DAEMON_UNAVAILABLE_TOKENS = (
    "app-server-control.sock",
    "failed to connect to socket",
    "os error 10061",
    "connection refused",
    "no connection could be made",
    "no such file or directory",
    "daemon is not running",
)


def _summarize_stderr(data: bytes) -> str:
    text = data.decode("utf-8", errors="replace")
    lines = [" ".join(line.split()) for line in text.splitlines() if line.strip()]
    if not lines:
        return ""
    summary = " | ".join(lines[:3])
    if len(summary) > _STDERR_SUMMARY_LIMIT:
        return summary[: _STDERR_SUMMARY_LIMIT - 3] + "..."
    return summary


def _is_daemon_not_running(exc: BaseException, stderr_summary: str, returncode: int | None) -> bool:
    lowered = stderr_summary.lower()
    if any(token in lowered for token in _DAEMON_UNAVAILABLE_TOKENS):
        return True
    if isinstance(exc, InvalidMessage) and (
        isinstance(exc.__cause__, EOFError) or returncode not in (None, 0)
    ):
        return True
    return isinstance(exc, EOFError)


def start_codex_daemon(config: CodexRuntimeConfig, *, timeout: float | None = None) -> bool:
    """Best-effort start of the shared Codex app-server daemon for default proxy commands."""
    if config.command[1:] != ("app-server", "proxy"):
        return False
    command = (config.command[0], "app-server", "daemon", "start")
    resolved_timeout = codex_daemon_start_timeout(config.timeout)
    if timeout is not None:
        resolved_timeout = min(resolved_timeout, float(timeout))
    if resolved_timeout <= 0:
        return False
    try:
        completed = subprocess.run(
            _launch_command(command),
            stdin=subprocess.DEVNULL,
            capture_output=True,
            env=child_environment(https_proxy_overrides(config.https_proxy)),
            timeout=resolved_timeout,
            check=False,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
    except (OSError, subprocess.SubprocessError, ProxyConfigurationError) as exc:
        logger.warning("Unable to start shared Codex app-server daemon: %s", exc)
        return False
    if completed.returncode == 0:
        logger.info("Started shared Codex app-server daemon")
        return True
    detail = _summarize_stderr(completed.stderr) or _summarize_stderr(completed.stdout)
    logger.warning(
        "Codex app-server daemon start exited with code %s%s",
        completed.returncode,
        f": {detail}" if detail else "",
    )
    return False


def restart_codex_daemon(config: CodexRuntimeConfig) -> None:
    if config.command[1:] != ("app-server", "proxy"):
        raise CodexUnavailableError("Codex proxy application requires the default daemon socket")
    command = (config.command[0], "app-server", "daemon", "restart")
    try:
        subprocess.run(
            _launch_command(command),
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            env=child_environment(https_proxy_overrides(config.https_proxy)),
            timeout=codex_daemon_restart_timeout(config.timeout),
            check=True,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
    except (OSError, subprocess.SubprocessError, ProxyConfigurationError):
        raise CodexUnavailableError("Unable to confirm Codex daemon restart") from None


def _parse_rpc_result(message: dict[str, Any]) -> dict[str, Any]:
    if "error" in message:
        error = message["error"]
        if (
            not isinstance(error, dict)
            or type(error.get("code")) is not int
            or not isinstance(error.get("message"), str)
        ):
            raise RpcDisconnectedError("Invalid Codex RPC error")
        raise RpcRejectedError(error["message"], error["code"], error.get("data"))
    if not isinstance(message.get("result"), dict):
        raise RpcDisconnectedError("Invalid Codex RPC result")
    return cast(dict[str, Any], message["result"])


def _unsupported_request_reply(request_id: Any) -> str:
    return json.dumps(
        {
            "id": request_id,
            "error": {
                "code": -32601,
                "message": "This metadata client has no request handler.",
            },
        }
    )


class _ProxyTransport:
    """Shared process + socketpair + WebSocket lifecycle for `codex app-server proxy`."""

    def __init__(
        self,
        command: Sequence[str],
        timeout: float,
        *,
        env: Mapping[str, str] | None = None,
    ) -> None:
        self.command = list(command)
        self.timeout = timeout
        self.env = env
        self.process: subprocess.Popen[bytes] | None = None
        self.ws: ClientConnection | None = None
        self.sockets: list[socket.socket] = []
        self.bridges: list[Thread] = []
        self._stderr_buffer = bytearray()
        self._connections = ExitStack()
        self._closed = False

    @property
    def is_alive(self) -> bool:
        return (
            not self._closed
            and self.ws is not None
            and (self.process is None or self.process.poll() is None)
        )

    def open(self) -> ClientConnection:
        process: subprocess.Popen[bytes] | None = None
        try:
            process = subprocess.Popen(
                _launch_command(self.command),
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                env=child_environment(self.env),
                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
            )
            self.process = process
            local, bridge = socket.socketpair()
            self.sockets = [local, bridge]

            def to_proxy() -> None:
                assert process.stdin is not None
                try:
                    while data := bridge.recv(65536):
                        process.stdin.write(data)
                        process.stdin.flush()
                except OSError:
                    pass
                finally:
                    with suppress(OSError):
                        process.stdin.close()

            def from_proxy() -> None:
                assert process.stdout is not None
                try:
                    while data := os.read(process.stdout.fileno(), 65536):
                        bridge.sendall(data)
                except OSError:
                    pass
                finally:
                    with suppress(OSError):
                        bridge.shutdown(socket.SHUT_WR)

            def from_proxy_err() -> None:
                assert process.stderr is not None
                try:
                    while data := os.read(process.stderr.fileno(), 4096):
                        if len(self._stderr_buffer) < _STDERR_CAPTURE_LIMIT:
                            remaining = _STDERR_CAPTURE_LIMIT - len(self._stderr_buffer)
                            self._stderr_buffer.extend(data[:remaining])
                except OSError:
                    pass

            self.bridges = [
                Thread(target=to_proxy, name="conflua-proxy-write", daemon=True),
                Thread(target=from_proxy, name="conflua-proxy-read", daemon=True),
                Thread(target=from_proxy_err, name="conflua-proxy-err", daemon=True),
            ]
            for thread in self.bridges:
                thread.start()
            # The public proxy carries WebSocket frames over stdin/stdout, not JSONL.
            self.ws = self._connections.enter_context(
                connect(
                    "ws://localhost/",
                    sock=local,
                    proxy=None,
                    open_timeout=self.timeout,
                    close_timeout=1,
                    max_size=None,
                )
            )
            return self.ws
        except BaseException as exc:
            if (
                process is not None
                and isinstance(exc, (WebSocketException, EOFError, OSError, TimeoutError))
                and not isinstance(
                    exc, (ProxyConfigurationError, FileNotFoundError, PermissionError)
                )
            ):
                if isinstance(exc, (WebSocketException, EOFError)) and process.poll() is None:
                    with suppress(subprocess.TimeoutExpired):
                        process.wait(timeout=0.5)
                self.close()
                returncode = process.returncode
                detail = _summarize_stderr(bytes(self._stderr_buffer))
                if _is_daemon_not_running(exc, detail, returncode):
                    reason = (
                        f"Codex 共享 daemon 未运行或不可达 ({detail})"
                        if detail
                        else "Codex 共享 daemon 未运行或未就绪"
                    )
                    raise CodexDaemonNotRunningError(reason) from None
                reason = (
                    f"无法连接 Codex proxy ({detail})" if detail else f"无法连接 Codex proxy: {exc}"
                )
                raise RpcDisconnectedError(reason) from exc
            self.close()
            raise

    def close(self) -> None:
        self._closed = True
        with suppress(Exception):
            self._connections.close()
        self.ws = None
        for stream in self.sockets:
            with suppress(OSError):
                stream.shutdown(socket.SHUT_RDWR)
            stream.close()
        self.sockets.clear()
        if self.process is not None:
            # Let the proxy and its Node launcher exit after WebSocket close.
            # Never terminate the shared daemon or user execution hosts.
            try:
                self.process.wait(timeout=3)
            except subprocess.TimeoutExpired:
                self.process.terminate()
                try:
                    self.process.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    self.process.kill()
                    self.process.wait(timeout=3)
            for thread in self.bridges:
                if thread is not current_thread():
                    thread.join(timeout=3)
            self.bridges.clear()
            for pipe in (self.process.stdin, self.process.stdout, self.process.stderr):
                if pipe is not None:
                    pipe.close()
            self.process = None


class ProxyRpc:
    """A short-lived connection to the shared daemon, never its execution host."""

    def __init__(
        self,
        command: list[str],
        timeout: float,
        *,
        env: Mapping[str, str] | None = None,
    ) -> None:
        self.command = command
        self.timeout = timeout
        self._transport = _ProxyTransport(command, timeout, env=env)
        self.ws: ClientConnection | None = None
        self._counter = 0

    def __enter__(self) -> ProxyRpc:
        deadline = monotonic() + self.timeout
        try:
            self.ws = self._transport.open()
            remaining = deadline - monotonic()
            if remaining <= 0:
                raise TimeoutError("initialize")
            self.call(
                "initialize",
                {
                    "clientInfo": {"name": "conflua", "version": "0.1.0"},
                    "capabilities": {"experimentalApi": True},
                },
                timeout=remaining,
            )
            self.ws.send(json.dumps({"method": "initialized", "params": {}}))
            return self
        except BaseException:
            self.close()
            raise

    def call(
        self, method: str, params: dict[str, Any], *, timeout: float | None = None
    ) -> dict[str, Any]:
        if self.ws is None:
            raise RpcDisconnectedError("Codex proxy is not connected")
        effective_timeout = self.timeout if timeout is None else timeout
        if effective_timeout <= 0:
            raise TimeoutError(method)
        deadline = monotonic() + effective_timeout
        self._counter += 1
        request_id = self._counter
        self.ws.send(json.dumps({"id": request_id, "method": method, "params": params}))
        while (remaining := deadline - monotonic()) > 0:
            message = json.loads(self.ws.recv(timeout=remaining))
            if not isinstance(message, dict):
                raise RpcDisconnectedError("Invalid Codex RPC response")
            if "method" in message:
                if "id" in message:
                    self.ws.send(_unsupported_request_reply(message["id"]))
                continue
            if message.get("id") != request_id:
                raise RpcDisconnectedError("Unexpected Codex RPC response ID")
            return _parse_rpc_result(message)
        raise TimeoutError(method)

    def close(self) -> None:
        self.ws = None
        self._transport.close()

    def __exit__(self, *args: object) -> None:
        self.close()


class PersistentProxyRpc:
    """Thread-safe multiplexed persistent connection keeping Codex thread subscriptions alive."""

    def __init__(
        self,
        command: Sequence[str],
        timeout: float,
        *,
        env: Mapping[str, str] | None = None,
        on_activity_change: Callable[[str], None] | None = None,
        on_notification: Callable[[str, dict[str, Any]], None] | None = None,
        on_disconnect: Callable[[], None] | None = None,
        transport_factory: Callable[..., _ProxyTransport] = _ProxyTransport,
    ) -> None:
        self.command = tuple(command)
        self.timeout = timeout
        self._env = env
        self._on_activity_change = on_activity_change
        self._on_notification = on_notification
        self._on_disconnect = on_disconnect
        self._transport_factory = transport_factory

        self._state_lock = Lock()
        self._write_lock = Lock()
        self._transport: _ProxyTransport | None = None
        self._ws: ClientConnection | None = None
        self._reader: Thread | None = None
        self._counter = 0
        self._pending: dict[int, Future[dict[str, Any]]] = {}
        self._closed = False
        self._started = False

    def set_disconnect_callback(self, callback: Callable[[], None] | None) -> None:
        with self._state_lock:
            self._on_disconnect = callback

    def set_activity_callback(self, callback: Callable[[str], None] | None) -> None:
        self._on_activity_change = callback

    def set_notification_callback(
        self, callback: Callable[[str, dict[str, Any]], None] | None
    ) -> None:
        self._on_notification = callback

    @property
    def is_alive(self) -> bool:
        with self._state_lock:
            return (
                not self._closed
                and self._ws is not None
                and self._transport is not None
                and self._transport.is_alive
            )

    def start(self, *, timeout: float | None = None) -> PersistentProxyRpc:
        effective_timeout = self.timeout if timeout is None else timeout
        if effective_timeout <= 0:
            raise TimeoutError("initialize")
        deadline = monotonic() + effective_timeout
        transport_kwargs: dict[str, Any] = {}
        if self._env:
            transport_kwargs["env"] = self._env
        transport = self._transport_factory(self.command, effective_timeout, **transport_kwargs)
        try:
            ws = transport.open()
            reader = Thread(
                target=self._read_loop,
                args=(ws,),
                name="conflua-codex-proxy-listen",
                daemon=True,
            )
            with self._state_lock:
                closed_during_open = self._closed
                if not closed_during_open:
                    self._transport = transport
                    self._ws = ws
                    self._reader = reader
                    reader.start()
            if closed_during_open:
                transport.close()
                raise RpcDisconnectedError("Codex persistent proxy closed during startup")
            remaining = deadline - monotonic()
            if remaining <= 0:
                raise TimeoutError("initialize")
            self.call(
                "initialize",
                {
                    "clientInfo": {"name": "conflua", "version": "0.1.0"},
                    "capabilities": {"experimentalApi": True},
                },
                timeout=remaining,
            )
            self._send_raw(json.dumps({"method": "initialized", "params": {}}))
            with self._state_lock:
                if self._closed:
                    raise RpcDisconnectedError("Codex persistent proxy closed during initialize")
                self._started = True
            return self
        except BaseException:
            self.close()
            raise

    def _send_raw(self, payload: str) -> None:
        with self._state_lock:
            if self._closed or self._ws is None:
                raise RpcDisconnectedError("Codex persistent proxy is not connected")
            ws = self._ws
        try:
            with self._write_lock:
                ws.send(payload)
        except Exception as exc:
            self._mark_disconnected(f"Failed to send Codex RPC frame: {exc}")
            raise RpcDisconnectedError("Codex persistent proxy disconnected while sending") from exc

    def call(
        self, method: str, params: dict[str, Any], *, timeout: float | None = None
    ) -> dict[str, Any]:
        effective_timeout = self.timeout if timeout is None else timeout
        if effective_timeout <= 0:
            raise TimeoutError(method)
        deadline = monotonic() + effective_timeout
        future: Future[dict[str, Any]] = Future()
        with self._state_lock:
            if self._closed or self._ws is None:
                raise RpcDisconnectedError("Codex persistent proxy is not connected")
            self._counter += 1
            request_id = self._counter
            self._pending[request_id] = future
        payload = json.dumps({"id": request_id, "method": method, "params": params})
        try:
            self._send_raw(payload)
        except BaseException:
            with self._state_lock:
                self._pending.pop(request_id, None)
            raise
        try:
            return future.result(timeout=max(0.0, deadline - monotonic()))
        except FutureTimeoutError as exc:
            with self._state_lock:
                self._pending.pop(request_id, None)
            raise TimeoutError(method) from exc

    def _read_loop(self, ws: ClientConnection) -> None:
        reason = "Codex persistent proxy disconnected"
        try:
            while True:
                raw = ws.recv()
                if not isinstance(raw, (str, bytes)):
                    continue
                try:
                    message = json.loads(raw)
                except json.JSONDecodeError:
                    logger.warning("Ignoring malformed JSON frame from Codex proxy")
                    continue
                if not isinstance(message, dict):
                    continue
                if "method" in message:
                    self._handle_incoming_message(message)
                    continue
                req_id = message.get("id")
                if not isinstance(req_id, int):
                    continue
                with self._state_lock:
                    future = self._pending.pop(req_id, None)
                if future is None or future.done():
                    continue
                try:
                    result = _parse_rpc_result(message)
                except Exception as exc:
                    future.set_exception(exc)
                else:
                    future.set_result(result)
        except Exception as exc:
            reason = f"Codex persistent proxy closed: {exc}"
        finally:
            self._mark_disconnected(reason)

    def _handle_incoming_message(self, message: dict[str, Any]) -> None:
        method = message.get("method")
        if "id" in message:
            with suppress(Exception):
                self._send_raw(_unsupported_request_reply(message["id"]))
            return
        params = message.get("params")
        if not isinstance(method, str) or not isinstance(params, dict):
            return
        if method == "thread/status/changed":
            thread_id = params.get("threadId")
            callback = self._on_activity_change
            if isinstance(thread_id, str) and thread_id and callback is not None:
                with suppress(Exception):
                    callback(thread_id)
        notification = self._on_notification
        if notification is not None:
            with suppress(Exception):
                notification(method, params)

    def _mark_disconnected(self, reason: str, *, unexpected: bool = True) -> None:
        with self._state_lock:
            if self._closed:
                return
            self._closed = True
            callback = self._on_disconnect if unexpected and self._started else None
            self._ws = None
            pending = list(self._pending.values())
            self._pending.clear()
            transport = self._transport
            self._transport = None
        for future in pending:
            if not future.done():
                future.set_exception(RpcDisconnectedError(reason))
        if transport is not None:
            with suppress(Exception):
                transport.close()
        if callback is not None:
            with suppress(Exception):
                callback()

    def close(self) -> None:
        self._mark_disconnected("Codex persistent proxy closed", unexpected=False)
        reader = self._reader
        self._reader = None
        if reader is not None and reader is not current_thread():
            reader.join(timeout=3)
