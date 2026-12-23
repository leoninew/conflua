import json
import math
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import MagicMock

import pytest

from conflua.bootstrap.desktop.host.window_state import (
    WINDOW_STATE_FILENAME,
    DesktopWindowState,
    DesktopWindowStateStore,
    RestoredWindowGeometry,
    ScreenRect,
    resolve_restored_window_geometry,
)
from conflua.bootstrap.desktop.pywebview.window import extract_screen_rects


def test_extract_screen_rects_ignores_invalid_or_non_list_inputs() -> None:
    assert extract_screen_rects(None) == []
    assert extract_screen_rects(MagicMock()) == []
    assert extract_screen_rects(SimpleNamespace(screens="not-a-list")) == []
    assert extract_screen_rects(
        SimpleNamespace(
            screens=[
                SimpleNamespace(x=0, y=0, width=1920, height=1080),
                SimpleNamespace(x=-1920, y=0, width=1920, height=1080),
                SimpleNamespace(x=0, y=0, width=0, height=1080),
                SimpleNamespace(x=0, y=0, width=1920, height=-100),
                SimpleNamespace(x=True, y=0, width=1920, height=1080),
                SimpleNamespace(x=0, y=0, width=math.nan, height=1080),
                SimpleNamespace(x=0, y=0, width=1920),
            ]
        )
    ) == [
        ScreenRect(x=0, y=0, width=1920, height=1080),
        ScreenRect(x=-1920, y=0, width=1920, height=1080),
    ]


def test_resolve_restored_window_geometry_preserves_visible_multi_monitor_bounds() -> None:
    screens = [
        ScreenRect(x=0, y=0, width=1920, height=1080),
        ScreenRect(x=1920, y=0, width=1600, height=900),
    ]
    state = DesktopWindowState(
        width=1800,
        height=1000,
        x=2000,
        y=-15,
        maximized=True,
    )

    restored = resolve_restored_window_geometry(state, screens)

    assert restored == RestoredWindowGeometry(
        width=1600,
        height=900,
        x=2000,
        y=-15,
        maximized=True,
    )


def test_resolve_restored_window_geometry_falls_back_to_primary_when_offscreen() -> None:
    screens = [ScreenRect(x=100, y=50, width=1440, height=900)]
    disconnected_monitor_state = DesktopWindowState(
        width=1200,
        height=800,
        x=2500,
        y=100,
        maximized=True,
    )

    restored = resolve_restored_window_geometry(disconnected_monitor_state, screens)

    assert restored == RestoredWindowGeometry(
        width=1200,
        height=800,
        x=220,
        y=100,
        maximized=False,
    )

    too_high = DesktopWindowState(width=1000, height=700, x=200, y=20, maximized=False)
    assert resolve_restored_window_geometry(too_high, screens).maximized is False
    assert resolve_restored_window_geometry(too_high, screens).x == 320


def test_resolve_restored_window_geometry_enforces_minimum_and_no_screen_limits() -> None:
    screens = [ScreenRect(x=0, y=0, width=1920, height=1080)]
    tiny = DesktopWindowState(width=500, height=400, x=None, y=None, maximized=False)
    assert resolve_restored_window_geometry(tiny, screens) == RestoredWindowGeometry(
        width=900,
        height=600,
        x=None,
        y=None,
        maximized=False,
    )

    assert resolve_restored_window_geometry(
        DesktopWindowState(width=1100, height=720, x=150, y=120, maximized=True),
        [],
    ) == RestoredWindowGeometry(width=1100, height=720, x=150, y=120, maximized=True)

    assert resolve_restored_window_geometry(
        DesktopWindowState(width=1100, height=720, x=-15000, y=120, maximized=True),
        [],
    ) == RestoredWindowGeometry(width=1100, height=720, x=None, y=None, maximized=False)


def test_window_state_store_handles_corrupted_json_and_preserves_normal_geometry(
    tmp_path: Path,
) -> None:
    store = DesktopWindowStateStore(tmp_path)
    assert store.path == tmp_path / WINDOW_STATE_FILENAME
    assert store.load() == DesktopWindowState()

    store.path.write_text("{corrupt", encoding="utf-8")
    assert store.load() == DesktopWindowState()

    store.path.write_text(json.dumps(["not-a-dict"]), encoding="utf-8")
    assert store.load() == DesktopWindowState()

    store.path.write_text(
        json.dumps(
            {
                "width": True,
                "height": -10,
                "x": -32000,
                "y": 50,
                "maximized": "yes",
                "closeBehavior": "invalid",
            }
        ),
        encoding="utf-8",
    )
    assert store.load() == DesktopWindowState()

    store.update_geometry(width=1360, height=840, x=180, y=90, maximized=False)
    # Maximized updates must not overwrite normal dimensions or coordinates.
    maximized_state = store.update_geometry(
        width=1920,
        height=1080,
        x=0,
        y=0,
        maximized=True,
    )
    assert maximized_state == DesktopWindowState(
        width=1360,
        height=840,
        x=180,
        y=90,
        maximized=True,
        close_behavior="ask",
    )

    # Restoring preserves previous normal geometry and allows subsequent updates.
    store.update_geometry(maximized=False)
    # Minimized offscreen updates must be ignored.
    after_minimize = store.update_geometry(width=160, height=28, x=-32000, y=-32000)
    assert after_minimize == DesktopWindowState(
        width=1360,
        height=840,
        x=180,
        y=90,
        maximized=False,
        close_behavior="ask",
    )

    updated_behavior = store.set_close_behavior("minimize_to_tray")
    assert updated_behavior.close_behavior == "minimize_to_tray"
    assert store.load() == updated_behavior

    with pytest.raises(ValueError, match="Invalid desktop close behavior"):
        store.set_close_behavior("hide_forever")
