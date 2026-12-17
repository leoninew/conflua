from __future__ import annotations

import ctypes
import importlib
import logging
import shutil
import sys
from collections.abc import Callable, Sequence
from contextlib import suppress
from pathlib import Path
from typing import TYPE_CHECKING, Any, Protocol, runtime_checkable

from conflua.application.dto.desktop import DesktopExitSessionFailure
from conflua.bootstrap.desktop_shell_actions import DesktopWorkspaceActionService
from conflua.bootstrap.desktop_tray import DesktopTrayController
from conflua.bootstrap.desktop_update import DesktopUpdateManager
from conflua.bootstrap.desktop_window_state import (
    DEFAULT_WINDOW_HEIGHT,
    DEFAULT_WINDOW_WIDTH,
    MIN_WINDOW_HEIGHT,
    MIN_WINDOW_WIDTH,
    DesktopWindowStateStore,
    RestoredWindowGeometry,
    extract_screen_rects,
    resolve_restored_window_geometry,
)
from conflua.bootstrap.remote_access import DesktopRemoteAccessBridge, DesktopRemoteAccessRuntime

if TYPE_CHECKING:
    from conflua.bootstrap.desktop import DesktopExitBridge

_SW_SHOW = 5
_SW_RESTORE = 9
_WINDOW_GEOMETRY_DEBOUNCE_SECONDS = 0.3
_MIN_VALID_WINDOW_COORDINATE = -10000


@runtime_checkable
class _FileDialogEnum(Protocol):
    OPEN: Any
    FOLDER: Any


@runtime_checkable
class _HasFileDialog(Protocol):
    FileDialog: Any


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
        dialog_type: Any = 10 if resolve_command else 20
        if isinstance(self._webview_api, _HasFileDialog) and isinstance(
            self._webview_api.FileDialog, _FileDialogEnum
        ):
            dialog_type = (
                self._webview_api.FileDialog.OPEN
                if resolve_command
                else self._webview_api.FileDialog.FOLDER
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
        workspace_actions: DesktopWorkspaceActionService | None = None,
        window_state_store: DesktopWindowStateStore | None = None,
        tray_controller: DesktopTrayController | None = None,
    ) -> None:
        self._exit_bridge = exit_bridge
        self._path_bridge = path_bridge
        self._remote_bridge = remote_bridge
        self._update_manager = update_manager
        self._workspace_actions = workspace_actions
        self._window_state_store = window_state_store
        self._tray_controller = tray_controller

    def confirm_exit(
        self, close_sessions: bool = False, remember_exit: bool = False
    ) -> dict[str, Any]:
        if remember_exit:
            return self._exit_bridge.confirm_exit(close_sessions, remember_exit=True)
        return self._exit_bridge.confirm_exit(close_sessions)

    def minimize_to_tray(self, remember: bool = False) -> dict[str, str]:
        return self._exit_bridge.minimize_to_tray(remember=bool(remember))

    def desktop_shell_get_state(self) -> dict[str, Any]:
        close_behavior = (
            self._window_state_store.load().close_behavior
            if self._window_state_store is not None
            else "ask"
        )
        return {
            "trayAvailable": self._tray_available(),
            "closeBehavior": close_behavior,
            "platform": sys.platform,
        }

    def desktop_shell_set_close_behavior(self, behavior: str) -> dict[str, Any]:
        if self._window_state_store is None:
            raise RuntimeError("Desktop window state store is unavailable")
        updated = self._window_state_store.set_close_behavior(behavior)
        return {
            "trayAvailable": self._tray_available(),
            "closeBehavior": updated.close_behavior,
            "platform": sys.platform,
        }

    def desktop_shell_set_unread_state(
        self, has_unread: bool, unread_channel_count: int = 0
    ) -> dict[str, str]:
        if isinstance(unread_channel_count, bool):
            count = 0
        else:
            try:
                count = max(0, int(unread_channel_count))
            except (TypeError, ValueError):
                count = 0
        if self._tray_controller is not None:
            try:
                self._tray_controller.set_unread(bool(has_unread), count)
            except Exception:
                logging.getLogger("conflua.desktop").warning(
                    "Unable to update desktop tray unread state",
                    exc_info=True,
                )
        return {"status": "ok"}

    def _tray_available(self) -> bool:
        return bool(self._tray_controller is not None and self._tray_controller.available)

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

    def open_workspace_in_explorer(
        self, room_id: str, channel_id: str | None = None
    ) -> dict[str, Any]:
        return self._require_workspace_actions().open_in_explorer(room_id, channel_id)

    def open_workspace_in_terminal(
        self, room_id: str, channel_id: str | None = None
    ) -> dict[str, Any]:
        return self._require_workspace_actions().open_in_terminal(room_id, channel_id)

    def _require_workspace_actions(self) -> DesktopWorkspaceActionService:
        if self._workspace_actions is None:
            raise RuntimeError("Desktop workspace actions are unavailable")
        return self._workspace_actions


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


