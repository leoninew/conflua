from __future__ import annotations

import asyncio
from collections.abc import Awaitable, Callable, MutableMapping, Sequence
from typing import Any
from urllib.parse import unquote

from conflua.infrastructure.remote_access.protocol import (
    MAX_CHUNK_BYTES,
    STREAM_WINDOW_BYTES,
    build_http_resp_body,
    build_http_resp_head,
    build_stream_reset,
    build_ws_close,
    build_ws_msg,
    build_ws_opened,
)

Scope = MutableMapping[str, Any]
Message = MutableMapping[str, Any]
Receive = Callable[[], Awaitable[Message]]
Send = Callable[[Message], Awaitable[None]]
ASGIApp = Callable[[Scope, Receive, Send], Awaitable[None]]
SendFrameFn = Callable[[bytes], Awaitable[None]]

_STRIPPED_RESPONSE_HEADERS = {
    b"set-cookie",
    b"connection",
    b"keep-alive",
    b"transfer-encoding",
    b"upgrade",
}


class StreamFlowWindow:
    def __init__(self, initial_bytes: int = STREAM_WINDOW_BYTES) -> None:
        self._available = max(0, initial_bytes)
        self._closed = False
        self._updated = asyncio.Event()
        if self._available > 0:
            self._updated.set()

    @property
    def available(self) -> int:
        return self._available

    def replenish(self, delta_bytes: int) -> None:
        if delta_bytes <= 0 or self._closed:
            return
        self._available += delta_bytes
        self._updated.set()

    def close(self) -> None:
        self._closed = True
        self._updated.set()

    async def acquire(self, requested_bytes: int) -> int:
        if requested_bytes <= 0:
            return 0
        while not self._closed:
            if self._available > 0:
                granted = min(requested_bytes, self._available)
                self._available -= granted
                if self._available == 0:
                    self._updated.clear()
                return granted
            self._updated.clear()
            await self._updated.wait()
        raise asyncio.CancelledError("Stream flow window closed")


def _encode_asgi_headers(raw_headers: Sequence[Sequence[str]] | None) -> list[tuple[bytes, bytes]]:
    if not raw_headers:
        return []
    encoded: list[tuple[bytes, bytes]] = []
    for entry in raw_headers:
        if len(entry) != 2:
            continue
        name, value = entry[0], entry[1]
        if not isinstance(name, str) or not isinstance(value, str):
            continue
        encoded.append((name.lower().encode("latin-1"), value.encode("latin-1")))
    return encoded


def _decode_response_headers(raw_headers: Sequence[tuple[bytes, bytes]]) -> list[list[str]]:
    headers: list[list[str]] = []
    for name, value in raw_headers:
        lower = name.lower()
        if lower in _STRIPPED_RESPONSE_HEADERS:
            continue
        headers.append([name.decode("latin-1"), value.decode("latin-1")])
    return headers


def build_http_scope(
    *,
    method: str,
    path: str,
    query: str,
    headers: Sequence[Sequence[str]] | None,
) -> Scope:
    raw_path = path.encode("ascii", errors="ignore")
    return {
        "type": "http",
        "asgi": {"version": "3.0", "spec_version": "2.3"},
        "http_version": "1.1",
        "method": method.upper(),
        "scheme": "https",
        "path": unquote(path),
        "raw_path": raw_path,
        "query_string": query.encode("ascii", errors="ignore"),
        "root_path": "",
        "headers": _encode_asgi_headers(headers),
        "client": ("127.0.0.1", 0),
        "server": ("conflua.remote", 443),
        "conflua_remote": True,
    }


def build_websocket_scope(
    *,
    path: str,
    query: str,
    headers: Sequence[Sequence[str]] | None,
) -> Scope:
    raw_path = path.encode("ascii", errors="ignore")
    return {
        "type": "websocket",
        "asgi": {"version": "3.0", "spec_version": "2.1"},
        "http_version": "1.1",
        "scheme": "wss",
        "path": unquote(path),
        "raw_path": raw_path,
        "query_string": query.encode("ascii", errors="ignore"),
        "root_path": "",
        "headers": _encode_asgi_headers(headers),
        "client": ("127.0.0.1", 0),
        "server": ("conflua.remote", 443),
        "subprotocols": [],
        "conflua_remote": True,
    }


