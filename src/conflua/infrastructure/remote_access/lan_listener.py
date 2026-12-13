from __future__ import annotations

import socket
import threading
import time

import uvicorn

from conflua.application.dto.remote_access import LanListenerStatus, RemoteInstanceConfig
from conflua.infrastructure.remote_access.asgi_dispatch import ASGIApp

_STOP_TIMEOUT_SECONDS = 5.0


class LanAccessListener:
    def __init__(self, app: ASGIApp) -> None:
        self._app = app
        self._lifecycle_lock = threading.Lock()
        self._lock = threading.Lock()
        self._server: uvicorn.Server | None = None
        self._thread: threading.Thread | None = None
        self._status = LanListenerStatus()
        self._closed = False

    def status(self) -> LanListenerStatus:
        with self._lock:
            return self._status_locked()

    def _status_locked(self) -> LanListenerStatus:
        if self._status.status == "listening" and not (self._thread and self._thread.is_alive()):
            self._status = LanListenerStatus("error", "LAN listener exited unexpectedly")
        return self._status

    def apply_config(self, config: RemoteInstanceConfig) -> None:
        with self._lifecycle_lock:
            with self._lock:
                if self._closed or (
                    config.lan_enabled
                    and self._status_locked().status == "listening"
                    and self._server is not None
                    and self._server.config.port == config.lan_port
                ):
                    return
            if self._stop() and config.lan_enabled:
                self._start(config.lan_port)

    def _start(self, port: int) -> None:
        listener = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        try:
            if hasattr(socket, "SO_EXCLUSIVEADDRUSE"):
                listener.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
            else:
                listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
            listener.bind(("0.0.0.0", port))
            server = uvicorn.Server(
                uvicorn.Config(
                    self._app,
                    host="0.0.0.0",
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
                args=(server, listener),
                name="conflua-lan",
                daemon=True,
            )
            with self._lock:
                thread.start()
                self._server, self._thread = server, thread
        except (OSError, RuntimeError) as exc:
            listener.close()
            with self._lock:
                self._status = LanListenerStatus("error", str(exc))
            return
        deadline = time.monotonic() + 5
        while thread.is_alive() and not server.started and time.monotonic() < deadline:
            thread.join(0.01)
        with self._lock:
            if server.started and thread.is_alive() and self._status.status != "error":
                self._status = LanListenerStatus("listening")
                return
            error = self._status.last_error or "LAN listener did not start"
        if self._stop():
            with self._lock:
                self._status = LanListenerStatus("error", error)

    def _serve(self, server: uvicorn.Server, listener: socket.socket) -> None:
        error = "LAN listener exited unexpectedly"
        try:
            with listener:
                server.run(sockets=[listener])
        except (Exception, SystemExit) as exc:
            error = str(exc)
        finally:
            with self._lock:
                if self._server is server and not server.should_exit:
                    self._status = LanListenerStatus("error", error)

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
            self._status = LanListenerStatus()
            return True

    def close(self) -> None:
        with self._lifecycle_lock:
            with self._lock:
                self._closed = True
            self._stop()
