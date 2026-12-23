from __future__ import annotations

import ctypes
import importlib
import logging
import sys
from collections.abc import Callable
from contextlib import suppress
from typing import TYPE_CHECKING, Any

from conflua.bootstrap.desktop.host.shell_actions import DesktopWorkspaceActionService
from conflua.bootstrap.desktop.host.tray import DesktopTrayController
from conflua.bootstrap.desktop.host.update import DesktopUpdateManager
from conflua.bootstrap.desktop.host.window_state import (
    DEFAULT_WINDOW_HEIGHT,
    DEFAULT_WINDOW_WIDTH,
    MIN_WINDOW_HEIGHT,
    MIN_WINDOW_WIDTH,
    DesktopWindowStateStore,
    RestoredWindowGeometry,
    ScreenRect,
    _coerce_int,
    resolve_restored_window_geometry,
)
from conflua.bootstrap.desktop.pywebview.bridge import DesktopPathBridge, DesktopWindowBridge
from conflua.bootstrap.desktop.pywebview.events import PyWebViewEventSink
from conflua.bootstrap.remote_access import DesktopRemoteAccessRuntime

if TYPE_CHECKING:
    from conflua.bootstrap.desktop.pywebview.app import DesktopExitBridge

_SW_SHOW = 5
_SW_RESTORE = 9
_WINDOW_GEOMETRY_DEBOUNCE_SECONDS = 0.3
_MIN_VALID_WINDOW_COORDINATE = -10000


def extract_screen_rects(webview_api: Any) -> list[ScreenRect]:
    """Extract valid screen rectangles from a PyWebView module or API object."""
    if webview_api is None:
        return []
    raw_screens = getattr(webview_api, "screens", None)
    if not isinstance(raw_screens, (list, tuple)):
        return []
    rects: list[ScreenRect] = []
    for screen in raw_screens:
        x = _coerce_int(getattr(screen, "x", None))
        y = _coerce_int(getattr(screen, "y", None))
        width = _coerce_int(getattr(screen, "width", None))
        height = _coerce_int(getattr(screen, "height", None))
        if x is None or y is None or width is None or height is None:
            continue
        if width <= 0 or height <= 0:
            continue
        rects.append(ScreenRect(x=x, y=y, width=width, height=height))
    return rects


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


def _exit_confirmation_script(active_count: int) -> str:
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
    event_sink = PyWebViewEventSink(window)
    update_manager.attach_event_sink(event_sink)
    remote_runtime.attach_event_sink(event_sink)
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