def _serialize_exit_failures(failures: Sequence[DesktopExitSessionFailure]) -> list[dict[str, Any]]:
    return [
        {
            "sessionId": failure.session_id,
            "code": failure.code,
            "status": failure.status,
            "bindings": [],
        }
        for failure in failures
    ]


def _exit_confirmation_script(active_count: int, *, can_minimize_to_tray: bool = False) -> str:
    if can_minimize_to_tray:
        return (
            "window.__confluaRequestDesktopExit ? "
            f"window.__confluaRequestDesktopExit({{activeSessionCount: {active_count}, "
            "canMinimizeToTray: true}) : false"
        )
    return (
        "window.__confluaRequestDesktopExit ? "
        f"window.__confluaRequestDesktopExit({{activeSessionCount: {active_count}}}) : false"
    )


def _show_window_and_blur_brand(window: Any, log: logging.Logger) -> None:
    try:
        window.show()
        with suppress(Exception):
            window.evaluate_js(
                "if (document.activeElement instanceof HTMLElement && "
                "document.activeElement.classList.contains('app-brand')) "
                "document.activeElement.blur();"
            )
    except Exception:
        log.exception("Unable to show the desktop window")


def _extract_win32_hwnd(window: Any) -> int | None:
    native = getattr(window, "native", None)
    handle_obj = getattr(native, "Handle", None) if native is not None else None
    to_int32 = getattr(handle_obj, "ToInt32", None) if handle_obj is not None else None
    if callable(to_int32):
        hwnd = to_int32()
        if isinstance(hwnd, int) and not isinstance(hwnd, bool) and hwnd != 0:
            return hwnd
    return None


def _activate_win32_hwnd(hwnd: int) -> None:
    windll = getattr(ctypes, "windll", None)
    if windll is None:
        return
    user32 = windll.user32
    kernel32 = windll.kernel32
    if user32.IsIconic(hwnd):
        user32.ShowWindow(hwnd, _SW_RESTORE)
    else:
        user32.ShowWindow(hwnd, _SW_SHOW)

    foreground = user32.GetForegroundWindow()
    if foreground and foreground != hwnd:
        fg_thread = user32.GetWindowThreadProcessId(foreground, None)
        current_thread = kernel32.GetCurrentThreadId()
        attached = bool(
            fg_thread
            and current_thread
            and fg_thread != current_thread
            and user32.AttachThreadInput(current_thread, fg_thread, True)
        )
        try:
            user32.BringWindowToTop(hwnd)
            user32.SetForegroundWindow(hwnd)
        finally:
            if attached:
                user32.AttachThreadInput(current_thread, fg_thread, False)
    else:
        user32.BringWindowToTop(hwnd)
        user32.SetForegroundWindow(hwnd)


def activate_desktop_window(window: Any, log: logging.Logger) -> None:
    """Restore, show, and bring the desktop window to the foreground safely."""
    if window is None:
        return
    try:
        if getattr(window, "minimized", None) is True:
            restore = getattr(window, "restore", None)
            if callable(restore):
                with suppress(Exception):
                    restore()
        show = getattr(window, "show", None)
        if callable(show):
            show()
        if sys.platform == "win32":
            hwnd = _extract_win32_hwnd(window)
            if hwnd is not None:
                _activate_win32_hwnd(hwnd)
            else:
                restore = getattr(window, "restore", None)
                if callable(restore) and getattr(window, "maximized", None) is not True:
                    with suppress(Exception):
                        restore()
        elif sys.platform == "darwin":
            restore = getattr(window, "restore", None)
            native = getattr(window, "native", None)
            is_miniaturized = getattr(native, "isMiniaturized", None)
            if callable(restore) and callable(is_miniaturized) and is_miniaturized():
                with suppress(Exception):
                    restore()
            appkit = importlib.import_module("AppKit")
            appkit.NSApplication.sharedApplication().activateIgnoringOtherApps_(True)
    except Exception:
        log.warning("Unable to activate the desktop window", exc_info=True)


