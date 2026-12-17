from __future__ import annotations

import json
import math
import os
import threading
from collections.abc import Sequence
from contextlib import suppress
from dataclasses import dataclass
from pathlib import Path
from tempfile import NamedTemporaryFile
from typing import Any, Literal, cast

WINDOW_STATE_FILENAME = "desktop-window.json"
DEFAULT_WINDOW_WIDTH = 1200
DEFAULT_WINDOW_HEIGHT = 800
MIN_WINDOW_WIDTH = 900
MIN_WINDOW_HEIGHT = 600
_MIN_VALID_COORDINATE = -10000
_MAX_VALID_COORDINATE = 30000
_TITLEBAR_PROBE_HEIGHT = 80
_MIN_HORIZONTAL_OVERLAP = 120
_MIN_VERTICAL_OVERLAP = 40
_TITLEBAR_TOP_TOLERANCE = 20

CloseBehavior = Literal["ask", "minimize_to_tray", "exit"]
_VALID_CLOSE_BEHAVIORS: frozenset[str] = frozenset({"ask", "minimize_to_tray", "exit"})


@dataclass(frozen=True)
class DesktopWindowState:
    width: int = DEFAULT_WINDOW_WIDTH
    height: int = DEFAULT_WINDOW_HEIGHT
    x: int | None = None
    y: int | None = None
    maximized: bool = False
    close_behavior: CloseBehavior = "ask"


@dataclass(frozen=True)
class ScreenRect:
    x: int
    y: int
    width: int
    height: int


@dataclass(frozen=True)
class RestoredWindowGeometry:
    width: int
    height: int
    x: int | None
    y: int | None
    maximized: bool


def _coerce_int(value: Any) -> int | None:
    if isinstance(value, bool):
        return None
    if isinstance(value, int):
        return value
    if isinstance(value, float) and math.isfinite(value):
        return round(value)
    return None


def _coerce_positive_int(value: Any, *, default: int) -> int:
    parsed = _coerce_int(value)
    if parsed is None or parsed <= 0:
        return default
    return parsed


def _coerce_coordinate(value: Any) -> int | None:
    parsed = _coerce_int(value)
    if parsed is None or parsed <= _MIN_VALID_COORDINATE:
        return None
    return parsed


def _coerce_close_behavior(value: Any) -> CloseBehavior:
    if isinstance(value, str) and value in _VALID_CLOSE_BEHAVIORS:
        return cast(CloseBehavior, value)
    return "ask"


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


def _clamp_dimension(value: int, *, minimum: int, maximum: int | None) -> int:
    if maximum is not None and maximum > 0:
        effective_min = min(minimum, maximum)
        return max(effective_min, min(value, maximum))
    return max(minimum, value)


def _match_visible_screen(
    x: int, y: int, width: int, height: int, screens: Sequence[ScreenRect]
) -> ScreenRect | None:
    titlebar_height = min(height, _TITLEBAR_PROBE_HEIGHT)
    tb_left = x
    tb_right = x + width
    tb_top = y
    tb_bottom = y + titlebar_height

    best_screen: ScreenRect | None = None
    best_area = -1
    for screen in screens:
        if y < screen.y - _TITLEBAR_TOP_TOLERANCE:
            continue
        overlap_x = min(tb_right, screen.x + screen.width) - max(tb_left, screen.x)
        overlap_y = min(tb_bottom, screen.y + screen.height) - max(tb_top, screen.y)
        if overlap_x >= _MIN_HORIZONTAL_OVERLAP and overlap_y >= _MIN_VERTICAL_OVERLAP:
            area = overlap_x * overlap_y
            if area > best_area:
                best_area = area
                best_screen = screen
    return best_screen


