from __future__ import annotations

import logging
import secrets
import socket
import sys
import threading
import time
from collections.abc import Callable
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
from conflua.application.rooms.queries import RoomReader
from conflua.bootstrap.desktop_bridge import (
    DesktopPathBridge,
    DesktopWindowBridge,
    _enable_windows_context_menu,
    _exit_confirmation_script,
    _mount_desktop_window,
    _serialize_exit_failures,
    activate_desktop_window,
    resolve_initial_directory,
)
from conflua.bootstrap.desktop_messages import native_message
from conflua.bootstrap.desktop_runtime import (
    DesktopInstanceAlreadyRunningError,
    DesktopInstanceLock,
    clear_runtime_endpoint,
    request_existing_instance_activation,
    write_runtime_endpoint,
)
from conflua.bootstrap.desktop_server import (
    PORT_FALLBACK_SPAN,
    STARTUP_TIMEOUT_SECONDS,
    AppFactory,
    DesktopAppServices,
    LocalApiServer,
    PortBindError,
    _bind_local_listener,
    _create_remote_runtime,
    _is_port_in_use,
    mount_desktop_activation_route,
)
from conflua.bootstrap.desktop_shell_actions import DesktopWorkspaceActionService
from conflua.bootstrap.desktop_startup import (
    _configured_language,
    _desktop_language,
    _format_startup_notice,
    _initial_background_color,
    _is_frozen,
    _prepare_desktop_launch,
    _show_startup_error,
    _start_webview,
    _startup_language,
)
from conflua.bootstrap.desktop_tray import DesktopTrayController, create_desktop_tray
from conflua.bootstrap.desktop_update import DesktopUpdateManager
from conflua.bootstrap.desktop_window_state import DesktopWindowStateStore
from conflua.bootstrap.http import build_app
from conflua.bootstrap.logging import configure_logging
from conflua.bootstrap.paths import resource_root, user_data_root
from conflua.bootstrap.plugin_sync import start_plugin_sync, sync_host_plugin_async
from conflua.bootstrap.preferences import create_preferences_service
from conflua.bootstrap.settings import Settings
from conflua.bootstrap.shell_env import hydrate_macos_shell_environment
from conflua.domain.rooms.models import AgentRuntime
from conflua.infrastructure.persistence.dependencies import Database, create_repository_scope

logger = logging.getLogger("conflua.desktop")
EXIT_NOTIFICATION_SUBMISSION_TIMEOUT_SECONDS = 5
EXIT_BRIDGE_REPLY_GRACE_SECONDS = 0.1
WINDOW_REVEAL_TIMEOUT_SECONDS = 3.0


