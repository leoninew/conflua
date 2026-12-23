from __future__ import annotations

import logging
import threading
from collections.abc import Callable
from pathlib import Path
from typing import Any

from fastapi import FastAPI

from conflua.application.dto.preferences import ResolvedLanguage
from conflua.bootstrap.desktop.host.exit_flow import (
    _active_exit_session_ids,
    _desktop_exit_session_service,
    _publish_exit_notifications,
    _serialize_exit_failures,
)
from conflua.bootstrap.desktop.host.lifecycle import (
    notify_desktop_offline,
    prepare_desktop_host,
    register_runtime_host,
)
from conflua.bootstrap.desktop.host.messages import native_message
from conflua.bootstrap.desktop.host.runtime import (
    DesktopInstanceAlreadyRunningError,
    DesktopInstanceLock,
    clear_runtime_endpoint,
    request_existing_instance_activation,
)
from conflua.bootstrap.desktop.host.server import (
    AppFactory,
    LocalApiServer,
    _create_remote_runtime,
)
from conflua.bootstrap.desktop.host.shell_actions import DesktopWorkspaceActionService
from conflua.bootstrap.desktop.host.startup import (
    _desktop_language,
    _format_startup_notice,
    _initial_background_color,
    _startup_language,
)
from conflua.bootstrap.desktop.host.tray import DesktopTrayController
from conflua.bootstrap.desktop.host.update import DesktopUpdateManager
from conflua.bootstrap.desktop.host.window_state import DesktopWindowStateStore
from conflua.bootstrap.desktop.pywebview.launch import (
    _prepare_desktop_launch,
    _show_startup_error,
    _start_webview,
)
from conflua.bootstrap.desktop.pywebview.tray import create_desktop_tray
from conflua.bootstrap.desktop.pywebview.window import (
    _exit_confirmation_script,
    _mount_desktop_window,
    activate_desktop_window,
)
from conflua.bootstrap.http import build_app
from conflua.bootstrap.logging import configure_logging
from conflua.bootstrap.paths import user_data_root
from conflua.bootstrap.plugin_sync import start_plugin_sync, sync_host_plugin_async
from conflua.bootstrap.preferences import create_preferences_service
from conflua.bootstrap.settings import Settings
from conflua.bootstrap.shell_env import hydrate_macos_shell_environment

logger = logging.getLogger("conflua.desktop")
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

    def confirm_exit(self, close_sessions: bool = False) -> dict[str, Any]:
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
            args=(active_count if page_loaded else None,),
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
                args=(active_count if page_loaded else None,),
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

    def _request_exit_confirmation(self, active_count: int | None) -> None:
        if active_count is not None:
            try:
                if self._window.evaluate_js(_exit_confirmation_script(active_count)) is True:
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
    raw_webview_api = webview_api
    context = prepare_desktop_host(
        settings=settings,
        resources=resources,
        user_root=user_root,
        app_factory=app_factory,
        configure_logging_fn=configure_logging,
        hydrate_env_fn=hydrate_macos_shell_environment,
        preferences_factory=create_preferences_service,
        default_app_factory=build_app,
        sync_host_plugin_fn=sync_host_plugin_async,
    )
    active_user_root = context.active_user_root
    active_resources = context.active_resources
    configured = context.configured
    static_directory = context.static_directory
    storage_path = context.storage_path
    state_root = context.state_root
    preferences = context.preferences
    active_app_factory = context.active_app_factory
    _, _, _, _, webview_api = _prepare_desktop_launch(
        active_user_root=active_user_root,
        active_resources=active_resources,
        user_root=user_root,
        settings=configured,
        webview_api=webview_api,
    )

    logger.info("Starting the desktop application")
    window_state_store = context.window_state_store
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
                notify_desktop_offline(
                    app,
                    context,
                    language,
                    stop_requested=exit_bridge._is_close_confirmed
                    if exit_bridge is not None
                    else None,
                    publish_fn=_publish_exit_notifications,
                )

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
            register_runtime_host(
                app,
                context,
                api_server.url,
                on_activate=lambda: activate_desktop_window(mounted_window, logger),
                plugin_sync_fn=start_plugin_sync,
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
