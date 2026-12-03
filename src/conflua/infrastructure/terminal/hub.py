from __future__ import annotations

from collections import OrderedDict, deque
from contextlib import suppress
from dataclasses import dataclass, field
from queue import Empty, Full, Queue
from threading import Lock

from conflua.application.errors.terminal import TerminalCapacityExceededError
from conflua.application.terminal.ports import TerminalSubscription

MAX_SESSION_BYTES = 512 * 1024
MAX_SESSIONS = 64
SUBSCRIBER_QUEUE_SIZE = 256


class _Subscription:
    def __init__(
        self,
        hub: SessionTerminalHub,
        session_id: str,
        snapshot: bytes,
        *,
        queue_size: int = SUBSCRIBER_QUEUE_SIZE,
    ) -> None:
        self.initial_bytes = snapshot
        self._hub = hub
        self._session_id = session_id
        self._queue: Queue[bytes | None] = Queue(maxsize=queue_size)

    def get(self, timeout: float | None = None) -> bytes | None:
        frame = self._queue.get(timeout=timeout)
        if frame is None:
            self._queue.put_nowait(None)
        return frame

    def close(self) -> None:
        self._hub._unsubscribe(self._session_id, self)

    def publish(self, data: bytes) -> None:
        try:
            self._queue.put_nowait(data)
        except Full:
            with suppress(Empty):
                self._queue.get_nowait()
            self._queue.put_nowait(data)

    def finish(self) -> None:
        try:
            while True:
                self._queue.get_nowait()
        except Empty:
            self._queue.put_nowait(None)


@dataclass
class _SessionBuffer:
    chunks: deque[bytes] = field(default_factory=deque)
    byte_count: int = 0
    has_live_data: bool = False
    subscribers: set[_Subscription] = field(default_factory=set)

    def append(self, data: bytes, *, max_bytes: int = MAX_SESSION_BYTES) -> None:
        self.chunks.append(data)
        self.byte_count += len(data)
        while self.byte_count > max_bytes:
            self.byte_count -= len(self.chunks.popleft())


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
                (key for key, value in self._buffers.items() if not value.subscribers), None
            )
            if evict is None:
                return None
            del self._buffers[evict]
        buffer = _SessionBuffer()
        self._buffers[session_id] = buffer
        return buffer

    def append(self, session_id: str, data: bytes) -> None:
        if not data:
            return
        data = data[-self._max_session_bytes :]
        with self._lock:
            buffer = self._buffer(session_id)
            if buffer is not None:
                buffer.append(data, max_bytes=self._max_session_bytes)
                buffer.has_live_data = True
                for subscriber in buffer.subscribers:
                    subscriber.publish(data)

    def seed_if_empty(self, session_id: str, data: bytes) -> bool:
        if not data:
            return False
        data = data[-self._max_session_bytes :]
        with self._lock:
            buffer = self._buffer(session_id)
            if buffer is None or buffer.chunks or buffer.has_live_data:
                return False
            buffer.append(data, max_bytes=self._max_session_bytes)
            for subscriber in buffer.subscribers:
                subscriber.publish(data)
            return True

    def has_buffer(self, session_id: str) -> bool:
        with self._lock:
            buffer = self._buffers.get(session_id)
            if buffer is None:
                return False
            self._buffers.move_to_end(session_id)
            return bool(buffer.chunks)

    def subscribe(self, session_id: str) -> TerminalSubscription:
        with self._lock:
            buffer = self._buffer(session_id)
            if buffer is None:
                raise TerminalCapacityExceededError()
            subscription = _Subscription(
                self,
                session_id,
                b"".join(buffer.chunks),
                queue_size=self._subscriber_queue_size,
            )
            buffer.subscribers.add(subscription)
            return subscription

    def _unsubscribe(self, session_id: str, subscription: _Subscription) -> None:
        with self._lock:
            buffer = self._buffers.get(session_id)
            if buffer is not None and subscription in buffer.subscribers:
                buffer.subscribers.remove(subscription)
                subscription.finish()

    def close_all(self) -> None:
        with self._lock:
            for buffer in self._buffers.values():
                for subscriber in buffer.subscribers:
                    subscriber.finish()
                buffer.subscribers.clear()
