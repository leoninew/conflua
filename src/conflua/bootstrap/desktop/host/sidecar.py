from __future__ import annotations

import json
import logging
import os
import sys
import threading
from collections.abc import Callable, Mapping
from contextlib import suppress
from pathlib import Path
from typing import Any, TextIO, cast

from fastapi import FastAPI

from conflua.application.dto.preferences import ResolvedLanguage
from conflua.bootstrap.desktop.host.desktop_api import (
    DesktopShellService,
    UpdaterMode,
    mount_local_desktop_routes,
)
from conflua.bootstrap.desktop.host.events import SseDesktopEventBus
from conflua.bootstrap.desktop.host.lifecycle import (
    DesktopHostContext,
    cleanup_runtime_endpoint,
    notify_desktop_offline,
    prepare_desktop_host,
    register_runtime_host,
)
from conflua.bootstrap.desktop.host.messages import shell_messages
from conflua.bootstrap.desktop.host.runtime import (
    DesktopInstanceAlreadyRunningError,
    DesktopInstanceLock,
    is_process_alive,
    request_existing_instance_activation,
)
from conflua.bootstrap.desktop.host.server import (
    AppFactory,
    LocalApiServer,
    PortBindError,
    _create_remote_runtime,
)
from conflua.bootstrap.desktop.host.shell_actions import DesktopWorkspaceActionService
from conflua.bootstrap.desktop.host.startup import (
    _desktop_language,
    _format_startup_notice,
    _initial_background_color,
    _startup_language,
)
from conflua.bootstrap.desktop.host.tray import _resolve_tray_icon_path
from conflua.bootstrap.desktop.host.update import DesktopUpdateManager
from conflua.bootstrap.desktop.host.window_state import (
    MIN_WINDOW_HEIGHT,
    MIN_WINDOW_WIDTH,
)
from conflua.bootstrap.http import build_app
from conflua.bootstrap.logging import configure_console_encoding, configure_logging
from conflua.bootstrap.paths import user_data_root
from conflua.bootstrap.settings import Settings
from conflua.interfaces.http.local_remote_access import router as local_remote_access_router

logger = logging.getLogger("conflua.desktop")

EXIT_OK = 0
EXIT_ERROR = 1
EXIT_ALREADY_RUNNING = 3
SUPPORTED_SHELLS: frozenset[str] = frozenset({"tauri"})
SUPPORTED_UPDATER_MODES: frozenset[str] = frozenset({"bridge", "tauri"})
WATCHDOG_INTERVAL_SECONDS = 1.0


def format_sidecar_event(event: str, payload: Mapping[str, Any] | None = None) -> str:
    """Serialize a D02 sidecar event as a single compact UTF-8 JSON line."""
    data: dict[str, Any] = {"event": event}
    if payload:
        data.update(payload)
    return json.dumps(data, ensure_ascii=False, separators=(",", ":")) + "\n"


class SidecarEventWriter:
    """Thread-safe JSON Lines writer emitting flushed UTF-8 events to stdout."""

    def __init__(self, stream: TextIO | None = None) -> None:
        self._stream = stream if stream is not None else sys.stdout
        self._lock = threading.Lock()

    def emit(self, event: str, payload: Mapping[str, Any] | None = None) -> None:
        line = format_sidecar_event(event, payload)
        with self._lock:
            stream = self._stream
            if stream is None:
                return
            with suppress(OSError, ValueError):
                stream.write(line)
                stream.flush()


def _configure_file_only_logging(active_user_root: Path) -> None:
    """Configure file logging without attaching stdout handlers that pollute JSON Lines."""
    real_stdout = sys.stdout
    sys.stdout = None
    try:
        configure_logging(active_user_root)
    finally:
        sys.stdout = real_stdout
    configure_console_encoding()


