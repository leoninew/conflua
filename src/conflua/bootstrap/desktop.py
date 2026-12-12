from __future__ import annotations

import asyncio
import errno
import importlib
import logging
import shutil
import socket
import sys
import threading
import time
from collections.abc import AsyncIterator, Awaitable, Callable
from contextlib import asynccontextmanager, suppress
from datetime import UTC, datetime, timedelta
from pathlib import Path
from typing import Any
from uuid import uuid4

import uvicorn
from fastapi import FastAPI

from conflua.application.desktop.queries import (
    DesktopActiveSessionReader,
    DesktopExitNotificationReader,
)
from conflua.application.desktop.service import (
    DesktopExitNotificationService,
    DesktopExitSessionService,
)
from conflua.application.dto.preferences import ResolvedLanguage
from conflua.application.messages.service import MessageService
from conflua.application.preferences.service import PreferencesService
from conflua.application.rooms.queries import RoomReader
from conflua.bootstrap.desktop_messages import native_message
from conflua.bootstrap.desktop_runtime import (
    DesktopInstanceAlreadyRunningError,
    DesktopInstanceLock,
    clear_runtime_endpoint,
    write_runtime_endpoint,
)
from conflua.bootstrap.desktop_update import DesktopUpdateManager
from conflua.bootstrap.http import build_app
from conflua.bootstrap.logging import configure_logging
from conflua.bootstrap.paths import load_app_settings, resource_root, user_data_root
from conflua.bootstrap.plugin_sync import start_plugin_sync
from conflua.bootstrap.preferences import create_preferences_service
from conflua.bootstrap.remote_access import (
    DesktopRemoteAccessBridge,
    create_desktop_remote_access,
    mount_remote_peers,
)
from conflua.bootstrap.settings import Settings
from conflua.bootstrap.shell_env import hydrate_macos_shell_environment
from conflua.infrastructure.persistence.dependencies import create_repository_scope
from conflua.infrastructure.persistence.orm.database import Database
from conflua.infrastructure.preferences.store import FilePreferencesStore
from conflua.infrastructure.preferences.system_language import detect_system_language

logger = logging.getLogger("conflua.desktop")
AppFactory = Callable[..., FastAPI]
STARTUP_TIMEOUT_SECONDS = 15
EXIT_NOTIFICATION_SUBMISSION_TIMEOUT_SECONDS = 5
EXIT_BRIDGE_REPLY_GRACE_SECONDS = 0.1
WINDOW_REVEAL_TIMEOUT_SECONDS = 3.0
PORT_FALLBACK_SPAN = 20
_LIGHT_BACKGROUND = "#f5f7fa"
_DARK_BACKGROUND = "#101216"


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
            settings.data.directory if settings.profile == "dev" else user_data_root()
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
        router = getattr(app, "router", None)
        original_lifespan = getattr(router, "lifespan_context", None)
        if router is None or original_lifespan is None:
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
        database = getattr(self._app.state, "database", None) if self._app is not None else None
        close = getattr(database, "close", None)
        if callable(close):
            close()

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


