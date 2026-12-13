from __future__ import annotations

import logging
from collections.abc import AsyncIterator, Callable
from contextlib import AbstractAsyncContextManager, AsyncExitStack, asynccontextmanager
from typing import Any, Literal, Protocol

import websockets.asyncio.client as ws_client
from websockets.asyncio.messages import Assembler
from websockets.exceptions import InvalidHandshake, InvalidProxy
from websockets.proxy import get_proxy, parse_proxy
from websockets.uri import parse_uri

from conflua.infrastructure.tls import create_client_ssl_context

logger = logging.getLogger("conflua.remote_access.tunnel")

ConnectFn = Callable[[str], AbstractAsyncContextManager[Any]]


class _TunnelClientConnection(ws_client.ClientConnection):
    """Guard against websockets calling connection_lost before connection_made."""

    def connection_lost(self, exc: Exception | None) -> None:
        if not hasattr(self, "recv_messages"):
            self.recv_messages = Assembler(self.max_queue_high, self.max_queue_low)
        super().connection_lost(exc)


def websocket_ssl_kwargs(url: str, *, proxy: Literal[True] | None) -> dict[str, Any]:
    uri = parse_uri(url)
    kwargs: dict[str, Any] = {}
    if uri.secure:
        kwargs["ssl"] = create_client_ssl_context()
    if proxy is True:
        resolved_proxy = get_proxy(uri)
        if resolved_proxy is not None and parse_proxy(resolved_proxy).scheme == "https":
            kwargs["proxy_ssl"] = create_client_ssl_context()
    return kwargs


def _open_ws_connection(url: str, *, proxy: Literal[True] | None) -> ws_client.connect:
    return ws_client.connect(
        url,
        ping_interval=None,
        ping_timeout=None,
        max_size=16 * 1024 * 1024,
        proxy=proxy,
        create_connection=_TunnelClientConnection,
        **websocket_ssl_kwargs(url, proxy=proxy),
    )


class SocketOpener(Protocol):
    def __call__(
        self, url: str, *, proxy: Literal[True] | None
    ) -> AbstractAsyncContextManager[ws_client.ClientConnection]: ...


@asynccontextmanager
async def connect_with_fallback(
    url: str, opener: SocketOpener, *, allow_proxy: bool = True
) -> AsyncIterator[ws_client.ClientConnection]:
    async with AsyncExitStack() as stack:
        if allow_proxy and get_proxy(parse_uri(url)) is not None:
            try:
                socket = await stack.enter_async_context(opener(url, proxy=True))
            except (OSError, TimeoutError, InvalidHandshake, InvalidProxy, ImportError) as exc:
                logger.warning(
                    "Remote tunnel proxy connection failed (%s); retrying direct connection",
                    type(exc).__name__,
                )
            else:
                yield socket
                return
        yield await stack.enter_async_context(opener(url, proxy=None))


def _default_connect(url: str) -> AbstractAsyncContextManager[Any]:
    return connect_with_fallback(url, _open_ws_connection)