async def dispatch_http_stream(
    app: ASGIApp,
    *,
    stream_id: int,
    grant_id: str,
    scope: Scope,
    receive_queue: asyncio.Queue[Message],
    send_frame: SendFrameFn,
    flow_window: StreamFlowWindow,
    max_chunk_bytes: int = MAX_CHUNK_BYTES,
) -> None:
    response_started = False
    response_finished = False

    async def receive() -> Message:
        return await receive_queue.get()

    async def send(message: Message) -> None:
        nonlocal response_started, response_finished
        msg_type = message["type"]
        if msg_type == "http.response.start":
            response_started = True
            headers = _decode_response_headers(message.get("headers") or [])
            await send_frame(
                build_http_resp_head(
                    stream_id,
                    status=int(message["status"]),
                    grant_id=grant_id,
                    headers=headers,
                )
            )
            return

        if msg_type == "http.response.body":
            body = bytes(message.get("body") or b"")
            more_body = bool(message.get("more_body", False))
            if not body:
                if not more_body and not response_finished:
                    response_finished = True
                    await send_frame(build_http_resp_body(stream_id, b"", fin=True))
                return

            offset = 0
            total = len(body)
            while offset < total:
                slice_limit = min(max_chunk_bytes, total - offset)
                granted = await flow_window.acquire(slice_limit)
                chunk = body[offset : offset + granted]
                offset += granted
                is_final = offset >= total and not more_body
                if is_final:
                    response_finished = True
                await send_frame(build_http_resp_body(stream_id, chunk, fin=is_final))

    try:
        await app(scope, receive, send)
        if response_started and not response_finished:
            response_finished = True
            await send_frame(build_http_resp_body(stream_id, b"", fin=True))
        elif not response_started:
            await send_frame(
                build_stream_reset(
                    stream_id,
                    code="upstream_timeout",
                    reason="Upstream ASGI app closed without sending a response",
                )
            )
    except asyncio.CancelledError:
        raise
    except Exception:
        if not response_finished:
            await send_frame(
                build_stream_reset(
                    stream_id,
                    code="upstream_timeout",
                    reason="Upstream ASGI handler failed",
                )
            )
    finally:
        flow_window.close()


async def dispatch_websocket_stream(
    app: ASGIApp,
    *,
    stream_id: int,
    grant_id: str,
    scope: Scope,
    receive_queue: asyncio.Queue[Message],
    send_frame: SendFrameFn,
) -> None:
    accepted = False
    closed = False

    async def receive() -> Message:
        return await receive_queue.get()

    async def send(message: Message) -> None:
        nonlocal accepted, closed
        msg_type = message["type"]
        if msg_type == "websocket.accept":
            accepted = True
            await send_frame(build_ws_opened(stream_id, grant_id=grant_id))
            return
        if msg_type == "websocket.send":
            raw_bytes = message.get("bytes")
            if raw_bytes is not None:
                await send_frame(build_ws_msg(stream_id, bytes(raw_bytes), binary=True))
                return
            text = message.get("text")
            if text is not None:
                await send_frame(build_ws_msg(stream_id, str(text), binary=False))
            return
        if msg_type == "websocket.close":
            closed = True
            code = int(message.get("code", 1000))
            reason = str(message.get("reason") or "")
            await send_frame(build_ws_close(stream_id, code=code, reason=reason))

    try:
        await app(scope, receive, send)
        if accepted and not closed:
            closed = True
            await send_frame(build_ws_close(stream_id, code=1000, reason=""))
        elif not accepted and not closed:
            closed = True
            await send_frame(build_ws_close(stream_id, code=1008, reason="WebSocket rejected"))
    except asyncio.CancelledError:
        raise
    except Exception:
        if not closed:
            await send_frame(
                build_stream_reset(
                    stream_id,
                    code="upstream_timeout",
                    reason="Upstream WebSocket handler failed",
                )
            )