def build_ready_payload(context: DesktopHostContext, url: str) -> dict[str, Any]:
    """Build the D02 ``ready`` handshake payload."""
    state = context.window_state_store.load()
    language = _desktop_language(context.preferences, context.configured)
    return {
        "url": url,
        "activationToken": context.activation_token,
        "desktopToken": context.desktop_token,
        "userRoot": str(context.active_user_root),
        "webviewDataDir": str(context.storage_path),
        "backgroundColor": _initial_background_color(context.preferences, context.configured),
        "window": {
            "width": state.width,
            "height": state.height,
            "x": state.x,
            "y": state.y,
            "maximized": state.maximized,
            "minWidth": MIN_WINDOW_WIDTH,
            "minHeight": MIN_WINDOW_HEIGHT,
        },
        "closeBehavior": state.close_behavior,
        "language": language,
        "windowRevealTimeoutSeconds": context.configured.desktop.window_reveal_timeout_seconds,
        "messages": shell_messages(language),
    }


def build_error_payload(
    exc: Exception,
    language: ResolvedLanguage,
    *,
    active_user_root: Path,
    code: str | None = None,
) -> dict[str, Any]:
    """Build a localized D02 ``error`` handshake payload."""
    if code is None:
        if isinstance(exc, DesktopInstanceAlreadyRunningError):
            code = "already_running"
        elif isinstance(exc, PortBindError):
            code = "port_bind_failed"
        else:
            code = "startup_failed"
    notice, _is_info = _format_startup_notice(exc, language)
    return {
        "code": code,
        "message": notice,
        "logPath": str(active_user_root / "logs" / "conflua.log"),
    }


class SidecarController:
    """Coordinate idempotent shutdown across HTTP shutdown, parent watchdog, and stdin EOF."""

    def __init__(self, *, on_stop_requested: Callable[[], None] | None = None) -> None:
        self._lock = threading.Lock()
        self._stop_event = threading.Event()
        self._shutdown_requested = False
        self._shutdown_completed = False
        self._notify_offline = False
        self._on_stop_requested = on_stop_requested

    @property
    def stop_requested(self) -> bool:
        return self._stop_event.is_set()

    def request_shutdown(self, notify_offline: bool = False) -> None:
        with self._lock:
            if notify_offline:
                self._notify_offline = True
            already_requested = self._shutdown_requested
            self._shutdown_requested = True
        if not already_requested:
            self._stop_event.set()
            if self._on_stop_requested is not None:
                with suppress(Exception):
                    self._on_stop_requested()

    def wait(self, timeout: float | None = None) -> bool:
        return self._stop_event.wait(timeout=timeout)

    def finalize_once(
        self,
        *,
        notify_offline_fn: Callable[[], None],
        close_resources_fn: Callable[[], None],
        emit_stopped_fn: Callable[[], None],
    ) -> bool:
        with self._lock:
            if self._shutdown_completed:
                return False
            self._shutdown_completed = True
            should_notify = self._notify_offline
        try:
            if should_notify:
                with suppress(Exception):
                    notify_offline_fn()
        finally:
            try:
                close_resources_fn()
            finally:
                emit_stopped_fn()
        return True


def _start_parent_watchdog(
    parent_pid: int,
    controller: SidecarController,
    *,
    is_alive_fn: Callable[[int], bool] = is_process_alive,
    interval_seconds: float = WATCHDOG_INTERVAL_SECONDS,
) -> threading.Thread:
    def _watch() -> None:
        while not controller.stop_requested:
            if not is_alive_fn(parent_pid):
                logger.info("Parent process %s exited; shutting down sidecar host", parent_pid)
                controller.request_shutdown(notify_offline=False)
                return
            if controller.wait(timeout=interval_seconds):
                return

    thread = threading.Thread(target=_watch, name="conflua-parent-watchdog", daemon=True)
    thread.start()
    return thread


def _start_stdin_watcher(
    stdin: TextIO,
    controller: SidecarController,
) -> threading.Thread:
    def _watch_stdin() -> None:
        while not controller.stop_requested:
            try:
                chunk = stdin.readline()
            except (OSError, ValueError):
                logger.info("Sidecar stdin closed with error; shutting down")
                controller.request_shutdown(notify_offline=False)
                return
            if chunk == "":
                logger.info("Sidecar stdin reached EOF; shutting down")
                controller.request_shutdown(notify_offline=False)
                return

    thread = threading.Thread(target=_watch_stdin, name="conflua-stdin-watch", daemon=True)
    thread.start()
    return thread


