import asyncio
import json
from collections.abc import MutableMapping
from typing import Any

import pytest
from fastapi import FastAPI, Request, Response, WebSocket, WebSocketDisconnect

from conflua.infrastructure.remote_access.asgi_dispatch import (
    StreamFlowWindow,
    build_http_scope,
    build_websocket_scope,
    dispatch_http_stream,
    dispatch_websocket_stream,
)
from conflua.infrastructure.remote_access.protocol import (
    FrameType,
    decode_frame,
    decode_json_payload,
)


def _build_test_fastapi() -> FastAPI:
    app = FastAPI()

    @app.get("/api/ping")
    async def ping(q: str = "") -> Response:
        response = Response(
            content=json.dumps({"ok": True, "q": q}),
            media_type="application/json",
            headers={"X-Conflua-Active-Agents": "1"},
        )
        response.set_cookie("session", "should-be-stripped")
        return response

    @app.post("/api/upload")
    async def upload(request: Request) -> dict[str, int]:
        body = await request.body()
        return {"size": len(body)}

    @app.get("/api/large")
    async def large() -> Response:
        payload = b"A" * 200_000
        return Response(content=payload, media_type="application/octet-stream")

    @app.websocket("/api/ws/echo")
    async def ws_echo(websocket: WebSocket) -> None:
        await websocket.accept()
        try:
            while True:
                message = await websocket.receive()
                if message["type"] == "websocket.disconnect":
                    break
                if "text" in message and message["text"] is not None:
                    await websocket.send_text(f"echo:{message['text']}")
                elif "bytes" in message and message["bytes"] is not None:
                    await websocket.send_bytes(b"bin:" + message["bytes"])
        except WebSocketDisconnect:
            pass

    return app


@pytest.mark.anyio
async def test_asgi_http_dispatch_handles_json_headers_upload_and_flow_window() -> None:
    app = _build_test_fastapi()

    # 1. GET with query and Set-Cookie stripping
    frames_get: list[bytes] = []

    async def send_get(raw: bytes) -> None:
        frames_get.append(raw)

    recv_get: asyncio.Queue[MutableMapping[str, Any]] = asyncio.Queue()
    recv_get.put_nowait({"type": "http.request", "body": b"", "more_body": False})
    await dispatch_http_stream(
        app,
        stream_id=1,
        grant_id="grant_1",
        scope=build_http_scope(
            method="GET",
            path="/api/ping",
            query="q=hello",
            headers=[["accept", "application/json"]],
        ),
        receive_queue=recv_get,
        send_frame=send_get,
        flow_window=StreamFlowWindow(512 * 1024),
    )

    head = decode_frame(frames_get[0])
    assert head.frame_type == FrameType.HTTP_RESP_HEAD
    head_json = decode_json_payload(head)
    assert head_json["status"] == 200
    assert head_json["grantId"] == "grant_1"
    header_names = {pair[0].lower() for pair in head_json["headers"]}
    assert "x-conflua-active-agents" in header_names
    assert "set-cookie" not in header_names
    body_bytes = b"".join(decode_frame(raw).payload for raw in frames_get[1:])
    assert json.loads(body_bytes.decode("utf-8")) == {"ok": True, "q": "hello"}
    assert decode_frame(frames_get[-1]).is_fin is True

    # 2. Chunked 200KB response with small flow window replenishment
    frames_large: list[bytes] = []

    async def send_large(raw: bytes) -> None:
        frames_large.append(raw)

    recv_large: asyncio.Queue[MutableMapping[str, Any]] = asyncio.Queue()
    recv_large.put_nowait({"type": "http.request", "body": b"", "more_body": False})
    window = StreamFlowWindow(65536)

    task = asyncio.create_task(
        dispatch_http_stream(
            app,
            stream_id=2,
            grant_id="grant_1",
            scope=build_http_scope(method="GET", path="/api/large", query="", headers=[]),
            receive_queue=recv_large,
            send_frame=send_large,
            flow_window=window,
            max_chunk_bytes=65536,
        )
    )
    await asyncio.sleep(0.05)
    assert not task.done()
    window.replenish(200_000)
    await task

    large_body = b"".join(
        decode_frame(raw).payload
        for raw in frames_large
        if decode_frame(raw).frame_type == FrameType.HTTP_RESP_BODY
    )
    assert len(large_body) == 200_000
    assert decode_frame(frames_large[-1]).is_fin is True


@pytest.mark.anyio
async def test_asgi_websocket_dispatch_handles_text_binary_and_close() -> None:
    app = _build_test_fastapi()
    sent_frames: list[bytes] = []

    async def send_frame(raw: bytes) -> None:
        sent_frames.append(raw)

    recv_ws: asyncio.Queue[MutableMapping[str, Any]] = asyncio.Queue()
    recv_ws.put_nowait({"type": "websocket.connect"})
    recv_ws.put_nowait({"type": "websocket.receive", "text": "hi"})
    recv_ws.put_nowait({"type": "websocket.receive", "bytes": b"\x01\x02"})
    recv_ws.put_nowait({"type": "websocket.disconnect", "code": 1000})

    await dispatch_websocket_stream(
        app,
        stream_id=5,
        grant_id="grant_ws",
        scope=build_websocket_scope(path="/api/ws/echo", query="", headers=[]),
        receive_queue=recv_ws,
        send_frame=send_frame,
    )

    decoded = [decode_frame(raw) for raw in sent_frames]
    assert decoded[0].frame_type == FrameType.WS_OPENED
    assert decode_json_payload(decoded[0]) == {"grantId": "grant_ws"}
    assert decoded[1].frame_type == FrameType.WS_MSG
    assert decoded[1].is_binary is False
    assert decoded[1].payload == b"echo:hi"
    assert decoded[2].frame_type == FrameType.WS_MSG
    assert decoded[2].is_binary is True
    assert decoded[2].payload == b"bin:\x01\x02"
    assert decoded[3].frame_type == FrameType.WS_CLOSE
