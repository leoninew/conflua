from __future__ import annotations

import io
import logging
import sys
from pathlib import Path
from typing import Any, Literal, Protocol, runtime_checkable

from PIL import Image, ImageDraw

from conflua.application.dto.preferences import ResolvedLanguage
from conflua.bootstrap.desktop.host.messages import native_message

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
    """Build a localized tray tooltip truncated to the 63-char limit."""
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


def _resolve_tray_icon_path(
    resources: Path,
    *,
    platform: str | None = None,
) -> Path | None:
    target_platform = sys.platform if platform is None else platform
    candidates = (
        ("conflua-macos.png", "conflua.png", "conflua.ico")
        if target_platform == "darwin"
        else ("conflua.png", "conflua-macos.png", "conflua.ico")
    )
    for filename in candidates:
        candidate = resources / "assets" / filename
        if candidate.is_file():
            return candidate
    return None