def _coerce_window_metric(value: Any) -> int | None:
    if isinstance(value, bool):
        return None
    if isinstance(value, int):
        return value
    if isinstance(value, float):
        return round(value)
    return None


def _mount_desktop_window(
    webview_api: Any,
    *,
    url: str,
    background_color: str,
    exit_bridge: DesktopExitBridge,
    update_manager: DesktopUpdateManager,
    remote_runtime: DesktopRemoteAccessRuntime,
    reveal_timeout: float,
    threading_module: Any,
    log: logging.Logger,
    window_state_store: DesktopWindowStateStore | None = None,
    workspace_actions: DesktopWorkspaceActionService | None = None,
    tray_controller: DesktopTrayController | None = None,
    on_window_mounted: Callable[[Any, Callable[[], None]], None] | None = None,
) -> Any:
    update_manager.set_exit_trigger(lambda: exit_bridge.confirm_exit(close_sessions=False))
    path_bridge = DesktopPathBridge(webview_api)
    window_bridge = DesktopWindowBridge(
        exit_bridge,
        path_bridge,
        remote_runtime.bridge,
        update_manager,
        workspace_actions,
        window_state_store,
        tray_controller,
    )
    if window_state_store is not None:
        restored = resolve_restored_window_geometry(
            window_state_store.load(),
            extract_screen_rects(webview_api),
        )
    else:
        restored = RestoredWindowGeometry(
            width=DEFAULT_WINDOW_WIDTH,
            height=DEFAULT_WINDOW_HEIGHT,
            x=None,
            y=None,
            maximized=False,
        )
    create_kwargs: dict[str, Any] = {
        "title": "Conflua",
        "url": f"{url}/static/",
        "width": restored.width,
        "height": restored.height,
        "min_size": (MIN_WINDOW_WIDTH, MIN_WINDOW_HEIGHT),
        "resizable": True,
        "hidden": True,
        "background_color": background_color,
        "text_select": True,
        "js_api": window_bridge,
    }
    if restored.x is not None and restored.y is not None:
        create_kwargs["x"] = restored.x
        create_kwargs["y"] = restored.y
    window = webview_api.create_window(**create_kwargs)
    if window is None:
        raise RuntimeError("PyWebView did not create the desktop window")
    return _attach_window_lifecycle(
        window,
        exit_bridge,
        path_bridge=path_bridge,
        update_manager=update_manager,
        remote_runtime=remote_runtime,
        reveal_timeout=reveal_timeout,
        threading_module=threading_module,
        log=log,
        window_state_store=window_state_store,
        restored_geometry=restored,
        tray_controller=tray_controller,
        on_window_mounted=on_window_mounted,
    )


def _attach_window_lifecycle(
    window: Any,
    exit_bridge: DesktopExitBridge,
    *,
    path_bridge: DesktopPathBridge,
    update_manager: DesktopUpdateManager,
    remote_runtime: DesktopRemoteAccessRuntime,
    reveal_timeout: float,
    threading_module: Any,
    log: logging.Logger,
    window_state_store: DesktopWindowStateStore | None = None,
    restored_geometry: RestoredWindowGeometry | None = None,
    tray_controller: DesktopTrayController | None = None,
    on_window_mounted: Callable[[Any, Callable[[], None]], None] | None = None,
) -> Any:
    exit_bridge._window = window
    path_bridge._window = window
    update_manager.attach_window(window)
    remote_runtime.attach_window(window)
    remote_runtime.start()
    if tray_controller is not None:
        tray_controller.start(window)
    window_revealed = False
    reveal_lock = threading_module.Lock()
    reveal_timer: Any = None

    def reveal_window() -> None:
        nonlocal window_revealed
        with reveal_lock:
            if window_revealed:
                return
            window_revealed = True
        if reveal_timer is not None:
            reveal_timer.cancel()
        _show_window_and_blur_brand(window, log)
        if restored_geometry is not None and restored_geometry.maximized:
            maximize = getattr(window, "maximize", None)
            if callable(maximize):
                try:
                    maximize()
                except Exception:
                    log.warning("Unable to maximize the desktop window on restore", exc_info=True)

    def on_loaded() -> None:
        exit_bridge._on_loaded()
        reveal_window()

    flush_geometry = _attach_geometry_persistence(
        window,
        window_state_store=window_state_store,
        initial_maximized=restored_geometry.maximized if restored_geometry is not None else False,
        threading_module=threading_module,
        log=log,
    )
    if on_window_mounted is not None:
        on_window_mounted(window, flush_geometry)

    reveal_timer = threading_module.Timer(reveal_timeout, reveal_window)
    reveal_timer.daemon = True
    window.events.loaded += on_loaded
    if sys.platform == "win32":
        window.events.before_show += _enable_windows_context_menu
    reveal_timer.start()
    window.events.closing += exit_bridge._on_closing
    return reveal_timer