def _is_path_within(candidate: Path, root: Path) -> bool:
    cand_norm = os.path.normcase(str(candidate.resolve()))
    root_norm = os.path.normcase(str(root.resolve()))
    try:
        return os.path.commonpath([cand_norm, root_norm]) == root_norm
    except ValueError:
        return False


def _resolve_frozen_install_root(executable: Path) -> Path:
    resolved = executable.resolve()
    for parent in resolved.parents:
        if parent.suffix.lower() == ".app":
            return parent
    return resolved.parent


def _detach_cwd_from_install_dir(
    user_root: Path,
    *,
    frozen: bool | None = None,
    executable: Path | None = None,
    cwd: Path | None = None,
) -> Path | None:
    """Move frozen desktop host CWD outside its install folder so child agents never lock it."""
    is_frozen = getattr(sys, "frozen", False) if frozen is None else frozen
    if not is_frozen:
        return None
    try:
        install_root = _resolve_frozen_install_root(executable or Path(sys.executable))
        current_cwd = (cwd or Path.cwd()).resolve()
    except OSError:
        return None
    if not _is_path_within(current_cwd, install_root):
        return None
    target = user_root.resolve()
    if _is_path_within(target, install_root):
        return None
    try:
        target.mkdir(parents=True, exist_ok=True)
        os.chdir(target)
        return target
    except OSError:
        logger.debug("Unable to detach desktop host CWD from install dir", exc_info=True)
        return None


