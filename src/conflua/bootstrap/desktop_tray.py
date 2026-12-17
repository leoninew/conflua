from __future__ import annotations

import importlib
import io
import logging
import sys
import threading
from collections.abc import Callable
from contextlib import suppress
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Literal, Protocol, runtime_checkable
from unittest.mock import NonCallableMock

from PIL import Image, ImageDraw

from conflua.application.dto.preferences import ResolvedLanguage
from conflua.bootstrap.desktop_messages import native_message

logger = logging.getLogger("conflua.desktop")
TRAY_TOOLTIP_MAX_LENGTH = 63
_TRAY_ICON_SIZE = 64
_FALLBACK_BG_RGBA = (37, 99, 235, 255)
_FALLBACK_RING_RGBA = (255, 255, 255, 235)
_UNREAD_RING_RGBA = (255, 255, 255, 255)
_UNREAD_DOT_RGBA = (249, 115, 22, 255)


def format_tray_tooltip(
    language: ResolvedLanguage,
    *,
    has_unread: bool,
    unread_channel_count: int = 0,
) -> str:
    """Build a localized tray tooltip truncated to the WinForms 63-char limit."""
    if not has_unread:
        text = native_message(language, "trayTooltip")
    elif unread_channel_count > 0:
        text = native_message(language, "trayTooltipUnreadCount").format(count=unread_channel_count)
    else:
        text = native_message(language, "trayTooltipUnread")
    if len(text) <= TRAY_TOOLTIP_MAX_LENGTH:
        return text
    return f"{text[: TRAY_TOOLTIP_MAX_LENGTH - 3]}..."


