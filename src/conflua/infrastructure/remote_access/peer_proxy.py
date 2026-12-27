from __future__ import annotations

import asyncio
import json
import re
import zlib
from collections.abc import AsyncIterator, Iterable, Iterator
from contextlib import asynccontextmanager, contextmanager
from http.cookiejar import CookieJar, DefaultCookiePolicy
from typing import Any, Literal
from urllib.parse import quote, unquote_to_bytes

import httpx2 as httpx
from websockets.asyncio.client import ClientConnection, connect
from websockets.typing import Origin

from conflua.application.dto.remote_peers import PeerError, RemotePeerTarget, normalize_peer_origin
from conflua.application.remote_access.peer_service import RemotePeerService
from conflua.infrastructure.remote_access.ws_transport import (
    connect_with_fallback,
    websocket_ssl_kwargs,
)

_ERROR_LIMIT = 16384
_STREAM_PATH = re.compile(r"channel/[^/]+/(?:event/stream|member/[^/]+/terminal/stream)")
_REQUEST_HEADERS = {
    b"accept",
    b"accept-language",
    b"content-type",
    b"content-length",
    b"content-encoding",
    b"range",
    b"if-range",
    b"if-match",
    b"if-none-match",
    b"if-modified-since",
    b"if-unmodified-since",
    b"x-request-id",
}
_RESPONSE_HEADERS = {
    b"content-type",
    b"content-length",
    b"content-encoding",
    b"content-language",
    b"content-disposition",
    b"content-range",
    b"accept-ranges",
    b"cache-control",
    b"etag",
    b"last-modified",
    b"retry-after",
    b"allow",
    b"x-request-id",
    b"x-content-type-options",
    b"content-security-policy",
}


def relay_headers(
    raw: Iterable[tuple[bytes, bytes]], *, response: bool
) -> list[tuple[bytes, bytes]]:
    headers = [(name.lower(), value) for name, value in raw]
    hop = {
        item.strip().lower()
        for name, value in headers
        if name == b"connection"
        for item in value.split(b",")
    }
    allowed = (_RESPONSE_HEADERS if response else _REQUEST_HEADERS) - hop
    return [(name, value) for name, value in headers if name in allowed]


def peer_url(
    target: RemotePeerTarget, path: str, query: bytes, *, websocket: bool = False
) -> httpx.URL:
    segments = path.removesuffix("/").split("/")
    if (
        any(segment in {"", ".", ".."} for segment in segments)
        or segments[0] in {"local", "lan", "gate"}
        or any(char in "%\\?#:;" or not char.isprintable() for char in path)
        or any(byte < 33 or byte > 126 or byte == 35 for byte in query)
        or (websocket and not _STREAM_PATH.fullmatch(path))
    ):
        raise PeerError(400, "invalid_proxy_path")
    origin = normalize_peer_origin(target.mode, target.base_url)
    url = httpx.URL(origin)
    if target.mode == "gate":
        parts = [
            item
            for item in query.split(b"&")
            if item and unquote_to_bytes(item.partition(b"=")[0]) != b"device"
        ]
        parts.append(b"device=" + target.server_device_id.encode("ascii"))
        query = b"&".join(parts)
    if websocket:
        url = url.copy_with(scheme="wss" if url.scheme == "https" else "ws")
    return url.copy_with(path="/api/" + quote(path, safe="/"), query=query or None)


def credential_cookie(target: RemotePeerTarget) -> str:
    if not target.grant_token or target.status != "authorized":
        raise PeerError(401, "grant_missing")
    name = (
        f"conflua_grant_{target.server_device_id}" if target.mode == "gate" else "conflua_lan_grant"
    )
    return f"{name}={target.grant_token}"


class _PeerSocketConnect(connect):
    def process_redirect(self, exc: Exception) -> Exception:
        return exc


def is_grant_error(body: bytes | bytearray, encoding: str = "identity") -> bool:
    if len(body) > _ERROR_LIMIT:
        return False
    try:
        if encoding in {"gzip", "deflate"}:
            decoder = zlib.decompressobj(31 if encoding == "gzip" else 15)
            body = decoder.decompress(body, _ERROR_LIMIT + 1)
            if not decoder.eof or len(body) > _ERROR_LIMIT:
                return False
        elif encoding != "identity":
            return False
        error = json.loads(body)
    except (ValueError, RecursionError, zlib.error):
        return False
    return isinstance(error, dict) and error.get("code") in ("grant_missing", "grant_revoked")


