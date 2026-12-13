from __future__ import annotations

import asyncio
import contextlib
import logging
from collections.abc import Awaitable, Callable
from dataclasses import dataclass
from functools import partial
from typing import TYPE_CHECKING, Any, Literal, Protocol

from conflua.application.dto.remote_access import RemoteInstanceConfig
from conflua.infrastructure.remote_access.asgi_dispatch import (
    ASGIApp,
    Message,
    StreamFlowWindow,
    build_http_scope,
    build_websocket_scope,
    dispatch_http_stream,
    dispatch_websocket_stream,
)
from conflua.infrastructure.remote_access.protocol import (
    Frame,
    ProtocolError,
    build_grant_revoked,
    build_stream_reset,
    build_stream_window,
    decode_json_payload,
)

if TYPE_CHECKING:
    from conflua.application.remote_access.service import RemoteAccessService

logger = logging.getLogger("conflua.remote_access.tunnel")


class _FrameHandlerSpawner(Protocol):
    def __call__(self, coro: Any, *, frame: Frame) -> asyncio.Task[None] | None: ...


@dataclass
class _ActiveStream:
    stream_id: int
    grant_id: str
    kind: str
    receive_queue: asyncio.Queue[Message]
    flow_window: StreamFlowWindow | None
    task: asyncio.Task[None]
    received_bytes: int = 0


@dataclass
class _PendingStream:
    stream_id: int
    kind: str
    receive_queue: asyncio.Queue[Message]
    flow_window: StreamFlowWindow | None
    task: asyncio.Task[None] | None = None
    received_bytes: int = 0