class DesktopExitBridge:
    def __init__(
        self,
        app: FastAPI | None,
        language: Callable[[], ResolvedLanguage],
        notify_offline: Callable[[ResolvedLanguage], None],
        on_confirmed_close: Callable[[], None] | None,
        *,
        window_state_store: DesktopWindowStateStore | None = None,
        tray_controller: DesktopTrayController | None = None,
        flush_window_geometry: Callable[[], None] | None = None,
        on_show_window: Callable[[], None] | None = None,
    ) -> None:
        self._app = app
        self._language = language
        self._notify_offline = notify_offline
        self._on_confirmed_close = on_confirmed_close
        self._window_state_store = window_state_store
        self._tray_controller = tray_controller
        self._flush_window_geometry = flush_window_geometry
        self._on_show_window = on_show_window
        self._window: Any = None
        self._lock = threading.Lock()
        self._page_loaded = False
        self._close_confirmed = False
        self._exit_in_progress = False
        self._exit_dialog_open = False

    def confirm_exit(
        self, close_sessions: bool = False, remember_exit: bool = False
    ) -> dict[str, Any]:
        if remember_exit and self._window_state_store is not None:
            try:
                self._window_state_store.set_close_behavior("exit")
            except Exception:
                logger.warning("Unable to persist exit close behavior", exc_info=True)
        if self._begin_exit():
            try:
                if close_sessions:
                    failures = _desktop_exit_session_service(self._app).close_active_sessions()
                    if not self._is_close_confirmed() and failures:
                        return {"status": "partial", "failures": _serialize_exit_failures(failures)}
                else:
                    self._notify_offline(self._language())
                if not self._is_close_confirmed():
                    self._finish_exit(destroy=True)
            finally:
                with self._lock:
                    self._exit_in_progress = False
        return {"status": "closing", "failures": []}

    def minimize_to_tray(self, remember: bool = False) -> dict[str, str]:
        if (
            self._tray_controller is None
            or not self._tray_controller.available
            or self._window is None
        ):
            return {"status": "unsupported"}
        with self._lock:
            if self._close_confirmed or self._exit_in_progress:
                return {"status": "unsupported"}
            self._exit_dialog_open = False
        if remember and self._window_state_store is not None:
            try:
                self._window_state_store.set_close_behavior("minimize_to_tray")
            except Exception:
                logger.warning("Unable to persist minimize_to_tray close behavior", exc_info=True)
        self._flush_geometry_safely()
        try:
            self._window.hide()
        except Exception:
            logger.exception("Unable to hide desktop window to tray")
            return {"status": "unsupported"}
        return {"status": "minimized"}

    def request_quit(self) -> None:
        with self._lock:
            if self._close_confirmed:
                return
            if self._exit_in_progress or self._exit_dialog_open:
                self._show_window_safely()
                return
            self._exit_dialog_open = True
            page_loaded = self._page_loaded
        active_count = self._safe_active_session_count()
        if active_count == 0:
            self._finish_exit(destroy=True)
            return
        self._show_window_safely()
        threading.Thread(
            target=self._request_exit_confirmation,
            args=(active_count if page_loaded else None, False),
            name="conflua-desktop-exit",
            daemon=True,
        ).start()

    def force_exit(self) -> dict[str, Any]:
        self._finish_exit(destroy=True)
        return {"status": "closing", "failures": []}

    def cancel_exit(self) -> dict[str, str]:
        with self._lock:
            if not self._exit_in_progress:
                self._exit_dialog_open = False
        return {"status": "cancelled"}

    def _flush_geometry_safely(self) -> None:
        if self._flush_window_geometry is None:
            return
        try:
            self._flush_window_geometry()
        except Exception:
            logger.warning("Unable to flush desktop window geometry", exc_info=True)

    def _show_window_safely(self) -> None:
        if self._on_show_window is None:
            return
        try:
            self._on_show_window()
        except Exception:
            logger.warning("Unable to show desktop window", exc_info=True)

    def _safe_active_session_count(self) -> int | None:
        try:
            return len(_active_exit_session_ids(self._app))
        except Exception:
            logger.exception("Unable to check active sessions for desktop exit")
            return None

    def _read_close_behavior(self) -> str:
        if self._window_state_store is None:
            return "ask"
        try:
            return self._window_state_store.load().close_behavior
        except Exception:
            logger.warning("Unable to read close behavior; defaulting to ask", exc_info=True)
            return "ask"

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
        tray_available = bool(self._tray_controller is not None and self._tray_controller.available)
        if tray_available:
            close_behavior = self._read_close_behavior()
            if close_behavior == "minimize_to_tray":
                with self._lock:
                    if self._close_confirmed:
                        return True
                    if self._exit_in_progress or self._exit_dialog_open:
                        return False
                self._flush_geometry_safely()
                try:
                    self._window.hide()
                    return False
                except Exception:
                    logger.exception(
                        "Unable to hide desktop window to tray; falling back to exit confirmation"
                    )

        with self._lock:
            if self._close_confirmed:
                return True
            if self._exit_in_progress or self._exit_dialog_open:
                return False
            self._exit_dialog_open = True
            page_loaded = self._page_loaded

        active_count = self._safe_active_session_count()
        if tray_available and self._read_close_behavior() == "ask":
            threading.Thread(
                target=self._request_exit_confirmation,
                args=(active_count if page_loaded else None, True),
                name="conflua-desktop-exit",
                daemon=True,
            ).start()
            return False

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

    def _request_exit_confirmation(
        self, active_count: int | None, can_minimize_to_tray: bool = False
    ) -> None:
        if active_count is not None:
            try:
                script = (
                    _exit_confirmation_script(active_count, can_minimize_to_tray=True)
                    if can_minimize_to_tray
                    else _exit_confirmation_script(active_count)
                )
                if self._window.evaluate_js(script) is True:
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