class DesktopExitBridge:
    def __init__(
        self,
        app: FastAPI | None,
        language: Callable[[], ResolvedLanguage],
        notify_offline: Callable[[ResolvedLanguage], None],
        on_confirmed_close: Callable[[], None] | None,
    ) -> None:
        self._app = app
        self._language = language
        self._notify_offline = notify_offline
        self._on_confirmed_close = on_confirmed_close
        self._window: Any = None
        self._lock = threading.Lock()
        self._page_loaded = False
        self._close_confirmed = False
        self._exit_in_progress = False
        self._exit_dialog_open = False

    def confirm_exit(self, close_sessions: bool = False) -> dict[str, Any]:
        if self._begin_exit():
            try:
                if close_sessions:
                    failures = _desktop_exit_session_service(self._app).close_active_sessions()
                    if self._is_close_confirmed():
                        return {"status": "closing", "failures": []}
                    if failures:
                        return {
                            "status": "partial",
                            "failures": [
                                {
                                    "sessionId": failure.session_id,
                                    "code": failure.code,
                                    "status": failure.status,
                                    "bindings": [],
                                }
                                for failure in failures
                            ],
                        }
                else:
                    self._notify_offline(self._language())
                    if self._is_close_confirmed():
                        return {"status": "closing", "failures": []}
                self._finish_exit(destroy=True)
            finally:
                with self._lock:
                    self._exit_in_progress = False
        return {"status": "closing", "failures": []}

    def force_exit(self) -> dict[str, Any]:
        self._finish_exit(destroy=True)
        return {"status": "closing", "failures": []}

    def cancel_exit(self) -> dict[str, str]:
        with self._lock:
            if not self._exit_in_progress:
                self._exit_dialog_open = False
        return {"status": "cancelled"}

    def _is_close_confirmed(self) -> bool:
        with self._lock:
            return self._close_confirmed

    def _begin_exit(self) -> bool:
        with self._lock:
            if self._close_confirmed:
                return False
            if self._exit_in_progress:
                raise RuntimeError("Desktop exit is already in progress")
            self._exit_in_progress = True
            return True

    def _finish_exit(self, *, destroy: bool) -> None:
        with self._lock:
            if self._close_confirmed:
                return
            self._close_confirmed = True
            self._exit_in_progress = False
            self._exit_dialog_open = False
        if self._on_confirmed_close is not None:
            try:
                self._on_confirmed_close()
            except Exception:
                logger.exception("Desktop close callback failed; continuing shutdown")
        if destroy:
            timer = threading.Timer(EXIT_BRIDGE_REPLY_GRACE_SECONDS, self._window.destroy)
            timer.daemon = True
            timer.start()

    def _on_loaded(self) -> None:
        with self._lock:
            self._page_loaded = True

    def _on_closing(self) -> bool:
        with self._lock:
            if self._close_confirmed:
                return True
            if self._exit_in_progress or self._exit_dialog_open:
                return False
            self._exit_dialog_open = True
            page_loaded = self._page_loaded
        active_count: int | None
        try:
            active_count = len(_active_exit_session_ids(self._app))
        except Exception:
            logger.exception("Unable to check active sessions for desktop exit")
            active_count = None
        if active_count == 0:
            self._finish_exit(destroy=False)
            return True
        threading.Thread(
            target=self._request_exit_confirmation,
            args=(active_count if page_loaded else None,),
            name="conflua-desktop-exit",
            daemon=True,
        ).start()
        return False

    def _request_exit_confirmation(self, active_count: int | None) -> None:
        if active_count is not None:
            try:
                opened = self._window.evaluate_js(
                    "window.__confluaRequestDesktopExit ? "
                    f"window.__confluaRequestDesktopExit({{activeSessionCount: {active_count}}}) "
                    ": false"
                )
                if opened is True:
                    return
            except Exception:
                logger.warning("Unable to request the desktop exit dialog", exc_info=True)
        with self._lock:
            if self._close_confirmed or self._exit_in_progress or not self._exit_dialog_open:
                return
            self._exit_in_progress = True
        try:
            language = self._language()
            if self._window.create_confirmation_dialog(
                native_message(language, "exitTitle"), native_message(language, "exitBody")
            ):
                self._notify_offline(language)
                self._finish_exit(destroy=True)
        except Exception:
            logger.exception("Unable to finish native desktop exit confirmation")
        finally:
            with self._lock:
                self._exit_in_progress = False
                self._exit_dialog_open = False


def resolve_initial_directory(raw_path: str, *, resolve_command: bool = False) -> str:
    text = raw_path.strip()
    if len(text) >= 2 and text[0] in ('"', "'") and text[-1] == text[0]:
        text = text[1:-1].strip()
    if not text or "\x00" in text:
        return str(Path.home())
    try:
        if (
            resolve_command
            and "/" not in text
            and "\\" not in text
            and not Path(text).is_absolute()
        ):
            command_path = shutil.which(text)
            if command_path:
                text = str(Path(command_path).parent)
        candidate = Path(text).expanduser()
    except (OSError, ValueError, RuntimeError):
        return str(Path.home())
    for directory in (candidate, *candidate.parents):
        try:
            if directory.is_dir():
                return str(directory)
        except OSError:
            continue
    return str(Path.home())


class DesktopPathBridge:
    def __init__(self, webview_api: Any) -> None:
        self._webview_api = webview_api
        self._window: Any = None

    def pick_directory(self, initial_path: str = "") -> dict[str, str | None]:
        return self._pick(initial_path, resolve_command=False)

    def pick_file(self, initial_path: str = "") -> dict[str, str | None]:
        return self._pick(initial_path, resolve_command=True)

    def _pick(self, initial_path: str, *, resolve_command: bool) -> dict[str, str | None]:
        if self._window is None:
            raise RuntimeError("Desktop window is not ready")
        dialog_types = getattr(self._webview_api, "FileDialog", None)
        dialog_type = getattr(
            dialog_types, "OPEN" if resolve_command else "FOLDER", 10 if resolve_command else 20
        )
        options: dict[str, Any] = {
            "directory": resolve_initial_directory(initial_path, resolve_command=resolve_command),
            "allow_multiple": False,
        }
        if resolve_command and sys.platform == "win32":
            options["file_types"] = (
                "Executable files (*.exe;*.cmd;*.bat;*.com)",
                "All files (*.*)",
            )
        result = self._window.create_file_dialog(dialog_type, **options)
        if not result:
            return {"status": "cancelled", "path": None}
        return {"status": "selected", "path": str(result[0])}