class RemotePeerProxy:
    def __init__(
        self, peers: RemotePeerService, *, transport: httpx.AsyncBaseTransport | None = None
    ) -> None:
        self.peers = peers
        self._http = httpx.AsyncClient(
            transport=transport,
            trust_env=False,
            follow_redirects=False,
            cookies=CookieJar(policy=DefaultCookiePolicy(allowed_domains=())),
            timeout=httpx.Timeout(30, connect=10),
        )
        self._active: set[asyncio.Task[Any]] = set()
        self._closing = False

    @contextmanager
    def operation(self) -> Iterator[None]:
        if self._closing:
            raise PeerError(503, "peer_proxy_closing")
        task = asyncio.current_task()
        assert task is not None
        self._active.add(task)
        try:
            yield
        finally:
            self._active.discard(task)

    async def aclose(self) -> None:
        self._closing = True
        tasks = tuple(self._active)
        for task in tasks:
            task.cancel()
        try:
            await asyncio.gather(*tasks, return_exceptions=True)
        finally:
            await self._http.aclose()

    def relay_response_headers(
        self, raw: Iterable[tuple[bytes, bytes]]
    ) -> list[tuple[bytes, bytes]]:
        return relay_headers(raw, response=True)

    def is_grant_error_body(self, body: bytes | bytearray, encoding: str = "identity") -> bool:
        return is_grant_error(body, encoding)

    async def revoke(self, target: RemotePeerTarget) -> None:
        try:
            await asyncio.to_thread(self.peers.mark_revoked, target)
        except PeerError as exc:
            if exc.code not in {"peer_not_found", "peer_credentials_changed"}:
                raise

    @asynccontextmanager
    async def http(
        self,
        target: RemotePeerTarget,
        method: str,
        path: str,
        query: bytes,
        headers: list[tuple[bytes, bytes]],
        content: AsyncIterator[bytes] | None,
    ) -> AsyncIterator[httpx.Response]:
        url = peer_url(target, path, query)
        forwarded = relay_headers(headers, response=False)
        forwarded.extend(
            [
                (b"origin", target.base_url.encode("ascii")),
                (b"cookie", credential_cookie(target).encode("ascii")),
                (b"accept-encoding", b"identity"),
            ]
        )
        if target.mode == "gate":
            forwarded.append((b"x-conflua-device", target.server_device_id.encode("ascii")))
        request = httpx.Request(method, url, headers=forwarded, content=content)
        try:
            upstream = await self._http.send(request, stream=True, follow_redirects=False)
        except httpx.TimeoutException:
            raise PeerError(504, "peer_timeout") from None
        except httpx.RequestError:
            raise PeerError(502, "peer_unavailable") from None
        try:
            yield upstream
        finally:
            await upstream.aclose()

    async def open_body(
        self, upstream: httpx.Response, target: RemotePeerTarget
    ) -> AsyncIterator[bytes]:
        chunks = upstream.aiter_raw()
        prefix = bytearray()
        try:
            first = await anext(chunks, None)
            if upstream.status_code == 401:
                while first is not None and len(prefix) + len(first) <= _ERROR_LIMIT:
                    prefix.extend(first)
                    first = await anext(chunks, None)
                encoding = upstream.headers.get("content-encoding", "identity").lower()
                if first is None and is_grant_error(prefix, encoding):
                    await self.revoke(target)
        except httpx.TimeoutException:
            raise PeerError(504, "peer_timeout") from None
        except httpx.RequestError:
            raise PeerError(502, "peer_unavailable") from None

        async def stream() -> AsyncIterator[bytes]:
            if prefix:
                yield bytes(prefix)
            if first is not None:
                yield first
            async for chunk in chunks:
                yield chunk

        return stream()

    @asynccontextmanager
    async def socket(
        self, target: RemotePeerTarget, path: str, query: bytes
    ) -> AsyncIterator[ClientConnection]:
        url = peer_url(target, path, query, websocket=True)
        headers = {"Cookie": credential_cookie(target)}
        if target.mode == "gate":
            headers["X-Conflua-Device"] = target.server_device_id

        def opener(url: str, *, proxy: Literal[True] | None) -> _PeerSocketConnect:
            return _PeerSocketConnect(
                url,
                origin=Origin(target.base_url),
                additional_headers=headers,
                proxy=proxy,
                max_size=16 * 1024 * 1024,
                open_timeout=10,
                close_timeout=2,
                **websocket_ssl_kwargs(url, proxy=proxy),
            )

        async with connect_with_fallback(
            str(url), opener, allow_proxy=target.mode == "gate"
        ) as socket:
            yield socket
