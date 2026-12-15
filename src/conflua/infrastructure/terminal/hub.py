from __future__ import annotations

import json
from collections import OrderedDict, deque
from collections.abc import Sequence
from contextlib import suppress
from dataclasses import dataclass, field, replace
from datetime import UTC, datetime
from queue import Empty, Full, Queue
from threading import Lock

from conflua.application.dto.terminal import TerminalActivityEvent
from conflua.application.errors.terminal import TerminalCapacityExceededError
from conflua.application.terminal.ports import TerminalEventSubscription, TerminalSubscription
from conflua.infrastructure.terminal.ansi import AnsiEventStreamRenderer, sanitize_event

MAX_SESSION_BYTES = 512 * 1024
MAX_SESSIONS = 64
SUBSCRIBER_QUEUE_SIZE = 256


def _utc_now_iso() -> str:
    return datetime.now(UTC).isoformat(timespec="milliseconds").replace("+00:00", "Z")


def _serialized_event_size(event: TerminalActivityEvent) -> int:
    return len(
        json.dumps(event.to_wire(), ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    )


class _Subscription:
    def __init__(
        self,
        hub: SessionTerminalHub,
        session_id: str,
        snapshot: bytes,
        *,
        renderer: AnsiEventStreamRenderer | None = None,
        queue_size: int = SUBSCRIBER_QUEUE_SIZE,
    ) -> None:
        self.initial_bytes = snapshot
        self._hub = hub
        self._session_id = session_id
        self._renderer = renderer or AnsiEventStreamRenderer()
        self._queue: Queue[bytes | None] = Queue(maxsize=queue_size)

    def get(self, timeout: float | None = None) -> bytes | None:
        frame = self._queue.get(timeout=timeout)
        if frame is None:
            self._queue.put_nowait(None)
        return frame

    def close(self) -> None:
        self._hub._unsubscribe_bytes(self._session_id, self)

    def publish(self, data: bytes) -> None:
        if not data:
            return
        try:
            self._queue.put_nowait(data)
        except Full:
            with suppress(Empty):
                self._queue.get_nowait()
            self._queue.put_nowait(data)

    def publish_event(self, event: TerminalActivityEvent) -> None:
        rendered = self._renderer.render_event(event)
        if rendered:
            self.publish(rendered)

    def finish(self) -> None:
        try:
            while True:
                self._queue.get_nowait()
        except Empty:
            self._queue.put_nowait(None)


class _EventSubscription:
    def __init__(
        self,
        hub: SessionTerminalHub,
        session_id: str,
        snapshot: tuple[TerminalActivityEvent, ...],
        *,
        queue_size: int = SUBSCRIBER_QUEUE_SIZE,
    ) -> None:
        self.initial_events = snapshot
        self._hub = hub
        self._session_id = session_id
        self._queue: Queue[TerminalActivityEvent | None] = Queue(maxsize=queue_size)

    def get(self, timeout: float | None = None) -> TerminalActivityEvent | None:
        event = self._queue.get(timeout=timeout)
        if event is None:
            self._queue.put_nowait(None)
        return event

    def close(self) -> None:
        self._hub._unsubscribe_events(self._session_id, self)

    def publish(self, event: TerminalActivityEvent) -> None:
        try:
            self._queue.put_nowait(event)
        except Full:
            with suppress(Empty):
                self._queue.get_nowait()
            self._queue.put_nowait(event)

    def finish(self) -> None:
        try:
            while True:
                self._queue.get_nowait()
        except Empty:
            self._queue.put_nowait(None)


@dataclass(frozen=True)
class _BufferEntry:
    byte_size: int
    event: TerminalActivityEvent | None = None
    raw_bytes: bytes | None = None


@dataclass
class _SessionBuffer:
    entries: deque[_BufferEntry] = field(default_factory=deque)
    byte_count: int = 0
    next_seq: int = 1
    has_live_data: bool = False
    bytes_subscribers: set[_Subscription] = field(default_factory=set)
    event_subscribers: set[_EventSubscription] = field(default_factory=set)

    @property
    def has_subscribers(self) -> bool:
        return bool(self.bytes_subscribers or self.event_subscribers)

    def append_entry(self, entry: _BufferEntry, *, max_bytes: int = MAX_SESSION_BYTES) -> None:
        self.entries.append(entry)
        self.byte_count += entry.byte_size
        while self.byte_count > max_bytes and self.entries:
            self.byte_count -= self.entries.popleft().byte_size

    def stamp_event(self, event: TerminalActivityEvent) -> tuple[TerminalActivityEvent, int]:
        sanitized = sanitize_event(event)
        seq = self.next_seq
        self.next_seq += 1
        ts = sanitized.ts or _utc_now_iso()
        stamped = replace(sanitized, seq=seq, ts=ts)
        return stamped, _serialized_event_size(stamped)


class SessionTerminalHub:
    def __init__(
        self,
        *,
        max_session_bytes: int = MAX_SESSION_BYTES,
        max_sessions: int = MAX_SESSIONS,
        subscriber_queue_size: int = SUBSCRIBER_QUEUE_SIZE,
    ) -> None:
        self._max_session_bytes = max_session_bytes
        self._max_sessions = max_sessions
        self._subscriber_queue_size = subscriber_queue_size
        self._lock = Lock()
        self._buffers: OrderedDict[str, _SessionBuffer] = OrderedDict()

    def _buffer(self, session_id: str) -> _SessionBuffer | None:
        buffer = self._buffers.get(session_id)
        if buffer is not None:
            self._buffers.move_to_end(session_id)
            return buffer
        if len(self._buffers) >= self._max_sessions:
            evict = next(
                (key for key, value in self._buffers.items() if not value.has_subscribers),
                None,
            )
            if evict is None:
                return None
            del self._buffers[evict]
        buffer = _SessionBuffer()
        self._buffers[session_id] = buffer
        return buffer

    def append_event(
        self, session_id: str, event: TerminalActivityEvent
    ) -> TerminalActivityEvent | None:
        with self._lock:
            buffer = self._buffer(session_id)
            if buffer is None:
                return None
            stamped, byte_size = buffer.stamp_event(event)
            buffer.append_entry(
                _BufferEntry(byte_size=byte_size, event=stamped),
                max_bytes=self._max_session_bytes,
            )
            buffer.has_live_data = True
            for event_sub in buffer.event_subscribers:
                event_sub.publish(stamped)
            for bytes_sub in buffer.bytes_subscribers:
                bytes_sub.publish_event(stamped)
            return stamped

    def append_events(
        self, session_id: str, events: Sequence[TerminalActivityEvent]
    ) -> tuple[TerminalActivityEvent, ...]:
        if not events:
            return ()
        with self._lock:
            buffer = self._buffer(session_id)
            if buffer is None:
                return ()
            stamped_events: list[TerminalActivityEvent] = []
            for event in events:
                stamped, byte_size = buffer.stamp_event(event)
                buffer.append_entry(
                    _BufferEntry(byte_size=byte_size, event=stamped),
                    max_bytes=self._max_session_bytes,
                )
                stamped_events.append(stamped)
            buffer.has_live_data = True
            for stamped in stamped_events:
                for event_sub in buffer.event_subscribers:
                    event_sub.publish(stamped)
                for bytes_sub in buffer.bytes_subscribers:
                    bytes_sub.publish_event(stamped)
            return tuple(stamped_events)

    def seed_events_if_empty(
        self, session_id: str, events: Sequence[TerminalActivityEvent]
    ) -> bool:
        if not events:
            return False
        with self._lock:
            buffer = self._buffer(session_id)
            if buffer is None or buffer.entries or buffer.has_live_data:
                return False
            for event in events:
                stamped, byte_size = buffer.stamp_event(event)
                buffer.append_entry(
                    _BufferEntry(byte_size=byte_size, event=stamped),
                    max_bytes=self._max_session_bytes,
                )
            retained = [entry.event for entry in buffer.entries if entry.event is not None]
            if not retained:
                return False
            for stamped in retained:
                for event_sub in buffer.event_subscribers:
                    event_sub.publish(stamped)
                for bytes_sub in buffer.bytes_subscribers:
                    bytes_sub.publish_event(stamped)
            return True

    def append(self, session_id: str, data: bytes) -> None:
        if not data:
            return
        data = data[-self._max_session_bytes :]
        with self._lock:
            buffer = self._buffer(session_id)
            if buffer is not None:
                buffer.append_entry(
                    _BufferEntry(byte_size=len(data), raw_bytes=data),
                    max_bytes=self._max_session_bytes,
                )
                buffer.has_live_data = True
                for subscriber in buffer.bytes_subscribers:
                    subscriber.publish(data)

    def seed_if_empty(self, session_id: str, data: bytes) -> bool:
        if not data:
            return False
        data = data[-self._max_session_bytes :]
        with self._lock:
            buffer = self._buffer(session_id)
            if buffer is None or buffer.entries or buffer.has_live_data:
                return False
            buffer.append_entry(
                _BufferEntry(byte_size=len(data), raw_bytes=data),
                max_bytes=self._max_session_bytes,
            )
            for subscriber in buffer.bytes_subscribers:
                subscriber.publish(data)
            return True

    def has_buffer(self, session_id: str) -> bool:
        with self._lock:
            buffer = self._buffers.get(session_id)
            if buffer is None:
                return False
            self._buffers.move_to_end(session_id)
            return bool(buffer.entries)

    def subscribe(self, session_id: str) -> TerminalSubscription:
        with self._lock:
            buffer = self._buffer(session_id)
            if buffer is None:
                raise TerminalCapacityExceededError()
            renderer = AnsiEventStreamRenderer()
            parts: list[bytes] = []
            for entry in buffer.entries:
                if entry.event is not None:
                    rendered = renderer.render_event(entry.event)
                    if rendered:
                        parts.append(rendered)
                elif entry.raw_bytes:
                    parts.append(entry.raw_bytes)
            subscription = _Subscription(
                self,
                session_id,
                b"".join(parts),
                renderer=renderer,
                queue_size=self._subscriber_queue_size,
            )
            buffer.bytes_subscribers.add(subscription)
            return subscription

    def subscribe_events(self, session_id: str) -> TerminalEventSubscription:
        with self._lock:
            buffer = self._buffer(session_id)
            if buffer is None:
                raise TerminalCapacityExceededError()
            snapshot = tuple(entry.event for entry in buffer.entries if entry.event is not None)
            subscription = _EventSubscription(
                self,
                session_id,
                snapshot,
                queue_size=self._subscriber_queue_size,
            )
            buffer.event_subscribers.add(subscription)
            return subscription

    def _unsubscribe_bytes(self, session_id: str, subscription: _Subscription) -> None:
        with self._lock:
            buffer = self._buffers.get(session_id)
            if buffer is not None and subscription in buffer.bytes_subscribers:
                buffer.bytes_subscribers.remove(subscription)
                subscription.finish()

    def _unsubscribe_events(self, session_id: str, subscription: _EventSubscription) -> None:
        with self._lock:
            buffer = self._buffers.get(session_id)
            if buffer is not None and subscription in buffer.event_subscribers:
                buffer.event_subscribers.remove(subscription)
                subscription.finish()

    def close_all(self) -> None:
        with self._lock:
            for buffer in self._buffers.values():
                for bytes_sub in buffer.bytes_subscribers:
                    bytes_sub.finish()
                buffer.bytes_subscribers.clear()
                for event_sub in buffer.event_subscribers:
                    event_sub.finish()
                buffer.event_subscribers.clear()
