from __future__ import annotations

import asyncio
import errno
import hmac
import logging
import socket
import threading
import time
from collections.abc import AsyncIterator, Awaitable, Callable
from contextlib import asynccontextmanager
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Protocol, runtime_checkable

import uvicorn
from fastapi import FastAPI, Request
from fastapi.responses import JSONResponse
from starlette.datastructures import State

from conflua.application.config import AppConfig
from conflua.application.preferences.service import PreferencesService
from conflua.bootstrap.desktop.host.runtime import ACTIVATION_TOKEN_HEADER
from conflua.bootstrap.http import build_app
from conflua.bootstrap.paths import user_data_root
from conflua.bootstrap.remote_access import (
    DesktopRemoteAccessRuntime,
    create_desktop_remote_access,
    mount_remote_peers,
)
from conflua.bootstrap.settings import Settings
from conflua.infrastructure.persistence.dependencies import Database
from conflua.infrastructure.preferences.dependencies import FilePreferencesStore
from conflua.infrastructure.runtimes.dependencies import RuntimeRouter
from conflua.interfaces.http.dto import HttpDependencies

logger = logging.getLogger("conflua.desktop")
AppFactory = Callable[..., FastAPI]
STARTUP_TIMEOUT_SECONDS = 15
PORT_FALLBACK_SPAN = 20


@runtime_checkable
class _LoopAwareApiServer(Protocol):
    @property
    def loop(self) -> asyncio.AbstractEventLoop | None: ...

    def set_on_loop_shutdown(self, callback: Callable[[], Awaitable[None]] | None) -> None: ...


@dataclass(frozen=True)
class DesktopAppServices:
    database: Database | None = None
    runtime_router: RuntimeRouter | None = None
    http_dependencies: HttpDependencies | None = None
    config: AppConfig | None = None

    @property
    def observation_checkpoint_seconds(self) -> int:
        return (
            self.config.dispatch.observation_checkpoint_seconds if self.config is not None else 30
        )

    @classmethod
    def from_app(cls, app: FastAPI | None) -> DesktopAppServices:
        if app is None:
            return cls()
        state = app.state
        values = state._state if isinstance(state, State) else vars(state)
        return cls(
            database=values.get("database"),
            runtime_router=values.get("runtime_router"),
            http_dependencies=values.get("http_dependencies"),
            config=values.get("config"),
        )


class PortBindError(RuntimeError):
    """Raised when the local desktop API server fails to bind a listening port."""

    def __init__(self, port: int, detail: OSError | str) -> None:
        self.port = port
        self.detail = str(detail)
        super().__init__(f"Could not bind the local API to port {port}: {detail}")


def _is_port_in_use(exc: OSError) -> bool:
    return exc.errno == errno.EADDRINUSE or getattr(exc, "winerror", None) in (10048, 10013)


def _bind_local_listener(
    preferred_port: int, *, fallback_span: int = PORT_FALLBACK_SPAN
) -> tuple[socket.socket, int]:
    candidates = (
        [*range(preferred_port, min(preferred_port + fallback_span + 1, 65536)), 0]
        if preferred_port > 0
        else [0]
    )
    last_error: OSError | None = None
    for index, candidate in enumerate(candidates):
        listener = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        try:
            listener.bind(("127.0.0.1", candidate))
            listener.listen(socket.SOMAXCONN)
            listener.setblocking(False)
            bound_port = int(listener.getsockname()[1])
            if index > 0:
                logger.warning(
                    "Preferred port %s was unavailable; using fallback port %s",
                    preferred_port,
                    bound_port,
                )
            return listener, bound_port
        except OSError as exc:
            listener.close()
            last_error = exc
            if preferred_port <= 0 or not _is_port_in_use(exc):
                raise PortBindError(candidate, exc) from exc
    assert last_error is not None
    raise PortBindError(preferred_port, last_error) from last_error


