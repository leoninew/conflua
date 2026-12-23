from __future__ import annotations

import json
import logging
import threading
from collections.abc import Mapping
from contextlib import suppress
from typing import Any

from conflua.bootstrap.desktop.host.events import REMOTE_ACCESS_UPDATED_EVENT_NAME

logger = logging.getLogger("conflua.desktop")

_REMOTE_ACCESS_UPDATED_SCRIPT = (
    "window.__confluaRemoteAccessUpdated && window.__confluaRemoteAccessUpdated()"
)


def format_pywebview_event_script(event_name: str, detail: Mapping[str, Any]) -> str:
    """Render the exact JavaScript snippet PyWebView historically evaluated."""
    if event_name == REMOTE_ACCESS_UPDATED_EVENT_NAME:
        return _REMOTE_ACCESS_UPDATED_SCRIPT
    payload = json.dumps(dict(detail), ensure_ascii=False)
    serialized_event_name = json.dumps(event_name)
    return f"window.dispatchEvent(new CustomEvent({serialized_event_name}, {{detail: {payload}}}))"


class PyWebViewEventSink:
    """DesktopUiEventSink implementation forwarding events via ``window.evaluate_js``."""

    def __init__(self, window: Any | None = None) -> None:
        self._lock = threading.Lock()
        self._window: Any | None = window

    def attach_window(self, window: Any | None) -> None:
        with self._lock:
            self._window = window

    def close(self) -> None:
        with self._lock:
            self._window = None

    def publish(self, event_name: str, detail: Mapping[str, Any]) -> None:
        with self._lock:
            window = self._window
        if window is None:
            return
        script = format_pywebview_event_script(event_name, detail)
        if event_name == REMOTE_ACCESS_UPDATED_EVENT_NAME:
            with suppress(Exception):
                window.evaluate_js(script)
            return
        try:
            window.evaluate_js(script)
        except Exception:
            logger.debug("Unable to push desktop update state to window", exc_info=True)
