from __future__ import annotations

import argparse
import asyncio
import hashlib
import hmac
import json
import secrets
import socket
import struct
import time
from collections.abc import AsyncIterator
from contextlib import suppress
from dataclasses import dataclass, field
from datetime import UTC, datetime
from pathlib import Path
from typing import Any
from urllib.parse import unquote_plus, unquote_to_bytes

import uvicorn
from fastapi import FastAPI, Request, WebSocket, WebSocketDisconnect
from fastapi.responses import FileResponse, JSONResponse, Response, StreamingResponse

from conflua.application.dto.remote_access import SERVER_DEVICE_ID_PATTERN

ROOT = Path(__file__).resolve().parents[2]
FIXTURES = ROOT / "gate" / "protocol" / "v1" / "fixtures"
ERRORS = json.loads((FIXTURES / "errors.json").read_text(encoding="utf-8"))
PAIRING = json.loads((FIXTURES / "pairing.json").read_text(encoding="utf-8"))
FRAMES = json.loads((FIXTURES / "frames.json").read_text(encoding="utf-8"))
TYPES = FRAMES["frameTypes"]
HEADER = struct.Struct("!BBIH")
FIN = FRAMES["flags"]["fin"]
BINARY = FRAMES["flags"]["binary"]
MAX_CHUNK = FRAMES["limits"]["maxChunkBytes"]
WINDOW = FRAMES["limits"]["streamWindowBytes"]
ID_PATTERN = SERVER_DEVICE_ID_PATTERN
ERROR_BY_CODE = {item["code"]: item for item in ERRORS["errors"]}
POLICY = PAIRING["cookiePolicy"]


def pack(kind: str, stream: int = 0, payload: Any = b"", flags: int = 0) -> bytes:
    body: bytes = (
        payload
        if isinstance(payload, bytes)
        else json.dumps(payload, separators=(",", ":"), ensure_ascii=False).encode()
    )
    return HEADER.pack(1, TYPES[kind], stream, flags) + body


def unpack(data: bytes) -> tuple[int, int, int, bytes]:
    version, kind, stream, flags = HEADER.unpack_from(data)
    if version != 1 or kind not in TYPES.values():
        raise ValueError("Invalid protocol frame")
    return kind, stream, flags, data[HEADER.size :]


def json_payload(payload: bytes) -> dict[str, Any]:
    result = json.loads(payload)
    if not isinstance(result, dict):
        raise ValueError("Expected JSON object")
    return result


def timestamp(value: float) -> str:
    return datetime.fromtimestamp(value, UTC).isoformat().replace("+00:00", "Z")


def gate_error(code: str, headers: dict[str, str] | None = None) -> JSONResponse:
    fixture = ERROR_BY_CODE[code]
    request_id = f"req-{secrets.token_hex(12)}"
    return JSONResponse(
        {**fixture["body"], "requestId": request_id},
        status_code=fixture["httpStatus"],
        headers={"X-Request-Id": request_id, "Cache-Control": "no-store", **(headers or {})},
    )


@dataclass
class Pairing:
    request_id: str
    server_device_id: str
    code: str
    claim: str
    expires: float
    status: str = "pending"
    claim_expires: float = 0
    grant_id: str = ""
    token: str = ""

    def state(self, online: bool) -> str:
        if time.time() >= self.expires or (
            self.status == "approved" and time.time() >= self.claim_expires
        ):
            return "expired"
        if not online:
            return "offline"
        return self.status

    def response(self, online: bool) -> dict[str, str]:
        return {
            "requestId": self.request_id,
            "serverDeviceId": self.server_device_id,
            "confirmCode": self.code,
            "status": self.state(online),
            "expiresAt": timestamp(self.expires),
        }


@dataclass
class Stream:
    queue: asyncio.Queue[tuple[int, int, bytes]] = field(default_factory=asyncio.Queue)
    grant_id: str = ""
    window: int = WINDOW
    updated: asyncio.Event = field(default_factory=asyncio.Event)

    async def consume(self, amount: int) -> None:
        while self.window < amount:
            self.updated.clear()
            await self.updated.wait()
        self.window -= amount


