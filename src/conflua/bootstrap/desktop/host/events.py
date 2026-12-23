from __future__ import annotations

import asyncio
import json
import logging
import threading
from collections.abc import AsyncIterator, Mapping
from contextlib import suppress
from dataclasses import dataclass
from typing import Any, Protocol, runtime_checkable

logger = logging.getLogger("conflua.desktop")

APP_UPDATE_EVENT_NAME = "conflua-app-update-state"
REMOTE_ACCESS_UPDATED_EVENT_NAME = "conflua-remote-access-updated"
_REMOTE_ACCESS_UPDATED_SCRIPT = (
    "window.__confluaRemoteAccessUpdated && window.__confluaRemoteAccessUpdated()"
)
_SSE_QUEUE_MAXSIZE = 128
_SSE_KEEPALIVE_SECONDS = 15.0


@dataclass(frozen=True)
class DesktopUiEvent:
    event: str
    detail: dict[str, Any]


@runtime_checkable
class DesktopUiEventSink(Protocol):
    def publish(self, event_name: str, detail: Mapping[str, Any]) -> None: ...


class NullDesktopEventSink:
    """No-op event sink used when no UI consumer is attached."""

    def publish(self, event_name: str, detail: Mapping[str, Any]) -> None:
        del event_name, detail


class _LegacyEvaluateJsEventSink:
    """Minimal duck-typed adapter for callers passing a window with ``evaluate_js``."""

    def __init__(self, window: Any) -> None:
        self._window = window

    def publish(self, event_name: str, detail: Mapping[str, Any]) -> None:
        script = (
            _REMOTE_ACCESS_UPDATED_SCRIPT
            if event_name == REMOTE_ACCESS_UPDATED_EVENT_NAME
            else (
                f"window.dispatchEvent(new CustomEvent({json.dumps(event_name)}, "
                f"{{detail: {json.dumps(dict(detail), ensure_ascii=False)}}}))"
            )
        )
        try:
            self._window.evaluate_js(script)
        except Exception:
            logger.debug("Unable to push desktop UI event %s to window", event_name, exc_info=True)


def wrap_window_event_sink(window: Any | None) -> DesktopUiEventSink | None:
    if window is None:
        return None
    return _LegacyEvaluateJsEventSink(window)


def format_desktop_sse_frame(event: DesktopUiEvent) -> str:
    payload = json.dumps(event.detail, ensure_ascii=False, separators=(",", ":"))
    return f"event: {event.event}\ndata: {payload}\n\n"


class SseDesktopEventBus:
    """Thread-safe in-process pub/sub event bus powering ``GET /local/desktop/events``."""

    def __init__(
        self,
        *,
        queue_maxsize: int = _SSE_QUEUE_MAXSIZE,
        keepalive_seconds: float = _SSE_KEEPALIVE_SECONDS,
    ) -> None:
        self._lock = threading.Lock()
        self._closed = False
        self._queue_maxsize = max(1, queue_maxsize)
        self._keepalive_seconds = max(0.05, keepalive_seconds)
        self._subscribers: list[
            tuple[asyncio.AbstractEventLoop, asyncio.Queue[DesktopUiEvent | None]]
        ] = []

    def publish(self, event_name: str, detail: Mapping[str, Any]) -> None:
        event = DesktopUiEvent(event=event_name, detail=dict(detail))
        with self._lock:
            if self._closed:
                return
            subscribers = list(self._subscribers)
        for loop, queue in subscribers:
            if loop.is_closed():
                continue
            with suppress(RuntimeError):
                loop.call_soon_threadsafe(self._enqueue_drop_oldest, queue, event)

    def close(self) -> None:
        with self._lock:
            if self._closed:
                return
            self._closed = True
            subscribers = list(self._subscribers)
            self._subscribers.clear()
        for loop, queue in subscribers:
            if loop.is_closed():
                continue
            with suppress(RuntimeError):
                loop.call_soon_threadsafe(self._enqueue_drop_oldest, queue, None)

    async def subscribe(self) -> AsyncIterator[str]:
        loop = asyncio.get_running_loop()
        queue: asyncio.Queue[DesktopUiEvent | None] = asyncio.Queue(maxsize=self._queue_maxsize)
        subscriber = (loop, queue)
        with self._lock:
            if self._closed:
                return
            self._subscribers.append(subscriber)
        try:
            yield ": connected\n\n"
            while True:
                try:
                    item = await asyncio.wait_for(queue.get(), timeout=self._keepalive_seconds)
                except TimeoutError:
                    yield ": ping\n\n"
                    continue
                if item is None:
                    return
                yield format_desktop_sse_frame(item)
        finally:
            with self._lock, suppress(ValueError):
                self._subscribers.remove(subscriber)

    @staticmethod
    def _enqueue_drop_oldest(
        queue: asyncio.Queue[DesktopUiEvent | None],
        item: DesktopUiEvent | None,
    ) -> None:
        if queue.full():
            with suppress(asyncio.QueueEmpty):
                queue.get_nowait()
        with suppress(asyncio.QueueFull):
            queue.put_nowait(item)