def _build_fallback_icon(size: int) -> Image.Image:
    image = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    draw = ImageDraw.Draw(image)
    margin = max(2, size // 16)
    draw.rounded_rectangle(
        (margin, margin, size - margin - 1, size - margin - 1),
        radius=max(6, size // 4),
        fill=_FALLBACK_BG_RGBA,
    )
    inset = size // 4
    draw.ellipse(
        (inset, inset, size - inset - 1, size - inset - 1),
        outline=_FALLBACK_RING_RGBA,
        width=max(2, size // 12),
    )
    return image


def render_tray_icon_bytes(
    base_icon_path: Path | None,
    *,
    unread: bool,
    image_format: Literal["ICO", "PNG"] = "ICO",
) -> bytes:
    """Render tray icon bytes with an optional unread orange dot indicator."""
    base_image: Image.Image | None = None
    if base_icon_path is not None and base_icon_path.is_file():
        try:
            with Image.open(base_icon_path) as loaded:
                base_image = loaded.convert("RGBA").resize(
                    (_TRAY_ICON_SIZE, _TRAY_ICON_SIZE),
                    Image.Resampling.LANCZOS,
                )
        except (OSError, ValueError):
            logger.warning("Unable to load tray base icon %s; using fallback", base_icon_path)
            base_image = None

    image = base_image if base_image is not None else _build_fallback_icon(_TRAY_ICON_SIZE)
    if unread:
        draw = ImageDraw.Draw(image)
        draw.ellipse((38, 38, 62, 62), fill=_UNREAD_RING_RGBA)
        draw.ellipse((40, 40, 60, 60), fill=_UNREAD_DOT_RGBA)

    buffer = io.BytesIO()
    if image_format.upper() == "ICO":
        image.save(buffer, format="ICO", sizes=[(16, 16), (32, 32), (48, 48), (64, 64)])
    else:
        image.save(buffer, format="PNG")
    return buffer.getvalue()


@runtime_checkable
class DesktopTrayController(Protocol):
    @property
    def available(self) -> bool: ...

    def start(self, window: Any) -> None: ...

    def set_unread(self, has_unread: bool, unread_channel_count: int = 0) -> None: ...

    def stop(self) -> None: ...


class NullTrayController:
    """No-op tray controller used on unsupported or headless environments."""

    @property
    def available(self) -> bool:
        return False

    def start(self, window: Any) -> None:
        del window

    def set_unread(self, has_unread: bool, unread_channel_count: int = 0) -> None:
        del has_unread, unread_channel_count

    def stop(self) -> None:
        return None


@dataclass(frozen=True)
class _WinFormsBindings:
    make_action: Callable[[Callable[[], None]], Any]
    notify_icon_cls: Callable[[], Any]
    context_menu_cls: Callable[[], Any]
    menu_item_cls: Callable[[str], Any]
    left_mouse_button: Any
    icon_from_bytes: Callable[[bytes], Any]


def _load_winforms_bindings() -> _WinFormsBindings:
    clr = importlib.import_module("clr")
    clr.AddReference("System.Windows.Forms")
    clr.AddReference("System.Drawing")
    system = importlib.import_module("System")
    if not bool(getattr(system.Environment, "UserInteractive", True)):
        raise RuntimeError("Interactive desktop session is required for WinForms tray")
    winforms = importlib.import_module("System.Windows.Forms")
    drawing = importlib.import_module("System.Drawing")
    sys_io = importlib.import_module("System.IO")

    def icon_from_bytes(raw: bytes) -> Any:
        stream = sys_io.MemoryStream(raw)
        try:
            return drawing.Icon(stream)
        finally:
            with suppress(Exception):
                stream.Dispose()

    return _WinFormsBindings(
        make_action=lambda fn: system.Action(fn),
        notify_icon_cls=winforms.NotifyIcon,
        context_menu_cls=winforms.ContextMenuStrip,
        menu_item_cls=winforms.ToolStripMenuItem,
        left_mouse_button=winforms.MouseButtons.Left,
        icon_from_bytes=icon_from_bytes,
    )


class WinFormsTrayController:
    """Windows system tray controller built on PyWebView's WinForms UI thread."""

    def __init__(
        self,
        *,
        base_icon_path: Path | None,
        language: Callable[[], ResolvedLanguage],
        on_show: Callable[[], None],
        on_quit: Callable[[], None],
        bindings_loader: Callable[[], _WinFormsBindings] | None = None,
    ) -> None:
        self._base_icon_path = base_icon_path
        self._language = language
        self._on_show = on_show
        self._on_quit = on_quit
        self._bindings = (bindings_loader or _load_winforms_bindings)()
        self._lock = threading.Lock()
        self._window: Any = None
        self._notify_icon: Any = None
        self._context_menu: Any = None
        self._open_item: Any = None
        self._quit_item: Any = None
        self._current_icon: Any = None
        self._handlers: list[Any] = []
        self._available = True
        self._stopped = False
        self._has_unread = False
        self._unread_channel_count = 0
        self._normal_icon_bytes = render_tray_icon_bytes(base_icon_path, unread=False)
        self._unread_icon_bytes = render_tray_icon_bytes(base_icon_path, unread=True)

    @property
    def available(self) -> bool:
        with self._lock:
            return self._available and not self._stopped

    def start(self, window: Any) -> None:
        with self._lock:
            if self._stopped:
                return
            self._window = window

        if getattr(window, "native", None) is not None:
            self._dispatch_ui(self._create_notify_icon)
            return

        events = getattr(window, "events", None)
        before_show = getattr(events, "before_show", None) if events is not None else None
        if before_show is not None:
            before_show += self._on_before_show

    def set_unread(self, has_unread: bool, unread_channel_count: int = 0) -> None:
        normalized_unread = bool(has_unread)
        normalized_count = max(0, int(unread_channel_count))
        with self._lock:
            self._has_unread = normalized_unread
            self._unread_channel_count = normalized_count
            if self._stopped or self._notify_icon is None:
                return
        self._dispatch_ui(self._apply_unread_state)

    def stop(self) -> None:
        with self._lock:
            if self._stopped:
                return
            self._stopped = True
            self._available = False
            has_icon = self._notify_icon is not None
        if has_icon:
            self._dispatch_ui(self._dispose_notify_icon, blocking=True)

    def _on_before_show(self, *_args: Any) -> None:
        self._create_notify_icon()

    def _dispatch_ui(self, fn: Callable[[], None], *, blocking: bool = False) -> None:
        native = getattr(self._window, "native", None)
        if native is None:
            return
        if getattr(native, "IsDisposed", False) or getattr(native, "Disposing", False):
            if fn is self._dispose_notify_icon:
                self._dispose_notify_icon()
            return
        try:
            if bool(getattr(native, "InvokeRequired", False)):
                action = self._bindings.make_action(fn)
                if blocking:
                    native.Invoke(action)
                else:
                    begin_invoke = getattr(native, "BeginInvoke", None)
                    if callable(begin_invoke):
                        begin_invoke(action)
                    else:
                        native.Invoke(action)
            else:
                fn()
        except Exception:
            logger.warning("Unable to run WinForms tray action on UI thread", exc_info=True)
            if fn is self._dispose_notify_icon:
                self._dispose_notify_icon()

    def _safe_language(self) -> ResolvedLanguage:
        try:
            return self._language()
        except Exception:
            return "zh-CN"

    def _create_notify_icon(self) -> None:
        with self._lock:
            if self._stopped or self._notify_icon is not None:
                return
            has_unread = self._has_unread
            unread_count = self._unread_channel_count

        try:
            lang = self._safe_language()
            menu = self._bindings.context_menu_cls()
            open_item = self._bindings.menu_item_cls(native_message(lang, "trayOpen"))
            quit_item = self._bindings.menu_item_cls(native_message(lang, "trayQuit"))

            def on_open_click(_sender: Any, _args: Any) -> None:
                self._handle_show()

            def on_quit_click(_sender: Any, _args: Any) -> None:
                self._handle_quit()

            def on_menu_opening(_sender: Any, _args: Any) -> None:
                current_lang = self._safe_language()
                open_item.Text = native_message(current_lang, "trayOpen")
                quit_item.Text = native_message(current_lang, "trayQuit")

            open_item.Click += on_open_click
            quit_item.Click += on_quit_click
            menu.Opening += on_menu_opening
            menu.Items.Add(open_item)
            menu.Items.Add(quit_item)

            icon_bytes = self._unread_icon_bytes if has_unread else self._normal_icon_bytes
            icon_obj = self._bindings.icon_from_bytes(icon_bytes)
            notify_icon = self._bindings.notify_icon_cls()
            notify_icon.Icon = icon_obj
            notify_icon.Text = format_tray_tooltip(
                lang,
                has_unread=has_unread,
                unread_channel_count=unread_count,
            )
            notify_icon.ContextMenuStrip = menu

            def on_mouse_click(_sender: Any, args: Any) -> None:
                if getattr(args, "Button", None) == self._bindings.left_mouse_button:
                    self._handle_show()

            def on_double_click(_sender: Any, _args: Any) -> None:
                self._handle_show()

            notify_icon.MouseClick += on_mouse_click
            notify_icon.DoubleClick += on_double_click
            notify_icon.Visible = True

            with self._lock:
                if self._stopped:
                    notify_icon.Visible = False
                    with suppress(Exception):
                        notify_icon.Dispose()
                    with suppress(Exception):
                        menu.Dispose()
                    with suppress(Exception):
                        icon_obj.Dispose()
                    return
                self._notify_icon = notify_icon
                self._context_menu = menu
                self._open_item = open_item
                self._quit_item = quit_item
                self._current_icon = icon_obj
                self._handlers = [
                    on_open_click,
                    on_quit_click,
                    on_menu_opening,
                    on_mouse_click,
                    on_double_click,
                ]
        except Exception:
            logger.warning("Failed to initialize Windows system tray icon", exc_info=True)
            with self._lock:
                self._available = False

    def _apply_unread_state(self) -> None:
        with self._lock:
            notify_icon = self._notify_icon
            if self._stopped or notify_icon is None:
                return
            has_unread = self._has_unread
            unread_count = self._unread_channel_count
            previous_icon = self._current_icon

        try:
            lang = self._safe_language()
            next_bytes = self._unread_icon_bytes if has_unread else self._normal_icon_bytes
            next_icon = self._bindings.icon_from_bytes(next_bytes)
            notify_icon.Icon = next_icon
            notify_icon.Text = format_tray_tooltip(
                lang,
                has_unread=has_unread,
                unread_channel_count=unread_count,
            )
            with self._lock:
                self._current_icon = next_icon
            if previous_icon is not None and previous_icon is not next_icon:
                with suppress(Exception):
                    previous_icon.Dispose()
        except Exception:
            logger.warning("Unable to update Windows tray unread indicator", exc_info=True)

    def _dispose_notify_icon(self) -> None:
        with self._lock:
            notify_icon = self._notify_icon
            context_menu = self._context_menu
            current_icon = self._current_icon
            self._notify_icon = None
            self._context_menu = None
            self._open_item = None
            self._quit_item = None
            self._current_icon = None
            self._handlers.clear()

        if notify_icon is not None:
            with suppress(Exception):
                notify_icon.Visible = False
            with suppress(Exception):
                notify_icon.Dispose()
        if context_menu is not None:
            with suppress(Exception):
                context_menu.Dispose()
        if current_icon is not None:
            with suppress(Exception):
                current_icon.Dispose()

    def _handle_show(self) -> None:
        try:
            self._on_show()
        except Exception:
            logger.warning("Tray show callback failed", exc_info=True)

    def _handle_quit(self) -> None:
        try:
            self._on_quit()
        except Exception:
            logger.warning("Tray quit callback failed", exc_info=True)


def _resolve_tray_icon_path(resources: Path) -> Path | None:
    for filename in ("conflua.png", "conflua.ico"):
        candidate = resources / "assets" / filename
        if candidate.is_file():
            return candidate
    return None


def create_desktop_tray(
    *,
    resources: Path,
    language: Callable[[], ResolvedLanguage],
    on_show: Callable[[], None],
    on_quit: Callable[[], None],
    webview_api: Any = None,
    enable_tray: bool = True,
) -> DesktopTrayController:
    """Create a platform tray controller or fall back safely to NullTrayController."""
    if not enable_tray or isinstance(webview_api, NonCallableMock) or sys.platform != "win32":
        return NullTrayController()
    try:
        return WinFormsTrayController(
            base_icon_path=_resolve_tray_icon_path(resources),
            language=language,
            on_show=on_show,
            on_quit=on_quit,
        )
    except Exception:
        logger.warning(
            "Desktop system tray is unavailable; continuing without tray support",
            exc_info=True,
        )
        return NullTrayController()