@dataclass
class Tunnel:
    websocket: WebSocket
    generation: int
    streams: dict[int, Stream] = field(default_factory=dict)
    access: dict[str, asyncio.Future[dict[str, Any]]] = field(default_factory=dict)
    send_lock: asyncio.Lock = field(default_factory=asyncio.Lock)
    next_stream: int = 1

    async def send(self, kind: str, stream: int = 0, payload: Any = b"", flags: int = 0) -> None:
        async with self.send_lock:
            await self.websocket.send_bytes(pack(kind, stream, payload, flags))

    def new_stream(self) -> tuple[int, Stream]:
        if len(self.streams) >= FRAMES["limits"]["maxConcurrentStreams"]:
            raise RuntimeError("Too many streams")
        stream_id = self.next_stream
        self.next_stream += 1
        stream = Stream()
        self.streams[stream_id] = stream
        return stream_id, stream


class MockGate:
    def __init__(
        self,
        instances: dict[str, str],
        *,
        secure_cookies: bool = True,
        static_dir: Path | None = None,
        timeout: float = 30,
    ) -> None:
        if any(not ID_PATTERN.fullmatch(key) for key in instances):
            raise ValueError("Invalid instance ID")
        self.instances = dict(instances)
        self.secure_cookies = secure_cookies
        self.static_dir = (static_dir or ROOT / "web" / "dist").resolve()
        self.timeout = timeout
        self.tunnels: dict[str, Tunnel] = {}
        self.generations: dict[str, int] = {}
        self.pairings: dict[str, Pairing] = {}
        self.ip_attempts: dict[str, list[float]] = {}
        self.app = FastAPI()
        self._server: uvicorn.Server | None = None
        self._server_task: asyncio.Task[None] | None = None
        self._listener: socket.socket | None = None
        self._register_routes()

    async def start(self, host: str = "127.0.0.1", port: int = 0) -> str:
        if self._server_task is not None:
            raise RuntimeError("Mock Gate is already running")
        listener = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        listener.bind((host, port))
        listener.listen()
        server = uvicorn.Server(uvicorn.Config(self.app, log_level="error", access_log=False))
        task = asyncio.create_task(server.serve(sockets=[listener]))
        self._server, self._server_task, self._listener = server, task, listener
        try:
            while not server.started:
                if task.done():
                    await task
                    raise RuntimeError("Mock Gate failed to start")
                await asyncio.sleep(0.01)
            return f"http://{host}:{listener.getsockname()[1]}"
        except BaseException:
            await self.stop()
            raise

    async def stop(self) -> None:
        server, task, listener = self._server, self._server_task, self._listener
        self._server, self._server_task, self._listener = None, None, None
        if server:
            server.should_exit = True
        try:
            if task:
                await task
        finally:
            if listener:
                listener.close()

    def cookie(self, response: Response, name: str, value: str, max_age: int) -> None:
        response.set_cookie(
            name,
            value,
            max_age=max_age,
            path="/",
            secure=self.secure_cookies,
            httponly=True,
            samesite="lax",
        )

    def target(self, scope: Request | WebSocket) -> tuple[str | None, str | None]:
        header = scope.headers.get("x-conflua-device")
        queries = scope.query_params.getlist("device")
        target = header if header is not None else (queries[0] if queries else None)
        if (
            len(queries) > 1
            or (header is not None and queries and header != queries[0])
            or not target
            or not ID_PATTERN.fullmatch(target)
        ):
            return None, "invalid_device_routing"
        if target not in self.instances:
            return None, "device_not_found"
        return target, None

    def origin_allowed(self, scope: Request | WebSocket) -> bool:
        scheme = "https" if scope.url.scheme in ("https", "wss") else "http"
        return scope.headers.get("origin") == f"{scheme}://{scope.headers.get('host')}"

    def _prune_pairings(self, now: float | None = None) -> None:
        current = time.time() if now is None else now
        expired_ids = [
            request_id
            for request_id, pair in self.pairings.items()
            if current >= pair.expires
            or (pair.status == "approved" and current >= pair.claim_expires)
        ]
        for request_id in expired_ids:
            removed = self.pairings.pop(request_id, None)
            if removed is not None:
                removed.token = ""

    def _schedule_pairing_cleanup(self, pair: Pairing, deadline: float) -> None:
        delay = max(0.0, deadline - time.time())

        def _cleanup() -> None:
            current = self.pairings.get(pair.request_id)
            if current is pair:
                current.token = ""
                self.pairings.pop(pair.request_id, None)

        with suppress(RuntimeError):
            asyncio.get_running_loop().call_later(delay, _cleanup)

    def get_pair(self, scope: Request, request_id: str) -> Pairing | None:
        self._prune_pairings()
        pair = self.pairings.get(request_id)
        token = scope.cookies.get(POLICY["claimCookie"], "")
        if pair and token and hmac.compare_digest(pair.claim, token):
            return pair
        return None

    async def check_access(self, tunnel: Tunnel, token: str) -> bool:
        request_id = f"req-{secrets.token_hex(12)}"
        future = asyncio.get_running_loop().create_future()
        tunnel.access[request_id] = future
        try:
            await tunnel.send(
                "accessCheck", payload={"requestId": request_id, "grantToken": token}, flags=FIN
            )
            result = await asyncio.wait_for(future, self.timeout)
            return result.get("authorized") is True
        finally:
            tunnel.access.pop(request_id, None)

    def _register_routes(self) -> None:
        app = self.app

        @app.websocket("/tunnel/v1")
        async def tunnel_endpoint(websocket: WebSocket) -> None:
            await websocket.accept()
            server_device_id = ""
            tunnel: Tunnel | None = None
            try:
                raw = await asyncio.wait_for(websocket.receive_bytes(), self.timeout)
                kind, stream, _, payload = unpack(raw)
                hello = json_payload(payload)
                server_device_id = hello.get("serverDeviceId", "")
                secret = hello.get("deviceSecret", "")
                expected = self.instances.get(server_device_id)
                if (
                    kind != TYPES["authHello"]
                    or stream != 0
                    or not isinstance(secret, str)
                    or expected is None
                    or not hmac.compare_digest(expected, secret)
                ):
                    await websocket.send_bytes(
                        pack("authError", payload={"code": "auth_error"}, flags=FIN)
                    )
                    await websocket.close(code=4401)
                    return
                generation = self.generations.get(server_device_id, 0) + 1
                self.generations[server_device_id] = generation
                previous = self.tunnels.get(server_device_id)
                tunnel = Tunnel(websocket, generation)
                self.tunnels[server_device_id] = tunnel
                if previous:
                    await previous.websocket.close(code=4001)
                await tunnel.send(
                    "authOk",
                    payload={"serverDeviceId": server_device_id, "generation": generation},
                    flags=FIN,
                )
                while True:
                    kind, stream_id, flags, payload = unpack(await websocket.receive_bytes())
                    await self.receive_frame(
                        server_device_id, tunnel, kind, stream_id, flags, payload
                    )
            except (TimeoutError, WebSocketDisconnect, ValueError, struct.error):
                pass
            finally:
                if tunnel:
                    if self.tunnels.get(server_device_id) is tunnel:
                        self.tunnels.pop(server_device_id, None)
                    for future in tunnel.access.values():
                        if not future.done():
                            future.set_result({"authorized": False})
                    for item in tunnel.streams.values():
                        await item.queue.put(
                            (TYPES["streamReset"], FIN, b'{"code":"device_offline"}')
                        )
                        item.updated.set()

        @app.get("/gate/access")
        async def access(request: Request) -> Response:
            server_device_id, error = self.target(request)
            if error:
                return gate_error(error)
            assert server_device_id is not None
            token = request.cookies.get(POLICY["grantPrefix"] + server_device_id)
            tunnel = self.tunnels.get(server_device_id)
            if not tunnel:
                state = "offline"
            elif not token:
                state = "unpaired"
            else:
                try:
                    state = "authorized" if await self.check_access(tunnel, token) else "revoked"
                except (TimeoutError, RuntimeError):
                    return gate_error("upstream_timeout")
            response = JSONResponse(
                {"state": state, "serverDeviceId": server_device_id},
                headers={"Cache-Control": "no-store"},
            )
            if state == "revoked":
                self.cookie(response, POLICY["grantPrefix"] + server_device_id, "", 0)
            return response

        @app.post("/gate/pairing")
        async def create_pair(request: Request) -> Response:
            if not self.origin_allowed(request):
                return gate_error("origin_forbidden")
            server_device_id, error = self.target(request)
            if error:
                return gate_error(error)
            assert server_device_id is not None
            tunnel = self.tunnels.get(server_device_id)
            if not tunnel:
                return gate_error("device_offline")
            try:
                body = await request.json()
                label = body.get("deviceLabel", "Web Browser")
                if not isinstance(label, str):
                    raise ValueError()
            except (ValueError, json.JSONDecodeError, AttributeError):
                return gate_error("invalid_device_routing")
            now = time.time()
            self._prune_pairings(now)
            ip = request.client.host if request.client else "unknown"
            attempts = [value for value in self.ip_attempts.get(ip, []) if value > now - 60]
            pending = [
                pair
                for pair in self.pairings.values()
                if pair.server_device_id == server_device_id and pair.state(True) == "pending"
            ]
            if len(attempts) >= 10 or len(pending) >= 5:
                return gate_error("pairing_rate_limited", {"Retry-After": "30"})
            self.ip_attempts[ip] = [*attempts, now]
            pair = Pairing(
                f"pair_{secrets.token_hex(16)}",
                server_device_id,
                f"{secrets.randbelow(1_000_000):06d}",
                secrets.token_urlsafe(32),
                now + POLICY["pairingTtlSeconds"],
            )
            self.pairings[pair.request_id] = pair
            self._schedule_pairing_cleanup(pair, pair.expires)
            fingerprint = hashlib.sha256(pair.claim.encode()).hexdigest()[:16]
            await tunnel.send(
                "pairRequest",
                payload={
                    "requestId": pair.request_id,
                    "serverDeviceId": server_device_id,
                    "deviceLabel": label,
                    "fingerprint": fingerprint,
                    "confirmCode": pair.code,
                    "expiresAt": timestamp(pair.expires),
                },
                flags=FIN,
            )
            response = JSONResponse(pair.response(True), headers={"Cache-Control": "no-store"})
            self.cookie(response, POLICY["claimCookie"], pair.claim, POLICY["pairingTtlSeconds"])
            return response

        @app.get("/gate/pairing/{request_id}")
        async def status(request_id: str, request: Request) -> Response:
            pair = self.get_pair(request, request_id)
            if not pair:
                return gate_error("pairing_expired")
            server_device_id, error = self.target(request)
            if error or server_device_id != pair.server_device_id:
                return gate_error(error or "invalid_device_routing")
            return JSONResponse(
                pair.response(server_device_id in self.tunnels),
                headers={"Cache-Control": "no-store"},
            )

        @app.post("/gate/pairing/{request_id}/claim")
        async def claim(request_id: str, request: Request) -> Response:
            if not self.origin_allowed(request):
                return gate_error("origin_forbidden")
            pair = self.get_pair(request, request_id)
            if not pair:
                return gate_error("pairing_expired")
            server_device_id, error = self.target(request)
            if error or server_device_id != pair.server_device_id:
                return gate_error(error or "invalid_device_routing")
            state = pair.state(server_device_id in self.tunnels)
            if state == "offline":
                return gate_error("device_offline")
            if state != "approved" or not pair.token or not pair.grant_id:
                return gate_error("pairing_expired")
            response = JSONResponse(
                {"status": "claimed", "serverDeviceId": server_device_id, "grantId": pair.grant_id},
                headers={"Cache-Control": "no-store"},
            )
            self.cookie(
                response,
                POLICY["grantPrefix"] + server_device_id,
                pair.token,
                POLICY["grantMaxAgeSeconds"],
            )
            pair.token = ""
            self.pairings.pop(request_id, None)
            return response

        @app.api_route(
            "/api/{path:path}", methods=["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"]
        )
        async def proxy_http(path: str, request: Request) -> Response:
            return await self.proxy_http(request)

        @app.websocket("/api/{path:path}")
        async def proxy_ws(path: str, websocket: WebSocket) -> None:
            await self.proxy_ws(websocket)

        @app.get("/{path:path}")
        async def static(path: str) -> Response:
            asset_path = path.removeprefix("static/") if path.startswith("static/") else path
            target = (self.static_dir / asset_path).resolve()
            if not target.is_relative_to(self.static_dir):
                return Response(status_code=404)
            if target.is_file():
                return FileResponse(target)
            if Path(asset_path).suffix or asset_path.startswith("assets/"):
                return Response(status_code=404)
            index = self.static_dir / "index.html"
            return FileResponse(index) if index.is_file() else Response(status_code=404)

    async def receive_frame(
        self,
        server_device_id: str,
        tunnel: Tunnel,
        kind: int,
        stream_id: int,
        flags: int,
        payload: bytes,
    ) -> None:
        if kind == TYPES["ping"]:
            await tunnel.send("pong", payload=payload, flags=FIN)
        elif kind == TYPES["pairDecision"]:
            body = json_payload(payload)
            pair = self.pairings.get(str(body.get("requestId")))
            if pair and pair.server_device_id == server_device_id and pair.state(True) == "pending":
                if (
                    body.get("approved") is True
                    and isinstance(body.get("grantId"), str)
                    and isinstance(body.get("deviceToken"), str)
                ):
                    pair.status = "approved"
                    pair.grant_id = body["grantId"]
                    pair.token = body["deviceToken"]
                    pair.claim_expires = time.time() + POLICY["claimMemoryTtlSeconds"]
                    self._schedule_pairing_cleanup(pair, min(pair.expires, pair.claim_expires))
                elif body.get("approved") is False:
                    pair.status = "rejected"
                    self._schedule_pairing_cleanup(pair, pair.expires)
        elif kind == TYPES["accessResult"]:
            body = json_payload(payload)
            future = tunnel.access.get(str(body.get("requestId")))
            if future and not future.done():
                future.set_result(body)
        elif kind == TYPES["grantRevoked"]:
            grant_id = json_payload(payload).get("grantId")
            for stream in list(tunnel.streams.values()):
                if stream.grant_id == grant_id:
                    await stream.queue.put((TYPES["streamReset"], FIN, b'{"code":"grant_revoked"}'))
                    stream.updated.set()
            await tunnel.send("grantRevokedAck", payload={"grantId": grant_id}, flags=FIN)
        elif kind == TYPES["streamWindow"]:
            window_stream = tunnel.streams.get(stream_id)
            delta = json_payload(payload).get("deltaBytes")
            if window_stream and isinstance(delta, int) and delta > 0:
                window_stream.window += delta
                window_stream.updated.set()
        elif stream_id in tunnel.streams:
            stream = tunnel.streams[stream_id]
            if kind in (TYPES["httpRespHead"], TYPES["wsOpened"]):
                stream.grant_id = str(json_payload(payload).get("grantId", ""))
            await stream.queue.put((kind, flags, payload))

    def proxy_details(self, scope: Request | WebSocket) -> tuple[str, str, list[list[str]]]:
        path = scope.scope.get("raw_path", scope.url.path.encode()).decode("ascii")
        query = "&".join(
            part
            for part in scope.url.query.split("&")
            if unquote_plus(part.partition("=")[0]) != "device"
        )
        headers = [
            [key.decode("latin-1"), value.decode("latin-1")]
            for key, value in scope.scope["headers"]
            if key.lower() not in (b"cookie", b"authorization")
            and not key.lower().startswith(b"x-conflua-")
        ]
        return path, query, headers

    def prepare_proxy(self, scope: Request | WebSocket) -> tuple[Tunnel | None, str, str | None]:
        server_device_id, error = self.target(scope)
        if error:
            return None, "", error
        assert server_device_id is not None
        raw_path = scope.scope.get("raw_path", b"").lower()
        decoded_path = unquote_to_bytes(raw_path.decode("ascii", errors="ignore"))
        if any(
            item in raw_path for item in (b"%2f", b"%5c", b"%00", b"\\")
        ) or b".." in decoded_path.split(b"/"):
            return None, "", "invalid_device_routing"
        if (
            isinstance(scope, WebSocket) or scope.method not in ("GET", "HEAD", "OPTIONS")
        ) and not self.origin_allowed(scope):
            return None, "", "origin_forbidden"
        token = scope.cookies.get(POLICY["grantPrefix"] + server_device_id, "")
        if not token:
            return None, "", "grant_missing"
        tunnel = self.tunnels.get(server_device_id)
        if not tunnel:
            return None, "", "device_offline"
        return tunnel, token, None

    async def proxy_http(self, request: Request) -> Response:
        tunnel, token, error = self.prepare_proxy(request)
        if error:
            return gate_error(error)
        assert tunnel is not None
        try:
            stream_id, stream = tunnel.new_stream()
        except RuntimeError:
            return gate_error("device_offline")
        path, query, headers = self.proxy_details(request)
        stream_owned = True
        try:
            limit = (
                FRAMES["limits"]["maxUploadBytes"]
                if request.headers.get("content-type", "").startswith("multipart/")
                else FRAMES["limits"]["maxBodyBytes"]
            )
            chunks = bytearray()
            async for chunk in request.stream():
                chunks.extend(chunk)
                if len(chunks) > limit:
                    return Response(status_code=413)
            body = bytes(chunks)
            await tunnel.send(
                "httpReqHead",
                stream_id,
                {
                    "requestId": f"req-{secrets.token_hex(12)}",
                    "method": request.method,
                    "path": path,
                    "query": query,
                    "headers": headers,
                    "grantToken": token,
                },
                FIN if not body else 0,
            )
            for offset in range(0, len(body), MAX_CHUNK):
                chunk = body[offset : offset + MAX_CHUNK]
                await asyncio.wait_for(stream.consume(len(chunk)), self.timeout)
                await tunnel.send(
                    "httpReqBody", stream_id, chunk, FIN if offset + len(chunk) == len(body) else 0
                )
            kind, _, payload = await asyncio.wait_for(stream.queue.get(), self.timeout)
            if kind == TYPES["streamReset"]:
                return gate_error(json_payload(payload).get("code", "grant_revoked"))
            if kind != TYPES["httpRespHead"]:
                return gate_error("upstream_timeout")
            head = json_payload(payload)

            async def response_body() -> AsyncIterator[bytes]:
                finished = False
                try:
                    while True:
                        kind, flags, payload = await asyncio.wait_for(
                            stream.queue.get(), self.timeout
                        )
                        if kind == TYPES["streamReset"]:
                            return
                        if kind != TYPES["httpRespBody"]:
                            continue
                        if payload:
                            yield payload
                            await tunnel.send(
                                "streamWindow", stream_id, {"deltaBytes": len(payload)}
                            )
                        if flags & FIN:
                            finished = True
                            return
                finally:
                    tunnel.streams.pop(stream_id, None)
                    if not finished and any(current is tunnel for current in self.tunnels.values()):
                        with suppress(Exception):
                            await tunnel.send(
                                "streamReset",
                                stream_id,
                                {"code": "upstream_timeout", "reason": "Client disconnected"},
                                FIN,
                            )

            response = StreamingResponse(response_body(), status_code=head["status"])
            for key, value in head.get("headers", []):
                if key.lower() not in (
                    "set-cookie",
                    "content-length",
                    "connection",
                    "transfer-encoding",
                ):
                    response.headers.append(key, value)
            if response.headers.get("content-type", "").startswith("image/"):
                response.headers["x-content-type-options"] = "nosniff"
                response.headers["cache-control"] = "private, max-age=0, must-revalidate"
            stream_owned = False
            return response
        except (TimeoutError, RuntimeError, KeyError, ValueError):
            return gate_error("upstream_timeout")
        finally:
            if stream_owned:
                tunnel.streams.pop(stream_id, None)

    async def proxy_ws(self, websocket: WebSocket) -> None:
        tunnel, token, error = self.prepare_proxy(websocket)
        if error:
            await websocket.send_denial_response(gate_error(error))
            return
        assert tunnel is not None
        try:
            stream_id, stream = tunnel.new_stream()
        except RuntimeError:
            await websocket.send_denial_response(gate_error("device_offline"))
            return
        path, query, headers = self.proxy_details(websocket)
        try:
            await tunnel.send(
                "wsOpen",
                stream_id,
                {
                    "requestId": f"req-{secrets.token_hex(12)}",
                    "path": path,
                    "query": query,
                    "headers": headers,
                    "grantToken": token,
                },
            )
            kind, _, payload = await asyncio.wait_for(stream.queue.get(), self.timeout)
            if kind != TYPES["wsOpened"]:
                code = (
                    json_payload(payload).get("code", "grant_revoked")
                    if kind == TYPES["streamReset"]
                    else "upstream_timeout"
                )
                await websocket.send_denial_response(gate_error(code))
                return
            await websocket.accept()

            async def browser_to_tunnel() -> None:
                while True:
                    message = await websocket.receive()
                    if message["type"] == "websocket.disconnect":
                        await tunnel.send(
                            "wsClose",
                            stream_id,
                            {"code": message.get("code", 1000), "reason": ""},
                            FIN,
                        )
                        return
                    data = message.get("bytes")
                    if data is None:
                        data = message.get("text", "").encode()
                        flags = 0
                    else:
                        flags = BINARY
                    await tunnel.send("wsMsg", stream_id, data, flags)

            async def tunnel_to_browser() -> None:
                while True:
                    kind, flags, payload = await stream.queue.get()
                    if kind == TYPES["wsMsg"]:
                        if flags & BINARY:
                            await websocket.send_bytes(payload)
                        else:
                            await websocket.send_text(payload.decode())
                        if payload:
                            await tunnel.send(
                                "streamWindow", stream_id, {"deltaBytes": len(payload)}
                            )
                    elif kind in (TYPES["wsClose"], TYPES["streamReset"]):
                        body = json_payload(payload)
                        code = (
                            4401 if body.get("code") == "grant_revoked" else body.get("code", 1000)
                        )
                        await websocket.close(code=code if isinstance(code, int) else 1011)
                        return

            tasks = [
                asyncio.create_task(browser_to_tunnel()),
                asyncio.create_task(tunnel_to_browser()),
            ]
            done, pending = await asyncio.wait(tasks, return_when=asyncio.FIRST_COMPLETED)
            for task in pending:
                task.cancel()
            await asyncio.gather(*done, *pending, return_exceptions=True)
        except (TimeoutError, WebSocketDisconnect, RuntimeError):
            pass
        finally:
            tunnel.streams.pop(stream_id, None)


def create_mock_gate(instances: dict[str, str], **kwargs: Any) -> MockGate:
    return MockGate(instances, **kwargs)


def main() -> None:
    parser = argparse.ArgumentParser(description="Run the local Conflua mock Gate")
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=9082)
    parser.add_argument(
        "--instance", action="append", default=[], metavar="ID=SECRET", required=True
    )
    parser.add_argument("--insecure-cookies", action="store_true")
    args = parser.parse_args()
    instances: dict[str, str] = {}
    for entry in args.instance:
        server_device_id, separator, secret = entry.partition("=")
        if not separator or not secret:
            parser.error("--instance requires ID=SECRET")
        instances[server_device_id] = secret
    gate = MockGate(instances, secure_cookies=not args.insecure_cookies)
    uvicorn.run(gate.app, host=args.host, port=args.port, access_log=False)


if __name__ == "__main__":
    main()