def run_desktop_host(
    *,
    shell: str,
    parent_pid: int,
    updater_mode: str = "bridge",
    settings: Settings | None = None,
    resources: Path | None = None,
    user_root: Path | None = None,
    app_factory: AppFactory = build_app,
    stdout: TextIO | None = None,
    stdin: TextIO | None = None,
    is_alive_fn: Callable[[int], bool] = is_process_alive,
    watchdog_interval_seconds: float = WATCHDOG_INTERVAL_SECONDS,
    controller: SidecarController | None = None,
    configure_logging_fn: Callable[[Path], None] = _configure_file_only_logging,
    activation_requester: Callable[[Path], bool] = request_existing_instance_activation,
) -> int:
    """Run the windowless desktop host sidecar using the D02 JSON Lines protocol."""
    if shell not in SUPPORTED_SHELLS:
        raise ValueError(f"Unsupported desktop host shell: {shell!r}")
    if updater_mode not in SUPPORTED_UPDATER_MODES:
        raise ValueError(f"Unsupported desktop updater mode: {updater_mode!r}")
    if isinstance(parent_pid, bool) or parent_pid <= 0:
        raise ValueError(f"Invalid parent PID: {parent_pid!r}")

    writer = SidecarEventWriter(stdout)
    active_controller = controller or SidecarController()
    active_user_root = (user_root or user_data_root()).resolve()
    configure_logging_fn(active_user_root)
    _detach_cwd_from_install_dir(active_user_root)
    active_stdin = sys.stdin if stdin is None else stdin

    try:
        context = prepare_desktop_host(
            settings=settings,
            resources=resources,
            user_root=user_root,
            app_factory=app_factory,
            configure_logging_fn=lambda _root: None,
        )
        active_user_root = context.active_user_root
        logger.info(
            "Starting desktop host sidecar shell=%s parent_pid=%s updater_mode=%s",
            shell,
            parent_pid,
            updater_mode,
        )

        event_bus = SseDesktopEventBus()
        with DesktopInstanceLock(active_user_root):
            api_server = LocalApiServer(
                context.configured,
                context.static_directory,
                app_factory=context.active_app_factory,
                preferences_service=context.preferences,
                remote_user_root=context.state_root,
            )
            remote_runtime = None
            update_manager: DesktopUpdateManager | None = None
            if updater_mode == "bridge":
                update_manager = DesktopUpdateManager(
                    user_root=active_user_root,
                    shell_pid=parent_pid,
                )
                update_manager.cleanup_stale_downloads()

                def _trigger_update_exit() -> None:
                    timer = threading.Timer(
                        0.1,
                        active_controller.request_shutdown,
                        kwargs={"notify_offline": True},
                    )
                    timer.daemon = True
                    timer.start()

                update_manager.set_exit_trigger(_trigger_update_exit)
            api_server_started = False
            ready_emitted = False
            try:
                api_server.start()
                api_server_started = True
                app = api_server.app
                remote_runtime = _create_remote_runtime(
                    api_server,
                    state_root=context.state_root,
                    settings=context.configured,
                    preferences=context.preferences,
                )
                if update_manager is not None:
                    update_manager.attach_event_sink(event_bus)
                remote_runtime.attach_event_sink(event_bus)
                workspace_actions = DesktopWorkspaceActionService(
                    app if isinstance(app, FastAPI) else None
                )

                def _notify_offline(language: ResolvedLanguage) -> None:
                    notify_desktop_offline(
                        app,
                        context,
                        language,
                        stop_requested=lambda: active_controller.stop_requested,
                    )

                shell_service = DesktopShellService(
                    app=app if isinstance(app, FastAPI) else None,
                    window_state_store=context.window_state_store,
                    update_manager=update_manager,
                    workspace_actions=workspace_actions,
                    language=lambda: _desktop_language(context.preferences, context.configured),
                    background_color=lambda: _initial_background_color(
                        context.preferences, context.configured
                    ),
                    notify_offline=_notify_offline,
                    on_shutdown=active_controller.request_shutdown,
                    tray_icon_path=_resolve_tray_icon_path(context.active_resources),
                    tray_available=True,
                    updater_mode=cast(UpdaterMode, updater_mode),
                    user_root=active_user_root,
                )
                if isinstance(app, FastAPI):
                    app.state.local_remote_access = remote_runtime.bridge
                    app.state.remote_access_runtime = remote_runtime
                    app.include_router(local_remote_access_router)
                    mount_local_desktop_routes(
                        app,
                        shell_service,
                        desktop_token=context.desktop_token,
                        event_bus=event_bus,
                    )
                register_runtime_host(
                    app,
                    context,
                    api_server.url,
                    on_activate=lambda: writer.emit("activate"),
                )
                remote_runtime.start()
                writer.emit("ready", build_ready_payload(context, api_server.url))
                ready_emitted = True

                _start_parent_watchdog(
                    parent_pid,
                    active_controller,
                    is_alive_fn=is_alive_fn,
                    interval_seconds=watchdog_interval_seconds,
                )
                if active_stdin is not None:
                    _start_stdin_watcher(active_stdin, active_controller)

                active_controller.wait()
            finally:

                def _close_all() -> None:
                    with suppress(Exception):
                        event_bus.close()
                    if update_manager is not None:
                        with suppress(Exception):
                            update_manager.close()
                    if remote_runtime is not None:
                        with suppress(Exception):
                            remote_runtime.close()
                    if api_server_started:
                        with suppress(Exception):
                            api_server.stop()
                    with suppress(Exception):
                        cleanup_runtime_endpoint(active_user_root)

                def _notify_on_shutdown() -> None:
                    language = _desktop_language(context.preferences, context.configured)
                    notify_desktop_offline(
                        api_server.app,
                        context,
                        language,
                        stop_requested=None,
                    )

                active_controller.finalize_once(
                    notify_offline_fn=_notify_on_shutdown,
                    close_resources_fn=_close_all,
                    emit_stopped_fn=(
                        (lambda: writer.emit("stopped")) if ready_emitted else (lambda: None)
                    ),
                )
        logger.info("Desktop host sidecar stopped")
        return EXIT_OK
    except DesktopInstanceAlreadyRunningError as exc:
        if activation_requester(active_user_root):
            logger.info("Activated existing Conflua desktop instance")
            return EXIT_ALREADY_RUNNING
        logger.info("%s", exc)
        language = _startup_language(active_user_root)
        writer.emit("error", build_error_payload(exc, language, active_user_root=active_user_root))
        return EXIT_ERROR
    except Exception as exc:
        logger.exception("Desktop host sidecar startup failed")
        language = _startup_language(active_user_root)
        writer.emit("error", build_error_payload(exc, language, active_user_root=active_user_root))
        return EXIT_ERROR