class DesktopWindowBridge:
    def __init__(
        self,
        exit_bridge: DesktopExitBridge,
        path_bridge: DesktopPathBridge,
        remote_bridge: DesktopRemoteAccessBridge | None = None,
        update_manager: DesktopUpdateManager | None = None,
    ) -> None:
        self._exit_bridge = exit_bridge
        self._path_bridge = path_bridge
        self._remote_bridge = remote_bridge
        self._update_manager = update_manager

    def confirm_exit(self, close_sessions: bool = False) -> dict[str, Any]:
        return self._exit_bridge.confirm_exit(close_sessions)

    def force_exit(self) -> dict[str, Any]:
        return self._exit_bridge.force_exit()

    def cancel_exit(self) -> dict[str, str]:
        return self._exit_bridge.cancel_exit()

    def pick_directory(self, initial_path: str = "") -> dict[str, str | None]:
        return self._path_bridge.pick_directory(initial_path)

    def pick_file(self, initial_path: str = "") -> dict[str, str | None]:
        return self._path_bridge.pick_file(initial_path)

    def remote_access_get_state(self) -> dict[str, Any]:
        return self._require_remote_bridge().remote_access_get_state()

    def remote_access_refresh_state(self) -> dict[str, Any]:
        return self._require_remote_bridge().remote_access_refresh_state()

    def remote_access_save_config(self, payload: dict[str, Any]) -> dict[str, Any]:
        return self._require_remote_bridge().remote_access_save_config(payload)

    def remote_access_set_enabled(self, enabled: bool) -> dict[str, Any]:
        return self._require_remote_bridge().remote_access_set_enabled(enabled)

    def remote_access_save_lan_config(self, payload: dict[str, Any]) -> dict[str, Any]:
        return self._require_remote_bridge().remote_access_save_lan_config(payload)

    def remote_access_set_lan_enabled(self, enabled: bool) -> dict[str, Any]:
        return self._require_remote_bridge().remote_access_set_lan_enabled(enabled)

    def remote_access_approve_pairing(self, request_id: str) -> dict[str, Any]:
        return self._require_remote_bridge().remote_access_approve_pairing(request_id)

    def remote_access_reject_pairing(self, request_id: str) -> dict[str, Any]:
        return self._require_remote_bridge().remote_access_reject_pairing(request_id)

    def remote_access_revoke_grant(self, grant_id: str) -> dict[str, Any]:
        return self._require_remote_bridge().remote_access_revoke_grant(grant_id)

    def remote_access_add_gateway(self, payload: dict[str, Any]) -> dict[str, Any]:
        return self._require_remote_bridge().remote_access_add_gateway(payload)

    def remote_access_update_gateway(self, payload: dict[str, Any]) -> dict[str, Any]:
        return self._require_remote_bridge().remote_access_update_gateway(payload)

    def remote_access_select_gateway(self, gateway_id: str) -> dict[str, Any]:
        return self._require_remote_bridge().remote_access_select_gateway(gateway_id)

    def remote_access_delete_gateway(self, gateway_id: str) -> dict[str, Any]:
        return self._require_remote_bridge().remote_access_delete_gateway(gateway_id)

    def _require_remote_bridge(self) -> DesktopRemoteAccessBridge:
        if self._remote_bridge is None:
            raise RuntimeError("Remote access bridge is unavailable")
        return self._remote_bridge

    def app_update_get_state(self) -> dict[str, Any]:
        return self._require_update_manager().get_state()

    def app_update_check(self, manual: bool = True) -> dict[str, Any]:
        return self._require_update_manager().check_for_update(bool(manual))

    def app_update_download(self) -> dict[str, Any]:
        return self._require_update_manager().download_update()

    def app_update_cancel(self) -> dict[str, Any]:
        return self._require_update_manager().cancel_download()

    def app_update_install(self) -> dict[str, Any]:
        return self._require_update_manager().install_update()

    def app_update_open_download(self) -> dict[str, Any]:
        return self._require_update_manager().open_download_location()

    def _require_update_manager(self) -> DesktopUpdateManager:
        if self._update_manager is None:
            raise RuntimeError("Desktop update manager is unavailable")
        return self._update_manager