class TunnelStreamMux:
    """Manages HTTP and WebSocket stream lifecycles multiplexed over a tunnel session."""

    def __init__(
        self,
        app: ASGIApp,
        service: RemoteAccessService,
        *,
        enqueue_frame: Callable[[Literal["control", "data"], bytes], Awaitable[None]],
        enqueue_priority_frame: Callable[[bytes], Awaitable[None]],
        spawn_handler: _FrameHandlerSpawner,
        max_concurrent_streams: int,
        stream_window_bytes: int,
        max_chunk_bytes: int,
    ) -> None:
        self._app = app
        self._service = service
        self._enqueue_frame = enqueue_frame
        self._enqueue_priority_frame = enqueue_priority_frame
        self._spawn_handler = spawn_handler
        self._max_concurrent_streams = max_concurrent_streams
        self._stream_window_bytes = stream_window_bytes
        self._max_chunk_bytes = max_chunk_bytes

        self.streams: dict[int, _ActiveStream] = {}
        self.pending_streams: dict[int, _PendingStream] = {}
        self.grant_streams: dict[str, set[int]] = {}

    async def _begin_open_stream(
        self,
        frame: Frame,
        *,
        kind: str,
        initial_message: Message | None,
        with_flow_window: bool,
        finish_fn: Callable[[_PendingStream, dict[str, Any]], Awaitable[None]],
    ) -> None:
        stream_id = frame.stream_id
        if stream_id <= 0:
            return
        payload = decode_json_payload(frame)
        await self.cancel_pending_stream(stream_id)
        active_count = len(self.streams) + len(self.pending_streams)
        if stream_id not in self.streams and active_count >= self._max_concurrent_streams:
            await self._enqueue_frame(
                "data",
                build_stream_reset(
                    stream_id,
                    code="upstream_timeout",
                    reason="Maximum concurrent streams reached",
                ),
            )
            return

        receive_queue: asyncio.Queue[Message] = asyncio.Queue()
        if initial_message is not None:
            receive_queue.put_nowait(initial_message)
        flow_window = StreamFlowWindow(self._stream_window_bytes) if with_flow_window else None
        pending = _PendingStream(
            stream_id=stream_id,
            kind=kind,
            receive_queue=receive_queue,
            flow_window=flow_window,
        )
        self.pending_streams[stream_id] = pending
        task = self._spawn_handler(finish_fn(pending, payload), frame=frame)
        if task is None:
            self.pending_streams.pop(stream_id, None)
            if flow_window is not None:
                flow_window.close()
            await self._enqueue_frame(
                "data",
                build_stream_reset(
                    stream_id,
                    code="upstream_timeout",
                    reason="Too many concurrent requests",
                ),
            )
            return
        pending.task = task

    async def open_http_stream(self, frame: Frame, config: RemoteInstanceConfig) -> None:
        initial: Message | None = (
            {"type": "http.request", "body": b"", "more_body": False} if frame.is_fin else None
        )
        await self._begin_open_stream(
            frame,
            kind="http",
            initial_message=initial,
            with_flow_window=True,
            finish_fn=lambda pending, payload: self._finish_open_http_stream(
                pending, payload, config
            ),
        )

    async def _finish_open_http_stream(
        self,
        pending: _PendingStream,
        payload: dict[str, Any],
        config: RemoteInstanceConfig,
    ) -> None:
        stream_id = pending.stream_id
        transferred = False
        try:
            grant_token = str(payload.get("grantToken") or "")
            grant = await asyncio.to_thread(
                self._service.verify_grant_token, config.server_device_id, grant_token
            )
            if self.pending_streams.get(stream_id) is not pending:
                return
            self.pending_streams.pop(stream_id, None)
            if grant is None:
                await self._enqueue_frame(
                    "data",
                    build_stream_reset(
                        stream_id,
                        code="grant_revoked",
                        reason="Device authorization revoked or missing",
                    ),
                )
                return

            method = str(payload.get("method") or "GET")
            path = str(payload.get("path") or "/")
            query = str(payload.get("query") or "")
            headers = payload.get("headers")
            scope = build_http_scope(
                method=method,
                path=path,
                query=query,
                headers=headers if isinstance(headers, list) else None,
            )
            assert pending.flow_window is not None
            task = asyncio.create_task(
                dispatch_http_stream(
                    self._app,
                    stream_id=stream_id,
                    grant_id=grant.grant_id,
                    scope=scope,
                    receive_queue=pending.receive_queue,
                    send_frame=self._enqueue_priority_frame,
                    flow_window=pending.flow_window,
                    max_chunk_bytes=self._max_chunk_bytes,
                )
            )
            self.register_stream(
                _ActiveStream(
                    stream_id=stream_id,
                    grant_id=grant.grant_id,
                    kind="http",
                    receive_queue=pending.receive_queue,
                    flow_window=pending.flow_window,
                    task=task,
                    received_bytes=pending.received_bytes,
                )
            )
            transferred = True
        finally:
            if self.pending_streams.get(stream_id) is pending:
                self.pending_streams.pop(stream_id, None)
            if not transferred and pending.flow_window is not None:
                pending.flow_window.close()

    async def feed_http_body(self, frame: Frame) -> None:
        active: _ActiveStream | _PendingStream | None = self.streams.get(
            frame.stream_id
        ) or self.pending_streams.get(frame.stream_id)
        if active is None or active.kind != "http":
            return
        await active.receive_queue.put(
            {
                "type": "http.request",
                "body": frame.payload,
                "more_body": not frame.is_fin,
            }
        )
        active.received_bytes += len(frame.payload)
        if not frame.is_fin and active.received_bytes >= self._max_chunk_bytes:
            delta = active.received_bytes
            active.received_bytes = 0
            await self._enqueue_frame("control", build_stream_window(frame.stream_id, delta))

    async def open_ws_stream(self, frame: Frame, config: RemoteInstanceConfig) -> None:
        await self._begin_open_stream(
            frame,
            kind="ws",
            initial_message={"type": "websocket.connect"},
            with_flow_window=False,
            finish_fn=lambda pending, payload: self._finish_open_ws_stream(
                pending, payload, config
            ),
        )

    async def _finish_open_ws_stream(
        self,
        pending: _PendingStream,
        payload: dict[str, Any],
        config: RemoteInstanceConfig,
    ) -> None:
        stream_id = pending.stream_id
        try:
            grant_token = str(payload.get("grantToken") or "")
            grant = await asyncio.to_thread(
                self._service.verify_grant_token, config.server_device_id, grant_token
            )
            if self.pending_streams.get(stream_id) is not pending:
                return
            self.pending_streams.pop(stream_id, None)
            if grant is None:
                await self._enqueue_frame(
                    "data",
                    build_stream_reset(
                        stream_id,
                        code="grant_revoked",
                        reason="Device authorization revoked or missing",
                    ),
                )
                return

            path = str(payload.get("path") or "/")
            query = str(payload.get("query") or "")
            headers = payload.get("headers")
            scope = build_websocket_scope(
                path=path,
                query=query,
                headers=headers if isinstance(headers, list) else None,
            )
            task = asyncio.create_task(
                dispatch_websocket_stream(
                    self._app,
                    stream_id=stream_id,
                    grant_id=grant.grant_id,
                    scope=scope,
                    receive_queue=pending.receive_queue,
                    send_frame=self._enqueue_priority_frame,
                )
            )
            self.register_stream(
                _ActiveStream(
                    stream_id=stream_id,
                    grant_id=grant.grant_id,
                    kind="ws",
                    receive_queue=pending.receive_queue,
                    flow_window=None,
                    task=task,
                )
            )
        finally:
            if self.pending_streams.get(stream_id) is pending:
                self.pending_streams.pop(stream_id, None)

    async def feed_ws_msg(self, frame: Frame) -> None:
        active: _ActiveStream | _PendingStream | None = self.streams.get(
            frame.stream_id
        ) or self.pending_streams.get(frame.stream_id)
        if active is None or active.kind != "ws":
            return
        if frame.is_binary:
            await active.receive_queue.put({"type": "websocket.receive", "bytes": frame.payload})
        else:
            await active.receive_queue.put(
                {
                    "type": "websocket.receive",
                    "text": frame.payload.decode("utf-8", errors="replace"),
                }
            )

    async def feed_ws_close(self, frame: Frame) -> None:
        active: _ActiveStream | _PendingStream | None = self.streams.get(
            frame.stream_id
        ) or self.pending_streams.get(frame.stream_id)
        if active is None or active.kind != "ws":
            return
        code = 1000
        if frame.payload:
            with contextlib.suppress(ProtocolError, ValueError, TypeError):
                payload = decode_json_payload(frame)
                code = int(payload.get("code") or 1000)
        await active.receive_queue.put({"type": "websocket.disconnect", "code": code})

    def replenish_window(self, stream_id: int, delta: int) -> None:
        active: _ActiveStream | _PendingStream | None = self.streams.get(
            stream_id
        ) or self.pending_streams.get(stream_id)
        if active is not None and active.flow_window is not None:
            active.flow_window.replenish(delta)

    def register_stream(self, stream: _ActiveStream) -> None:
        existing = self.streams.get(stream.stream_id)
        if existing is not None and existing is not stream:
            logger.warning(
                "Replacing existing tunnel stream_id=%s (old kind=%s, new kind=%s)",
                stream.stream_id,
                existing.kind,
                stream.kind,
            )
            self._detach_and_cancel_stream(existing)
        self.streams[stream.stream_id] = stream
        self.grant_streams.setdefault(stream.grant_id, set()).add(stream.stream_id)
        stream.task.add_done_callback(partial(self._on_stream_done, stream))

    def _detach_and_cancel_stream(self, stream: _ActiveStream) -> None:
        if self.streams.get(stream.stream_id) is stream:
            self.streams.pop(stream.stream_id, None)
        bucket = self.grant_streams.get(stream.grant_id)
        if bucket is not None:
            bucket.discard(stream.stream_id)
            if not bucket:
                self.grant_streams.pop(stream.grant_id, None)
        if stream.kind == "http":
            with contextlib.suppress(Exception):
                stream.receive_queue.put_nowait({"type": "http.disconnect"})
        else:
            with contextlib.suppress(Exception):
                stream.receive_queue.put_nowait({"type": "websocket.disconnect", "code": 1008})
        if stream.flow_window is not None:
            stream.flow_window.close()
        if not stream.task.done():
            stream.task.cancel()

    def _on_stream_done(self, stream: _ActiveStream, _task: asyncio.Task[None]) -> None:
        if self.streams.get(stream.stream_id) is stream:
            self._cleanup_stream(stream.stream_id)

    def _cleanup_stream(self, stream_id: int) -> None:
        stream = self.streams.pop(stream_id, None)
        if stream is None:
            return
        if stream.flow_window is not None:
            stream.flow_window.close()
        bucket = self.grant_streams.get(stream.grant_id)
        if bucket is not None:
            bucket.discard(stream_id)
            if not bucket:
                self.grant_streams.pop(stream.grant_id, None)

    async def cancel_pending_stream(self, stream_id: int) -> None:
        pending = self.pending_streams.pop(stream_id, None)
        if pending is None:
            return
        if pending.flow_window is not None:
            pending.flow_window.close()
        if pending.task is not None and not pending.task.done():
            pending.task.cancel()
            with contextlib.suppress(asyncio.CancelledError, Exception):
                await pending.task

    async def cancel_stream(
        self,
        stream_id: int,
        *,
        send_reset: bool,
        code: str = "grant_revoked",
        reason: str = "",
    ) -> None:
        stream = self.streams.get(stream_id)
        if stream is None:
            return
        if stream.kind == "http":
            with contextlib.suppress(Exception):
                stream.receive_queue.put_nowait({"type": "http.disconnect"})
        else:
            with contextlib.suppress(Exception):
                stream.receive_queue.put_nowait({"type": "websocket.disconnect", "code": 1008})
        if stream.flow_window is not None:
            stream.flow_window.close()
        if not stream.task.done():
            stream.task.cancel()
            with contextlib.suppress(asyncio.CancelledError, Exception):
                await stream.task
        if self.streams.get(stream_id) is stream:
            self._cleanup_stream(stream_id)
        if send_reset:
            await self._enqueue_frame(
                "data", build_stream_reset(stream_id, code=code, reason=reason)
            )

    async def revoke_grant_streams(self, grant_id: str) -> None:
        stream_ids = list(self.grant_streams.get(grant_id, ()))
        for stream_id in stream_ids:
            await self.cancel_stream(
                stream_id,
                send_reset=True,
                code="grant_revoked",
                reason="Device authorization revoked",
            )
        await self._enqueue_frame("control", build_grant_revoked(grant_id))

    async def cancel_all_streams(self, *, code: str, reason: str) -> None:
        pending_ids = list(self.pending_streams.keys())
        for stream_id in pending_ids:
            await self.cancel_pending_stream(stream_id)
        stream_ids = list(self.streams.keys())
        for stream_id in stream_ids:
            await self.cancel_stream(
                stream_id,
                send_reset=False,
                code=code,
                reason=reason,
            )
