from __future__ import annotations

import socket
import threading
import time
from collections.abc import Callable, Sequence
from contextlib import ExitStack

import uvicorn

from conflua.application.dto.remote_access import (
    LanInterface,
    LanListenerStatus,
    RemoteInstanceConfig,
)
from conflua.infrastructure.remote_access.asgi_dispatch import ASGIApp
from conflua.infrastructure.remote_access.lan_network import active_lan_interfaces

_STOP_TIMEOUT_SECONDS = 5.0


def _resolve_target_hosts(
    config: RemoteInstanceConfig,
    interfaces: Sequence[LanInterface],
) -> tuple[str, ...]:
    if not config.lan_enabled:
        return ()
    if config.lan_interfaces is not None:
        allowed = {name.casefold() for name in config.lan_interfaces}
        return tuple(
            dict.fromkeys(
                item.host for item in interfaces if item.label.casefold() in allowed and item.host
            )
        )
    if config.lan_host and any(item.host == config.lan_host for item in interfaces):
        return (config.lan_host,)
    if interfaces:
        return (interfaces[0].host,)
    return ()


class LanAccessListener:
    def __init__(
        self,
        app: ASGIApp,
        *,
        interfaces_fn: Callable[[], list[LanInterface]] = active_lan_interfaces,
    ) -> None:
        self._app = app
        self._interfaces_fn = interfaces_fn
        self._lifecycle_lock = threading.Lock()
        self._lock = threading.Lock()
        self._server: uvicorn.Server | None = None
        self._thread: threading.Thread | None = None
        self._target_hosts: tuple[str, ...] = ()
        self._status = LanListenerStatus()
        self._closed = False

    def status(self) -> LanListenerStatus:
        with self._lock:
            return self._status_locked()

    def _status_locked(self) -> LanListenerStatus:
        if self._status.status == "listening" and not (self._thread and self._thread.is_alive()):
            self._status = LanListenerStatus(
                "error",
                "LAN listener exited unexpectedly",
                listening_hosts=(),
                host_errors=self._status.host_errors,
            )
        return self._status

    def apply_config(
        self,
        config: RemoteInstanceConfig,
        *,
        interfaces: Sequence[LanInterface] | None = None,
    ) -> None:
        with self._lifecycle_lock:
            with self._lock:
                if self._closed:
                    return
            if config.lan_enabled:
                resolved_interfaces = (
                    list(self._interfaces_fn()) if interfaces is None else list(interfaces)
                )
                target_hosts = _resolve_target_hosts(config, resolved_interfaces)
            else:
                target_hosts = ()

            with self._lock:
                current_status = self._status_locked()
                if not target_hosts:
                    if (
                        self._server is None
                        and self._thread is None
                        and current_status == LanListenerStatus("disabled")
                    ):
                        return
                elif (
                    current_status.status == "listening"
                    and self._server is not None
                    and self._server.config.port == config.lan_port
                    and current_status.listening_hosts == target_hosts
                    and self._target_hosts == target_hosts
                ):
                    return

            if not self._stop():
                return
            if target_hosts:
                self._start(config.lan_port, target_hosts)

    def _start(self, port: int, target_hosts: tuple[str, ...]) -> None:
        bound_sockets: list[socket.socket] = []
        bound_hosts: list[str] = []
        errors: list[tuple[str, str]] = []

        for host in target_hosts:
            listener = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
            try:
                if hasattr(socket, "SO_EXCLUSIVEADDRUSE"):
                    listener.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
                else:
                    listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
                listener.bind((host, port))
                bound_sockets.append(listener)
                bound_hosts.append(host)
            except OSError as exc:
                listener.close()
                errors.append((host, str(exc)))

        error_tuple = tuple(errors)
        last_error = error_tuple[0][1] if error_tuple else None

        if not bound_sockets:
            with self._lock:
                self._target_hosts = target_hosts
                self._status = LanListenerStatus(
                    "error",
                    last_error or "Unable to bind any LAN interface",
                    listening_hosts=(),
                    host_errors=error_tuple,
                )
            return

        try:
            server = uvicorn.Server(
                uvicorn.Config(
                    self._app,
                    host=bound_hosts[0],
                    port=port,
                    interface="asgi3",
                    loop="asyncio:SelectorEventLoop",
                    lifespan="off",
                    proxy_headers=False,
                    log_config=None,
                    access_log=False,
                    timeout_graceful_shutdown=3,
                )
            )
            thread = threading.Thread(
                target=self._serve,
                args=(server, bound_sockets),
                name="conflua-lan",
                daemon=True,
            )
            with self._lock:
                thread.start()
                self._server, self._thread = server, thread
        except (OSError, RuntimeError) as exc:
            for sock in bound_sockets:
                sock.close()
            with self._lock:
                self._target_hosts = target_hosts
                self._status = LanListenerStatus(
                    "error",
                    str(exc),
                    listening_hosts=(),
                    host_errors=error_tuple,
                )
            return

        deadline = time.monotonic() + 5
        while thread.is_alive() and not server.started and time.monotonic() < deadline:
            thread.join(0.01)
        with self._lock:
            if server.started and thread.is_alive() and self._status.status != "error":
                self._target_hosts = target_hosts
                self._status = LanListenerStatus(
                    "listening",
                    last_error,
                    listening_hosts=tuple(bound_hosts),
                    host_errors=error_tuple,
                )
                return
            error = self._status.last_error or "LAN listener did not start"
        if self._stop():
            with self._lock:
                self._status = LanListenerStatus(
                    "error",
                    error,
                    listening_hosts=(),
                    host_errors=error_tuple,
                )

    def _serve(self, server: uvicorn.Server, listeners: list[socket.socket]) -> None:
        error = "LAN listener exited unexpectedly"
        try:
            with ExitStack() as stack:
                for listener in listeners:
                    stack.enter_context(listener)
                server.run(sockets=listeners)
        except (Exception, SystemExit) as exc:
            error = str(exc)
        finally:
            with self._lock:
                if self._server is server and not server.should_exit:
                    self._status = LanListenerStatus(
                        "error",
                        error,
                        listening_hosts=(),
                        host_errors=self._status.host_errors,
                    )

    def _stop(self) -> bool:
        with self._lock:
            thread = self._thread
            if self._server is not None:
                self._server.should_exit = True
        if thread is not None:
            thread.join(timeout=_STOP_TIMEOUT_SECONDS)
        with self._lock:
            if thread is not None and thread.is_alive():
                self._status = LanListenerStatus("error", "Timed out stopping LAN listener")
                return False
            self._server = None
            self._thread = None
            self._target_hosts = ()
            self._status = LanListenerStatus()
            return True

    def close(self) -> None:
        with self._lifecycle_lock:
            with self._lock:
                self._closed = True
            self._stop()