def _active_exit_session_ids(app: FastAPI | None) -> list[str]:
    state = getattr(app, "state", None)
    database = getattr(state, "database", None)
    router = getattr(state, "runtime_router", None)
    bound_ids = (
        DesktopActiveSessionReader(create_repository_scope(database)).active_session_ids()
        if database is not None
        else []
    )
    managed_ids = router.active_managed_session_ids() if router is not None else []
    return list(dict.fromkeys([*bound_ids, *managed_ids]))


def _desktop_exit_session_service(app: FastAPI | None) -> DesktopExitSessionService:
    state = getattr(app, "state", None)
    database = getattr(state, "database", None)
    dependencies = getattr(state, "http_dependencies", None)
    guard = getattr(dependencies, "guard", None)
    driver = getattr(dependencies, "session_driver", None)
    if database is None or guard is None or driver is None:
        raise RuntimeError("Desktop exit session service is unavailable")
    router = getattr(state, "runtime_router", None)
    config = getattr(state, "config", None)
    checkpoint_seconds = (
        config.dispatch.observation_checkpoint_seconds if config is not None else 30
    )
    scope = create_repository_scope(database)
    return DesktopExitSessionService(
        DesktopActiveSessionReader(scope),
        scope,
        guard,
        driver,
        logger,
        getattr(router, "active_managed_session_ids", None),
        observation_checkpoint=timedelta(seconds=checkpoint_seconds),
    )


def _enable_windows_context_menu(window: Any) -> None:
    if window.gui.renderer != "edgechromium":
        return
    webview_control = window.native.webview
    core = webview_control.CoreWebView2
    if core is not None:
        core.Settings.AreDefaultContextMenusEnabled = True
        return

    def on_initialized(sender: Any, args: Any) -> None:
        if args.IsSuccess:
            sender.CoreWebView2.Settings.AreDefaultContextMenusEnabled = True

    webview_control.CoreWebView2InitializationCompleted += on_initialized