def resolve_restored_window_geometry(
    state: DesktopWindowState,
    screens: Sequence[ScreenRect],
    *,
    default_width: int = DEFAULT_WINDOW_WIDTH,
    default_height: int = DEFAULT_WINDOW_HEIGHT,
    min_width: int = MIN_WINDOW_WIDTH,
    min_height: int = MIN_WINDOW_HEIGHT,
) -> RestoredWindowGeometry:
    """Resolve safe startup window geometry against available display bounds."""
    base_width = state.width if state.width > 0 else default_width
    base_height = state.height if state.height > 0 else default_height
    width = max(min_width, base_width)
    height = max(min_height, base_height)

    if screens:
        primary = screens[0]
        if state.x is not None and state.y is not None:
            matched = _match_visible_screen(state.x, state.y, width, height, screens)
            if matched is not None:
                return RestoredWindowGeometry(
                    width=_clamp_dimension(width, minimum=min_width, maximum=matched.width),
                    height=_clamp_dimension(height, minimum=min_height, maximum=matched.height),
                    x=state.x,
                    y=state.y,
                    maximized=bool(state.maximized),
                )
            clamped_w = _clamp_dimension(width, minimum=min_width, maximum=primary.width)
            clamped_h = _clamp_dimension(height, minimum=min_height, maximum=primary.height)
            centered_x = primary.x + max(0, (primary.width - clamped_w) // 2)
            centered_y = primary.y + max(0, (primary.height - clamped_h) // 2)
            return RestoredWindowGeometry(
                width=clamped_w,
                height=clamped_h,
                x=centered_x,
                y=centered_y,
                maximized=False,
            )
        return RestoredWindowGeometry(
            width=_clamp_dimension(width, minimum=min_width, maximum=primary.width),
            height=_clamp_dimension(height, minimum=min_height, maximum=primary.height),
            x=None,
            y=None,
            maximized=bool(state.maximized),
        )

    if (
        state.x is not None
        and state.y is not None
        and _MIN_VALID_COORDINATE < state.x < _MAX_VALID_COORDINATE
        and _MIN_VALID_COORDINATE < state.y < _MAX_VALID_COORDINATE
    ):
        return RestoredWindowGeometry(
            width=width,
            height=height,
            x=state.x,
            y=state.y,
            maximized=bool(state.maximized),
        )

    return RestoredWindowGeometry(
        width=width,
        height=height,
        x=None,
        y=None,
        maximized=False if (state.x is not None or state.y is not None) else bool(state.maximized),
    )


class DesktopWindowStateStore:
    """Thread-safe JSON persistence for desktop window geometry and close behavior."""

    def __init__(self, user_root: Path) -> None:
        self._user_root = user_root
        self.path = user_root / WINDOW_STATE_FILENAME
        self._lock = threading.Lock()

    def load(self) -> DesktopWindowState:
        with self._lock:
            return self._load_unlocked()

    def save(self, state: DesktopWindowState) -> DesktopWindowState:
        with self._lock:
            self._save_unlocked(state)
            return state

    def update_geometry(
        self,
        *,
        width: int | None = None,
        height: int | None = None,
        x: int | None = None,
        y: int | None = None,
        maximized: bool | None = None,
    ) -> DesktopWindowState:
        with self._lock:
            current = self._load_unlocked()
            next_maximized = current.maximized if maximized is None else bool(maximized)
            if next_maximized:
                updated = DesktopWindowState(
                    width=current.width,
                    height=current.height,
                    x=current.x,
                    y=current.y,
                    maximized=True,
                    close_behavior=current.close_behavior,
                )
                self._save_unlocked(updated)
                return updated

            parsed_x = _coerce_int(x) if x is not None else None
            parsed_y = _coerce_int(y) if y is not None else None
            if (parsed_x is not None and parsed_x <= _MIN_VALID_COORDINATE) or (
                parsed_y is not None and parsed_y <= _MIN_VALID_COORDINATE
            ):
                # Ignore Windows/desktop minimized offscreen geometry updates.
                return current

            parsed_width = _coerce_int(width) if width is not None else None
            parsed_height = _coerce_int(height) if height is not None else None
            next_width = (
                parsed_width if (parsed_width is not None and parsed_width > 0) else current.width
            )
            next_height = (
                parsed_height
                if (parsed_height is not None and parsed_height > 0)
                else current.height
            )
            next_x = parsed_x if parsed_x is not None else current.x
            next_y = parsed_y if parsed_y is not None else current.y

            updated = DesktopWindowState(
                width=next_width,
                height=next_height,
                x=next_x,
                y=next_y,
                maximized=False,
                close_behavior=current.close_behavior,
            )
            self._save_unlocked(updated)
            return updated

    def set_close_behavior(self, behavior: str) -> DesktopWindowState:
        if behavior not in _VALID_CLOSE_BEHAVIORS:
            raise ValueError(f"Invalid desktop close behavior: {behavior!r}")
        validated = cast(CloseBehavior, behavior)
        with self._lock:
            current = self._load_unlocked()
            updated = DesktopWindowState(
                width=current.width,
                height=current.height,
                x=current.x,
                y=current.y,
                maximized=current.maximized,
                close_behavior=validated,
            )
            self._save_unlocked(updated)
            return updated

    def _load_unlocked(self) -> DesktopWindowState:
        try:
            raw = self.path.read_text(encoding="utf-8")
            payload = json.loads(raw)
        except (OSError, UnicodeError, json.JSONDecodeError):
            return DesktopWindowState()
        if not isinstance(payload, dict):
            return DesktopWindowState()

        width = _coerce_positive_int(payload.get("width"), default=DEFAULT_WINDOW_WIDTH)
        height = _coerce_positive_int(payload.get("height"), default=DEFAULT_WINDOW_HEIGHT)
        raw_x = _coerce_coordinate(payload.get("x"))
        raw_y = _coerce_coordinate(payload.get("y"))
        if raw_x is None or raw_y is None:
            raw_x = None
            raw_y = None
        raw_maximized = payload.get("maximized")
        maximized = raw_maximized if isinstance(raw_maximized, bool) else False
        raw_behavior = payload.get("closeBehavior", payload.get("close_behavior"))
        close_behavior = _coerce_close_behavior(raw_behavior)
        return DesktopWindowState(
            width=width,
            height=height,
            x=raw_x,
            y=raw_y,
            maximized=maximized,
            close_behavior=close_behavior,
        )

    def _save_unlocked(self, state: DesktopWindowState) -> None:
        self.path.parent.mkdir(parents=True, exist_ok=True)
        payload = {
            "width": state.width,
            "height": state.height,
            "x": state.x,
            "y": state.y,
            "maximized": state.maximized,
            "closeBehavior": state.close_behavior,
        }
        temp_path: Path | None = None
        try:
            with NamedTemporaryFile(
                "w",
                encoding="utf-8",
                dir=self.path.parent,
                prefix=".desktop-window-",
                suffix=".tmp",
                delete=False,
            ) as handle:
                temp_path = Path(handle.name)
                json.dump(payload, handle, ensure_ascii=False, indent=2)
                handle.write("\n")
            if os.name != "nt":
                with suppress(OSError):
                    os.chmod(temp_path, 0o600)
            os.replace(temp_path, self.path)
        except BaseException:
            if temp_path is not None:
                with suppress(OSError):
                    temp_path.unlink(missing_ok=True)
            raise
