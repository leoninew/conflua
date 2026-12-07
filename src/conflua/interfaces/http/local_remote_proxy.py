from __future__ import annotations

import asyncio
from collections.abc import AsyncIterator
from contextlib import AsyncExitStack
from typing import Annotated

from fastapi import APIRouter, Depends, Request, WebSocket
from starlette.responses import StreamingResponse
from starlette.websockets import WebSocketDisconnect, WebSocketState
from websockets.asyncio.client import ClientConnection
from websockets.exceptions import ConnectionClosed, InvalidHandshake, InvalidStatus

from conflua.application.dto.remote_peers import PeerError, RemotePeerTarget
from conflua.infrastructure.remote_access.peer_proxy import (
    RemotePeerProxy,
    is_grant_error,
    relay_headers,
)
from conflua.interfaces.http.errors import error_json_response

router = APIRouter(prefix="/local/remote-proxy", tags=["local-remote-proxy"])
_ROUTE = "/{target_id}/api/{path:path}"
_DOCUMENT_POLICY = "sandbox; default-src 'none'; frame-ancestors 'none'"


async def _transfer_resources() -> AsyncIterator[AsyncExitStack]:
    async with AsyncExitStack() as resources:
        yield resources


@router.api_route(
    _ROUTE, methods=["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE"], include_in_schema=False
)
async def proxy_http(
    request: Request,
    target_id: str,
    path: str,
    resources: Annotated[AsyncExitStack, Depends(_transfer_resources)],
) -> StreamingResponse:
    proxy: RemotePeerProxy = request.app.state.remote_proxy
    if request.headers.get("service-worker") or request.headers.get("sec-fetch-dest") in {
        "script",
        "serviceworker",
        "sharedworker",
        "worker",
        "document",
        "iframe",
        "frame",
        "object",
        "embed",
    }:
        raise PeerError(403, "peer_resource_forbidden")
    resources.enter_context(proxy.operation())
    target = await asyncio.to_thread(proxy.peers.get_target, target_id)
    has_body = request.method not in {"GET", "HEAD"} or any(
        header in request.headers for header in ("content-length", "transfer-encoding")
    )
    upstream = await resources.enter_async_context(
        proxy.http(
            target,
            request.method,
            path,
            request.scope["query_string"],
            request.headers.raw,
            request.stream() if has_body else None,
        )
    )
    response = StreamingResponse(
        await proxy.open_body(upstream, target), status_code=upstream.status_code
    )
    response.raw_headers = relay_headers(upstream.headers.raw, response=True)
    response.headers.update(
        {
            "Cache-Control": "no-store",
            "X-Content-Type-Options": "nosniff",
            "Content-Security-Policy": _DOCUMENT_POLICY,
            "Cross-Origin-Resource-Policy": "same-origin",
        }
    )
    return response


def _wire_close_code(code: int) -> int:
    if (
        code in {1000, 1001, 1002, 1003, 1007, 1008, 1009, 1010, 1011, 1012, 1013, 1014}
        or 3000 <= code < 5000
    ):
        return code
    return 1011


async def _pump(
    local: WebSocket, upstream: ClientConnection, proxy: RemotePeerProxy, target: RemotePeerTarget
) -> None:
    async def from_local() -> None:
        while True:
            message = await local.receive()
            if message["type"] == "websocket.disconnect":
                await upstream.close(_wire_close_code(message.get("code", 1000)))
                return
            await upstream.send(
                message["text"] if message.get("text") is not None else message["bytes"]
            )

    async def from_peer() -> None:
        while True:
            frame = await upstream.recv()
            if isinstance(frame, str):
                await local.send_text(frame)
            else:
                await local.send_bytes(frame)

    tasks = [asyncio.create_task(from_peer()), asyncio.create_task(from_local())]
    try:
        done, _ = await asyncio.wait(tasks, return_when=asyncio.FIRST_COMPLETED)
        for task in tasks:
            if task in done:
                task.result()
    except ConnectionClosed as exc:
        code = _wire_close_code(exc.rcvd.code) if exc.rcvd else 1011
        reason = exc.rcvd.reason if exc.rcvd else "peer_disconnected"
        if code == 4401 and exc.rcvd_then_sent is not False:
            await proxy.revoke(target)
        if local.client_state != WebSocketState.DISCONNECTED:
            await local.close(code, reason)
    finally:
        for task in tasks:
            task.cancel()
        await asyncio.gather(*tasks, return_exceptions=True)


@router.websocket(_ROUTE)
async def proxy_websocket(websocket: WebSocket, target_id: str, path: str) -> None:
    proxy: RemotePeerProxy = websocket.app.state.remote_proxy
    try:
        with proxy.operation():
            target = await asyncio.to_thread(proxy.peers.get_target, target_id)
            async with proxy.socket(target, path, websocket.scope["query_string"]) as socket:
                await websocket.accept()
                await _pump(websocket, socket, proxy, target)
                return
    except PeerError as exc:
        if exc.status == 404 and "websocket.http.response" in websocket.scope.get("extensions", {}):
            await websocket.send_denial_response(error_json_response(websocket, 404, code=exc.code))
            return
        code, reason = {400: 4400, 401: 4401, 404: 4404}.get(exc.status, 1011), exc.code
    except WebSocketDisconnect:
        return
    except InvalidStatus as exc:
        if exc.response.status_code == 401:
            encoding = exc.response.headers.get("content-encoding", "identity").lower()
            if is_grant_error(exc.response.body, encoding):
                await proxy.revoke(target)
            code, reason = 4401, "peer_unauthorized"
        else:
            code, reason = 1011, "peer_handshake_failed"
    except (OSError, TimeoutError, InvalidHandshake):
        code, reason = 1011, "peer_unavailable"
    if websocket.application_state == WebSocketState.CONNECTING:
        await websocket.accept()
    await websocket.close(code, reason)