def run_desktop(
    *,
    on_confirmed_close: Callable[[], None] | None = None,
    settings: Settings | None = None,
    resources: Path | None = None,
    user_root: Path | None = None,
    webview_api: Any | None = None,
    app_factory: AppFactory = build_app,
) -> None:
    active_user_root = (user_root or user_data_root()).resolve()
    active_resources = (resources or resource_root()).resolve()
    configure_logging(active_user_root)
    if sys.platform == "darwin" and getattr(sys, "frozen", False):
        hydrate_macos_shell_environment()
    configured = settings or load_app_settings(
        user_root=active_user_root,
        resources=active_resources,
    )
    static_directory = configured.static.directory
    if not (static_directory / "index.html").is_file():
        raise FileNotFoundError(f"Built web app not found: {static_directory / 'index.html'}")

    if webview_api is None:
        try:
            webview_api = importlib.import_module("webview")
        except ImportError as exc:
            raise RuntimeError("Install the desktop extra to run the WebView application") from exc

    storage_path = active_user_root / "webview"
    storage_path.mkdir(parents=True, exist_ok=True)
    state_root = (
        active_user_root
        if user_root is not None or configured.profile != "dev"
        else configured.data.directory.resolve()
    )
    preferences = create_preferences_service(configured, user_root=state_root)
    logger.info("Starting the desktop application")
    started_at = datetime.now(UTC)
    run_id = uuid4().hex
    with (
        DesktopInstanceLock(active_user_root),
        LocalApiServer(
            configured,
            static_directory,
            app_factory=app_factory,
            preferences_service=preferences,
            remote_user_root=state_root,
        ) as api_server,
    ):
        write_runtime_endpoint(active_user_root, api_server.url)
        reveal_timer: threading.Timer | None = None
        raw_loop = getattr(api_server, "loop", None)
        active_loop = raw_loop if isinstance(raw_loop, asyncio.AbstractEventLoop) else None
        remote_runtime = create_desktop_remote_access(
            app=api_server.app,
            loop=active_loop,
            user_root=state_root,
            settings=configured,
            preferences_store=(
                preferences.store if isinstance(preferences.store, FilePreferencesStore) else None
            ),
        )
        set_loop_shutdown = getattr(api_server, "set_on_loop_shutdown", None)
        if callable(set_loop_shutdown):
            set_loop_shutdown(remote_runtime.close_async)

        update_manager = DesktopUpdateManager(user_root=active_user_root)
        update_manager.cleanup_stale_downloads()
        try:
            app = api_server.app

            def notify_offline(language: ResolvedLanguage) -> None:
                database = getattr(getattr(app, "state", None), "database", None)
                if database is not None:
                    try:
                        _publish_exit_notifications(
                            database,
                            started_at,
                            run_id,
                            native_message(language, "offline"),
                            exit_bridge._is_close_confirmed,
                            timeout_seconds=configured.desktop.exit_notification_timeout_seconds,
                        )
                    except Exception:
                        logger.exception("Unable to finish desktop exit notifications")

            def handle_confirmed_close() -> None:
                update_manager.close()
                remote_runtime.close()
                if on_confirmed_close is not None:
                    on_confirmed_close()

            exit_bridge = DesktopExitBridge(
                app,
                lambda: _desktop_language(preferences, configured),
                notify_offline,
                handle_confirmed_close,
            )
            update_manager.set_exit_trigger(lambda: exit_bridge.confirm_exit(close_sessions=False))
            path_bridge = DesktopPathBridge(webview_api)
            window_bridge = DesktopWindowBridge(
                exit_bridge,
                path_bridge,
                remote_runtime.bridge,
                update_manager,
            )
            window = webview_api.create_window(
                title="Conflua",
                url=f"{api_server.url}/static/",
                width=1200,
                height=800,
                min_size=(900, 600),
                resizable=True,
                hidden=True,
                background_color=_initial_background_color(preferences, configured),
                text_select=True,
                js_api=window_bridge,
            )
            if window is None:
                raise RuntimeError("PyWebView did not create the desktop window")
            exit_bridge._window = window
            path_bridge._window = window
            update_manager.attach_window(window)
            remote_runtime.attach_window(window)
            remote_runtime.start()
            if getattr(sys, "frozen", False):
                start_plugin_sync(
                    preferences,
                    active_resources,
                    active_user_root,
                    host_timeout=configured.plugin_sync.host_timeout_seconds,
                    command_timeout=configured.plugin_sync.command_timeout_seconds,
                )

            window_revealed = False
            reveal_lock = threading.Lock()

            def reveal_window() -> None:
                nonlocal window_revealed
                with reveal_lock:
                    if window_revealed:
                        return
                    window_revealed = True
                if reveal_timer is not None:
                    reveal_timer.cancel()
                try:
                    window.show()
                    with suppress(Exception):
                        window.evaluate_js(
                            "if (document.activeElement instanceof HTMLElement && "
                            "document.activeElement.classList.contains('app-brand')) "
                            "document.activeElement.blur();"
                        )
                except Exception:
                    logger.exception("Unable to show the desktop window")

            def on_loaded() -> None:
                exit_bridge._on_loaded()
                reveal_window()

            reveal_timer = threading.Timer(
                configured.desktop.window_reveal_timeout_seconds, reveal_window
            )
            reveal_timer.daemon = True
            window.events.loaded += on_loaded
            if sys.platform == "win32":
                window.events.before_show += _enable_windows_context_menu
            reveal_timer.start()
            window.events.closing += exit_bridge._on_closing
            is_macos = sys.platform == "darwin"
            webview_api.start(
                gui="cocoa" if is_macos else "edgechromium",
                debug=False,
                private_mode=False,
                storage_path=str(storage_path),
                icon=str(
                    active_resources / "assets" / ("conflua.png" if is_macos else "conflua.ico")
                ),
            )
        finally:
            if reveal_timer is not None:
                reveal_timer.cancel()
            update_manager.close()
            remote_runtime.close()
            clear_runtime_endpoint(active_user_root)
    logger.info("Desktop window closed")


def _initial_background_color(preferences: PreferencesService, settings: Settings) -> str:
    try:
        theme = preferences.get().theme
    except Exception:
        logger.warning("Unable to read the initial desktop theme", exc_info=True)
        theme = settings.preferences.theme
    if theme == "dark":
        return _DARK_BACKGROUND
    return _LIGHT_BACKGROUND


def _desktop_language(preferences: PreferencesService, settings: Settings) -> ResolvedLanguage:
    try:
        return preferences.get().resolved_language
    except Exception:
        logger.warning("Unable to read the current desktop language", exc_info=True)
        return _configured_language(settings)