def _attach_geometry_persistence(
    window: Any,
    *,
    window_state_store: DesktopWindowStateStore | None,
    initial_maximized: bool,
    threading_module: Any,
    log: logging.Logger,
) -> Callable[[], None]:
    if window_state_store is None:
        return lambda: None

    state_lock = threading_module.Lock()
    save_timer: Any = None
    dirty = False
    minimized = False
    maximized = initial_maximized
    pending_width: int | None = None
    pending_height: int | None = None
    pending_x: int | None = None
    pending_y: int | None = None

    def flush_geometry() -> None:
        nonlocal save_timer, dirty
        with state_lock:
            if save_timer is not None:
                save_timer.cancel()
                save_timer = None
            if not dirty:
                return
            dirty = False
            width = pending_width
            height = pending_height
            x = pending_x
            y = pending_y
            is_maximized = maximized
        try:
            window_state_store.update_geometry(
                width=width,
                height=height,
                x=x,
                y=y,
                maximized=is_maximized,
            )
        except Exception:
            log.warning("Unable to persist desktop window geometry", exc_info=True)

    def schedule_save_unlocked() -> None:
        nonlocal save_timer
        if save_timer is not None:
            save_timer.cancel()
        timer = threading_module.Timer(_WINDOW_GEOMETRY_DEBOUNCE_SECONDS, flush_geometry)
        timer.daemon = True
        save_timer = timer
        timer.start()

    def on_resized(*args: Any) -> None:
        nonlocal dirty, pending_width, pending_height
        raw_w = args[0] if len(args) >= 2 else getattr(window, "width", None)
        raw_h = args[1] if len(args) >= 2 else getattr(window, "height", None)
        width = _coerce_window_metric(raw_w)
        height = _coerce_window_metric(raw_h)
        if width is None or height is None or width <= 0 or height <= 0:
            return
        with state_lock:
            if minimized or maximized:
                return
            pending_width = width
            pending_height = height
            dirty = True
            schedule_save_unlocked()

    def on_moved(*args: Any) -> None:
        nonlocal dirty, pending_x, pending_y
        raw_x = args[0] if len(args) >= 2 else getattr(window, "x", None)
        raw_y = args[1] if len(args) >= 2 else getattr(window, "y", None)
        x = _coerce_window_metric(raw_x)
        y = _coerce_window_metric(raw_y)
        if (
            x is None
            or y is None
            or x <= _MIN_VALID_WINDOW_COORDINATE
            or y <= _MIN_VALID_WINDOW_COORDINATE
        ):
            return
        with state_lock:
            if minimized or maximized:
                return
            pending_x = x
            pending_y = y
            dirty = True
            schedule_save_unlocked()

    def on_maximized(*_args: Any) -> None:
        nonlocal dirty, maximized, minimized
        with state_lock:
            minimized = False
            maximized = True
            dirty = True
            schedule_save_unlocked()

    def on_minimized(*_args: Any) -> None:
        nonlocal minimized
        with state_lock:
            minimized = True

    def on_restored(*_args: Any) -> None:
        nonlocal dirty, maximized, minimized
        with state_lock:
            minimized = False
            maximized = False
            dirty = True
            schedule_save_unlocked()

    events = getattr(window, "events", None)
    if events is not None:
        for event_name, handler in (
            ("resized", on_resized),
            ("moved", on_moved),
            ("maximized", on_maximized),
            ("minimized", on_minimized),
            ("restored", on_restored),
        ):
            event = getattr(events, event_name, None)
            if event is not None:
                with suppress(Exception):
                    event += handler

    return flush_geometry