def _active_exit_session_ids(app: FastAPI | None) -> list[str]:
    services = DesktopAppServices.from_app(app)
    bound_ids = (
        DesktopActiveSessionReader(create_repository_scope(services.database)).active_session_ids()
        if services.database is not None
        else []
    )
    managed_ids = (
        services.runtime_router.active_managed_session_ids() if services.runtime_router else []
    )
    return list(dict.fromkeys([*bound_ids, *managed_ids]))


def _desktop_exit_session_service(app: FastAPI | None) -> DesktopExitSessionService:
    services = DesktopAppServices.from_app(app)
    dependencies = services.http_dependencies
    if (
        services.database is None
        or dependencies is None
        or dependencies.guard is None
        or dependencies.session_driver is None
    ):
        raise RuntimeError("Desktop exit session service is unavailable")
    scope = create_repository_scope(services.database)
    managed_ids = (
        services.runtime_router.active_managed_session_ids
        if services.runtime_router is not None
        else None
    )
    return DesktopExitSessionService(
        DesktopActiveSessionReader(scope),
        scope,
        dependencies.guard,
        dependencies.session_driver,
        logger,
        managed_ids,
        observation_checkpoint=timedelta(seconds=services.observation_checkpoint_seconds),
    )


def run_desktop(
    *,
    on_confirmed_close: Callable[[], None] | None = None,
    settings: Settings | None = None,
    resources: Path | None = None,
    user_root: Path | None = None,
    webview_api: Any | None = None,
    app_factory: AppFactory = build_app,
    tray_controller: DesktopTrayController | None = None,
) -> None:
    active_user_root = (user_root or user_data_root()).resolve()
    active_resources = (resources or resource_root()).resolve()
    raw_webview_api = webview_api
    configure_logging(active_user_root)
    if sys.platform == "darwin" and _is_frozen():
        hydrate_macos_shell_environment()
    configured, static_directory, storage_path, state_root, webview_api = _prepare_desktop_launch(
        active_user_root=active_user_root,
        active_resources=active_resources,
        user_root=user_root,
        settings=settings,
        webview_api=webview_api,
    )
    preferences = create_preferences_service(configured, user_root=state_root)
    active_app_factory: AppFactory = app_factory
    if _is_frozen() and app_factory is build_app:

        def _on_agent_install_succeeded(runtime: AgentRuntime) -> bool:
            return sync_host_plugin_async(
                runtime,
                preferences,
                active_resources,
                active_user_root,
                host_timeout=configured.plugin_sync.host_timeout_seconds,
                command_timeout=configured.plugin_sync.command_timeout_seconds,
            )

        def _frozen_app_factory(**kwargs: Any) -> FastAPI:
            return build_app(
                **kwargs,
                on_agent_install_succeeded=_on_agent_install_succeeded,
            )

        active_app_factory = _frozen_app_factory

    logger.info("Starting the desktop application")
    started_at, run_id = datetime.now(UTC), uuid4().hex
    activation_token = secrets.token_hex(24)
    window_state_store = DesktopWindowStateStore(active_user_root)
    with (
        DesktopInstanceLock(active_user_root),
        LocalApiServer(
            configured,
            static_directory,
            app_factory=active_app_factory,
            preferences_service=preferences,
            remote_user_root=state_root,
        ) as api_server,
    ):
        reveal_timer: threading.Timer | None = None
        mounted_window: Any = None

        def _noop_flush() -> None:
            return None

        flush_window_geometry: Callable[[], None] = _noop_flush
        remote_runtime = _create_remote_runtime(
            api_server, state_root=state_root, settings=configured, preferences=preferences
        )
        update_manager = DesktopUpdateManager(user_root=active_user_root)
        update_manager.cleanup_stale_downloads()
        exit_bridge: DesktopExitBridge | None = None
        active_tray = tray_controller or create_desktop_tray(
            resources=active_resources,
            language=lambda: _desktop_language(preferences, configured),
            on_show=lambda: activate_desktop_window(mounted_window, logger),
            on_quit=lambda: exit_bridge.request_quit() if exit_bridge is not None else None,
            webview_api=raw_webview_api,
        )
        try:
            app = api_server.app
            workspace_actions = DesktopWorkspaceActionService(
                app if isinstance(app, FastAPI) else None
            )

            def notify_offline(language: ResolvedLanguage) -> None:
                database = DesktopAppServices.from_app(app).database
                if database is None:
                    return
                try:
                    _publish_exit_notifications(
                        database,
                        started_at,
                        run_id,
                        native_message(language, "offline"),
                        exit_bridge._is_close_confirmed if exit_bridge is not None else None,
                        timeout_seconds=configured.desktop.exit_notification_timeout_seconds,
                    )
                except Exception:
                    logger.exception("Unable to finish desktop exit notifications")

            def handle_confirmed_close() -> None:
                flush_window_geometry()
                active_tray.stop()
                update_manager.close()
                remote_runtime.close()
                if on_confirmed_close is not None:
                    on_confirmed_close()

            def on_window_mounted(window: Any, flush_cb: Callable[[], None]) -> None:
                nonlocal mounted_window, flush_window_geometry
                mounted_window = window
                flush_window_geometry = flush_cb
                assert exit_bridge is not None
                exit_bridge._flush_window_geometry = flush_cb

            exit_bridge = DesktopExitBridge(
                app,
                lambda: _desktop_language(preferences, configured),
                notify_offline,
                handle_confirmed_close,
                window_state_store=window_state_store,
                tray_controller=active_tray,
                on_show_window=lambda: activate_desktop_window(mounted_window, logger),
            )
            reveal_timer = _mount_desktop_window(
                webview_api,
                url=api_server.url,
                background_color=_initial_background_color(preferences, configured),
                exit_bridge=exit_bridge,
                update_manager=update_manager,
                remote_runtime=remote_runtime,
                reveal_timeout=configured.desktop.window_reveal_timeout_seconds,
                threading_module=threading,
                log=logger,
                window_state_store=window_state_store,
                workspace_actions=workspace_actions,
                tray_controller=active_tray,
                on_window_mounted=on_window_mounted,
            )
            if isinstance(app, FastAPI):
                mount_desktop_activation_route(
                    app,
                    activation_token=activation_token,
                    on_activate=lambda: activate_desktop_window(mounted_window, logger),
                )
            write_runtime_endpoint(
                active_user_root,
                api_server.url,
                activation_token=activation_token,
            )
            if _is_frozen():
                start_plugin_sync(
                    preferences,
                    active_resources,
                    active_user_root,
                    host_timeout=configured.plugin_sync.host_timeout_seconds,
                    command_timeout=configured.plugin_sync.command_timeout_seconds,
                )
            _start_webview(webview_api, storage_path=storage_path, resources=active_resources)
        finally:
            if reveal_timer is not None:
                reveal_timer.cancel()
            flush_window_geometry()
            active_tray.stop()
            update_manager.close()
            remote_runtime.close()
            clear_runtime_endpoint(active_user_root)
    logger.info("Desktop window closed")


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
        DesktopExitNotificationReader(scope), MessageService(scope), logger
    )
    remaining = list(service.publish(started_at=started_at, run_id=run_id, content=content))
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


def main() -> None:
    active_user_root = user_data_root()
    try:
        run_desktop()
    except Exception as exc:
        if isinstance(exc, DesktopInstanceAlreadyRunningError):
            if request_existing_instance_activation(active_user_root):
                logger.info("Activated existing Conflua desktop window")
                return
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


__all__ = [
    "AppFactory",
    "DesktopAppServices",
    "DesktopExitBridge",
    "DesktopPathBridge",
    "DesktopWindowBridge",
    "EXIT_BRIDGE_REPLY_GRACE_SECONDS",
    "EXIT_NOTIFICATION_SUBMISSION_TIMEOUT_SECONDS",
    "LocalApiServer",
    "PORT_FALLBACK_SPAN",
    "PortBindError",
    "STARTUP_TIMEOUT_SECONDS",
    "WINDOW_REVEAL_TIMEOUT_SECONDS",
    "_bind_local_listener",
    "_configured_language",
    "_desktop_language",
    "_enable_windows_context_menu",
    "_format_startup_notice",
    "_initial_background_color",
    "_is_frozen",
    "_is_port_in_use",
    "_show_startup_error",
    "_startup_language",
    "main",
    "resolve_initial_directory",
    "run_desktop",
    "socket",
    "uvicorn",
]