class LocalApiServer:
    def __init__(
        self,
        settings: Settings,
        static_directory: Path,
        *,
        app_factory: AppFactory = build_app,
        preferences_service: PreferencesService | None = None,
        remote_user_root: Path | None = None,
    ) -> None:
        self.settings = settings
        self.static_directory = static_directory
        self.app_factory = app_factory
        self.url = ""
        self._listener: socket.socket | None = None
        self._app: FastAPI | None = None
        self._server: uvicorn.Server | None = None
        self._thread: threading.Thread | None = None
        self._error: BaseException | None = None
        self._loop: asyncio.AbstractEventLoop | None = None
        self._on_loop_shutdown: Callable[[], Awaitable[None]] | None = None
        self.preferences_service = preferences_service
        self.remote_user_root = remote_user_root or (
            settings.data.directory if settings.profile == "debug" else user_data_root()
        )

    @property
    def app(self) -> FastAPI | None:
        return self._app

    @property
    def loop(self) -> asyncio.AbstractEventLoop | None:
        return self._loop

    def set_on_loop_shutdown(self, callback: Callable[[], Awaitable[None]] | None) -> None:
        self._on_loop_shutdown = callback

    def _wrap_app_lifespan(self, app: FastAPI) -> None:
        if not isinstance(app, FastAPI):
            return
        router = app.router
        original_lifespan = router.lifespan_context
        if original_lifespan is None:
            return

        server_ref = self

        @asynccontextmanager
        async def _capture_loop_lifespan(target_app: FastAPI) -> AsyncIterator[None]:
            server_ref._loop = asyncio.get_running_loop()
            async with original_lifespan(target_app):
                try:
                    yield
                finally:
                    callback = server_ref._on_loop_shutdown
                    if callback is not None:
                        try:
                            await callback()
                        except Exception:
                            logger.exception("Local API loop shutdown callback failed")

        router.lifespan_context = _capture_loop_lifespan

    def start(self) -> str:
        listener, port = _bind_local_listener(
            self.settings.server.port,
            fallback_span=self.settings.desktop.port_fallback_span,
        )
        self._listener = listener
        try:
            self.url = f"http://127.0.0.1:{port}"
            runtime_settings = (
                self.settings
                if port == self.settings.server.port
                else self.settings.model_copy(
                    update={"server": self.settings.server.model_copy(update={"port": port})}
                )
            )
            self._app = self.app_factory(
                settings=runtime_settings,
                static_directory=self.static_directory,
                **(
                    {"preferences_service": self.preferences_service}
                    if self.preferences_service is not None
                    else {}
                ),
            )
            if self._app is not None:
                mount_remote_peers(self._app, self.remote_user_root)
                self._wrap_app_lifespan(self._app)
            self._server = uvicorn.Server(
                uvicorn.Config(
                    self._app,
                    host="127.0.0.1",
                    port=port,
                    timeout_graceful_shutdown=runtime_settings.server.shutdown_grace_seconds,
                    loop="asyncio:SelectorEventLoop",
                    log_config=None,
                    access_log=False,
                    reload=False,
                )
            )
            self._thread = threading.Thread(
                target=self._serve,
                name="conflua-api",
                daemon=True,
            )
            self._thread.start()
            deadline = time.monotonic() + self.settings.desktop.startup_timeout_seconds
            while time.monotonic() < deadline:
                if self._error is not None:
                    raise RuntimeError("FastAPI failed to start") from self._error
                if self._server.started:
                    return self.url
                if not self._thread.is_alive():
                    raise RuntimeError("FastAPI stopped before becoming ready") from self._error
                time.sleep(0.05)
            raise TimeoutError(
                f"FastAPI did not become ready within "
                f"{self.settings.desktop.startup_timeout_seconds} seconds"
            )
        except BaseException:
            try:
                self.stop()
            except Exception:
                logger.exception("Failed to clean up the local API after startup failure")
            self._close_database_if_unstarted()
            raise

    def _serve(self) -> None:
        assert self._server is not None
        assert self._listener is not None
        try:
            self._server.run(sockets=[self._listener])
        except BaseException as exc:
            self._error = exc

    def _close_database_if_unstarted(self) -> None:
        if self._server is not None and self._server.started:
            return
        database = DesktopAppServices.from_app(self._app).database
        if database is not None:
            database.close()

    def stop(self) -> None:
        server = self._server
        thread = self._thread
        if server is not None:
            server.should_exit = True
        if thread is not None and thread.ident is not None:
            thread.join()
        if self._listener is not None:
            self._listener.close()
            self._listener = None

    def __enter__(self) -> LocalApiServer:
        self.start()
        return self

    def __exit__(self, *_: object) -> None:
        self.stop()


_ACTIVATION_LOOPBACK_HOSTS = frozenset({"127.0.0.1", "::1", "localhost", "testclient"})


def mount_desktop_activation_route(
    app: FastAPI,
    *,
    activation_token: str,
    on_activate: Callable[[], None],
) -> None:
    """Expose a loopback-only route to restore and focus the running desktop window."""
    if not activation_token:
        raise ValueError("activation_token must not be empty")

    @app.post("/local/desktop/activate", include_in_schema=False)
    def activate_desktop_window(request: Request) -> JSONResponse:
        client_host = request.client.host if request.client is not None else None
        if request.scope.get("conflua_remote") or client_host not in _ACTIVATION_LOOPBACK_HOSTS:
            return JSONResponse({"detail": "Forbidden"}, status_code=403)
        provided_token = request.headers.get(ACTIVATION_TOKEN_HEADER, "")
        if not provided_token or not hmac.compare_digest(provided_token, activation_token):
            return JSONResponse({"detail": "Forbidden"}, status_code=403)
        on_activate()
        return JSONResponse({"status": "activated"}, status_code=200)


def _create_remote_runtime(
    api_server: Any,
    *,
    state_root: Path,
    settings: Settings,
    preferences: PreferencesService,
) -> DesktopRemoteAccessRuntime:
    loop_aware = isinstance(api_server, _LoopAwareApiServer)
    active_loop = (
        api_server.loop
        if loop_aware and isinstance(api_server.loop, asyncio.AbstractEventLoop)
        else None
    )
    remote_runtime = create_desktop_remote_access(
        app=api_server.app,
        loop=active_loop,
        user_root=state_root,
        settings=settings,
        preferences_store=(
            preferences.store if isinstance(preferences.store, FilePreferencesStore) else None
        ),
    )
    if loop_aware:
        api_server.set_on_loop_shutdown(remote_runtime.close_async)
    return remote_runtime