def _configured_language(settings: Settings) -> ResolvedLanguage:
    configured = settings.preferences.language
    if configured == "system":
        return detect_system_language()
    return configured


def _publish_exit_notifications(
    database: Database,
    started_at: datetime,
    run_id: str,
    content: str,
    stop_requested: Callable[[], bool] | None = None,
    *,
    timeout_seconds: float = EXIT_NOTIFICATION_SUBMISSION_TIMEOUT_SECONDS,
) -> None:
    scope = create_repository_scope(database)
    service = DesktopExitNotificationService(
        DesktopExitNotificationReader(scope),
        MessageService(scope),
        logger,
    )
    notifications = service.publish(started_at=started_at, run_id=run_id, content=content)
    remaining = list(notifications)
    queries = RoomReader(scope)
    deadline = time.monotonic() + timeout_seconds
    while remaining:
        for item in remaining[:]:
            try:
                saved = queries.for_channel(item.channel_id).message(item.room_id, item.message.id)
            except Exception:
                logger.exception(
                    "Unable to observe desktop exit notification room=%s message=%s",
                    item.room_id,
                    item.message.id,
                )
                remaining.remove(item)
                continue
            if all(delivery.status != "pending" for delivery in saved.deliveries):
                remaining.remove(item)
        if not remaining:
            return
        if (stop_requested is not None and stop_requested()) or time.monotonic() >= deadline:
            logger.warning(
                "Discarding unclaimed desktop exit notifications: %s",
                [(item.room_id, item.message.id) for item in remaining],
            )
            try:
                service.discard_pending(remaining)
            except Exception:
                logger.exception("Unable to discard unclaimed desktop exit notifications")
            return
        time.sleep(0.05)


def _startup_language(active_user_root: Path) -> ResolvedLanguage:
    try:
        settings = load_app_settings(user_root=active_user_root)
        return (
            create_preferences_service(settings, user_root=active_user_root).get().resolved_language
        )
    except Exception:
        logger.warning("Unable to read preferences for the startup error", exc_info=True)
        return detect_system_language()


def _format_startup_notice(exc: Exception, language: ResolvedLanguage) -> tuple[str, bool]:
    if isinstance(exc, DesktopInstanceAlreadyRunningError):
        if exc.url:
            return native_message(language, "alreadyRunning").format(url=f"{exc.url}/static/"), True
        return native_message(language, "alreadyRunningNoUrl"), True
    if isinstance(exc, PortBindError):
        detail = native_message(language, "portBindFailed").format(port=exc.port, detail=exc.detail)
    else:
        detail = str(exc)
    return f"{native_message(language, 'startupFailed')}\n\n{detail}", False


def _show_startup_error(
    message: str,
    language: ResolvedLanguage,
    *,
    active_user_root: Path | None = None,
    include_header: bool = True,
    is_info: bool = False,
) -> None:
    log_path = (active_user_root or user_data_root()) / "logs" / "conflua.log"
    body = (
        f"{native_message(language, 'startupFailed')}\n\n{message}" if include_header else message
    )
    text = f"{body}\n\n{native_message(language, 'logFile')}: {log_path}"
    if sys.stderr is not None:
        print(text, file=sys.stderr)
        if not getattr(sys, "frozen", False):
            return
    if sys.platform == "win32":
        import ctypes

        windll = getattr(ctypes, "windll", None)
        if windll is not None:
            windll.user32.MessageBoxW(None, text, "Conflua", 0x40 if is_info else 0x10)
    elif sys.platform == "darwin":
        try:
            appkit = importlib.import_module("AppKit")
            app = appkit.NSApplication.sharedApplication()
            app.setActivationPolicy_(0)
            app.activateIgnoringOtherApps_(True)
            alert = appkit.NSAlert.alloc().init()
            alert.setMessageText_("Conflua")
            alert.setInformativeText_(text)
            alert.runModal()
        except Exception:
            logger.exception("Unable to display the desktop startup error")


def main() -> None:
    active_user_root = user_data_root()
    try:
        run_desktop()
    except Exception as exc:
        if isinstance(exc, DesktopInstanceAlreadyRunningError):
            logger.info("%s", exc)
        else:
            logger.exception("Desktop application startup failed")
        language = _startup_language(active_user_root)
        notice, is_info = _format_startup_notice(exc, language)
        _show_startup_error(
            notice,
            language,
            active_user_root=active_user_root,
            include_header=False,
            is_info=is_info,
        )
        raise SystemExit(1) from None
