import asyncio
import gzip
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager, closing
from pathlib import Path
from unittest.mock import Mock

import httpx2 as httpx
import pytest
from fastapi import FastAPI
from fastapi.testclient import TestClient
from starlette.types import Message, Receive, Scope, Send
from starlette.websockets import WebSocketDisconnect
from websockets.asyncio.server import Server, ServerConnection, serve
from websockets.datastructures import Headers
from websockets.http11 import Request as HandshakeRequest
from websockets.http11 import Response as HandshakeResponse

from conflua.application.dto.remote_peers import CreatePeerRequest, RemotePeerTarget
from conflua.bootstrap.remote_access import mount_remote_peers
from conflua.infrastructure.remote_access.peer_proxy import RemotePeerProxy, relay_headers
from conflua.infrastructure.remote_access.store import SqliteRemoteAccessStore


def authorize(root: Path, request: CreatePeerRequest) -> RemotePeerTarget:
    with closing(SqliteRemoteAccessStore(root / "remote_access.db")) as store:
        target = store.upsert_peer(request)
        return store.save_peer_access(target, "upstream", "authorized", "grant", "test-grant")


def application(
    root: Path, transport: httpx.AsyncBaseTransport, monkeypatch: pytest.MonkeyPatch
) -> FastAPI:
    monkeypatch.setattr(
        "conflua.bootstrap.remote_access.create_remote_peer_proxy",
        lambda peers: RemotePeerProxy(peers, transport=transport),
    )
    app = FastAPI()
    mount_remote_peers(app, root)
    return app


def test_gate_routing_representation_headers_and_redirect(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    target = authorize(tmp_path, CreatePeerRequest("gate", "https://gate.example", "upstream"))
    requests: list[httpx.Request] = []

    def upstream(request: httpx.Request) -> httpx.Response:
        requests.append(request)
        return httpx.Response(
            302,
            headers={
                "Location": "https://other.example",
                "Set-Cookie": "extra=oops",
                "ETag": "version",
                "Connection": "content-language",
                "Content-Language": "en",
            },
            stream=httpx.ByteStream(b""),
        )

    app = application(tmp_path, httpx.MockTransport(upstream), monkeypatch)
    with TestClient(app) as client:
        for method in ("GET", "POST", "PUT", "PATCH", "DELETE"):
            result = client.request(
                method,
                f"/local/remote-proxy/{target.target_id}/api/room?tag=a%2Bb&%64evice=other&tag=b&device=x",
                headers={
                    "Cookie": "local=private",
                    "Origin": "http://localhost:9081",
                    "X-Conflua-Device": "wrong",
                    "Authorization": "Bearer local",
                    "Range": "bytes=1-2",
                },
            )
            assert result.status_code == 302 and result.headers["etag"] == "version"
            assert all(
                name not in result.headers
                for name in ("location", "set-cookie", "connection", "content-language")
            )
            req = requests[-1]
            assert str(req.url) == "https://gate.example/api/room?tag=a%2Bb&tag=b&device=upstream"
            assert req.headers["Cookie"] == "conflua_grant_upstream=test-grant"
            assert (
                req.headers["Host"] == "gate.example"
                and req.headers["Origin"] == "https://gate.example"
            )
            assert (
                req.headers["X-Conflua-Device"] == "upstream" and "authorization" not in req.headers
            )
            assert req.headers["Range"] == "bytes=1-2"
    assert len(requests) == 5


@pytest.mark.parametrize("stale", [True, False])
@pytest.mark.parametrize("code", ["grant_missing", "grant_revoked", "unrelated"])
def test_http_revocation_matches_credential_snapshot(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, code: str, stale: bool
) -> None:
    target = authorize(tmp_path, CreatePeerRequest("lan", "http://pc.local"))
    body = b'{"code":"' + code.encode() + b'"}'

    def upstream(request: httpx.Request) -> httpx.Response:
        assert request.headers["Cookie"] == "conflua_lan_grant=test-grant"
        if stale:
            with closing(SqliteRemoteAccessStore(tmp_path / "remote_access.db")) as store:
                store.save_peer_access(
                    target, "upstream", "authorized", "new-grant", "new-test-token"
                )
        if code == "grant_revoked":
            return httpx.Response(
                401,
                headers={"Content-Encoding": "gzip"},
                stream=httpx.ByteStream(gzip.compress(body)),
            )
        return httpx.Response(401, stream=httpx.ByteStream(body))

    app = application(tmp_path, httpx.MockTransport(upstream), monkeypatch)
    with TestClient(app) as client:
        response = client.get(f"/local/remote-proxy/{target.target_id}/api/app")
        assert response.status_code == 401 and response.content == body
        saved = app.state.remote_peers.get_target(target.target_id)
        if stale:
            assert saved.grant_token == "new-test-token"
        elif code == "unrelated":
            assert saved.status == "authorized"
        else:
            assert saved.status == "revoked" and saved.grant_token is None


def test_guard_paths_credentials_and_transport_errors(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    target = authorize(tmp_path, CreatePeerRequest("lan", "http://pc.local"))
    paths: list[str] = []

    def unavailable(request: httpx.Request) -> httpx.Response:
        paths.append(request.url.path)
        if request.url.path.endswith("slow"):
            raise httpx.ReadTimeout("timeout")
        raise httpx.ConnectError("unreachable")

    app = application(tmp_path, httpx.MockTransport(unavailable), monkeypatch)
    base = f"/local/remote-proxy/{target.target_id}/api/"
    with TestClient(app) as client:
        for path in (
            "a/%2E%2E/local",
            "%252e%252e/local",
            "a%00b",
            "/local",
            "https:%2F%2Fother.example",
            "a%5Cb",
            "local/settings",
            "gate/auth",
            "lan/pairing",
        ):
            response = client.get(base + path, follow_redirects=False)
            assert response.status_code == 400, path
        assert (
            client.post(base + "room", headers={"Origin": "https://other.example"}).status_code
            == 403
        )
        for path, status in [("slow", 504), ("unreachable", 502)]:
            error = client.get(base + path)
            assert error.status_code == status and error.json()["requestId"]
        assert client.get("/local/remote-proxy/absent/api/app").status_code == 404
        with closing(SqliteRemoteAccessStore(tmp_path / "remote_access.db")) as store:
            saved_peer = store.upsert_peer(CreatePeerRequest("lan", "http://localhost"))
        path = f"/local/remote-proxy/{saved_peer.target_id}/api/"
        missing = client.get(path + "app")
        assert missing.status_code == 401 and missing.json()["code"] == "grant_missing"
        with (
            client.websocket_connect(path + "channel/room/event/stream") as socket,
            pytest.raises(WebSocketDisconnect) as closed,
        ):
            socket.receive_text()
        assert closed.value.code == 4401

    async def remote(scope: Scope, receive: Receive, send: Send) -> None:
        await app({**scope, "conflua_remote": True}, receive, send)

    with TestClient(remote) as client:
        assert client.get(base + "room").status_code == 403
    assert paths == ["/api/slow", "/api/unreachable"]


def test_multipart_upload_and_binary_download_stream_progressively(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    async def scenario() -> None:
        upload = [
            b"--test\r\nContent-Disposition: form-data; name=file\r\n\r\n",
            bytes(range(256)) * 512,
            b"\r\n--test--\r\n",
        ]
        download = [b"\x89PNG" + part for part in upload]
        uploaded: list[bytes] = []
        received: list[bytes] = []
        released = False

        class ImageStream(httpx.AsyncByteStream):
            async def __aiter__(self) -> AsyncIterator[bytes]:
                for index, chunk in enumerate(download):
                    assert received == download[:index]
                    yield chunk

            async def aclose(self) -> None:
                nonlocal released
                released = True

        class ImageTransport(httpx.AsyncBaseTransport):
            async def handle_async_request(self, request: httpx.Request) -> httpx.Response:
                assert request.headers["Content-Type"] == "multipart/form-data; boundary=test"
                assert isinstance(request.stream, httpx.AsyncByteStream)
                async for chunk in request.stream:
                    if chunk:
                        uploaded.append(chunk)
                assert uploaded == upload
                return httpx.Response(
                    201, headers={"Content-Type": "image/png"}, stream=ImageStream()
                )

        app = application(tmp_path, ImageTransport(), monkeypatch)
        target = authorize(tmp_path, CreatePeerRequest("lan", "http://pc.local"))
        path = f"/local/remote-proxy/{target.target_id}/api/channel/one/image"
        scope: Scope = {
            "type": "http",
            "asgi": {"version": "3.0", "spec_version": "2.4"},
            "http_version": "1.1",
            "scheme": "http",
            "method": "POST",
            "path": path,
            "raw_path": path.encode(),
            "query_string": b"",
            "client": ("127.0.0.1", 1234),
            "server": ("127.0.0.1", 9081),
            "headers": [(b"content-type", b"multipart/form-data; boundary=test")],
        }
        parts = iter(enumerate(upload))

        async def receive() -> Message:
            index, data = next(parts)
            assert uploaded == upload[:index]
            return {"type": "http.request", "body": data, "more_body": index < len(upload) - 1}

        async def send(message: Message) -> None:
            if message["type"] == "http.response.start":
                assert message["status"] == 201
            elif message.get("body"):
                received.append(message["body"])

        async with app.router.lifespan_context(app):
            await app(scope, receive, send)
        assert received == download and released

    asyncio.run(scenario())


@pytest.mark.parametrize(
    "path, stale",
    [("channel/one/event/stream", False), ("channel/one/member/two/terminal/stream", True)],
)
def test_socket_echo_and_revocation(tmp_path: Path, path: str, stale: bool) -> None:
    app = FastAPI()
    mount_remote_peers(app, tmp_path)
    with TestClient(app) as client:

        async def handler(socket: ServerConnection) -> None:
            assert socket.request is not None and socket.request.path == f"/api/{path}?after=1"
            assert socket.request.headers["Cookie"] == "conflua_lan_grant=test-grant"
            assert socket.request.headers["Origin"] == origin
            for _ in range(2):
                await socket.send(await socket.recv())
            if stale:
                with closing(SqliteRemoteAccessStore(tmp_path / "remote_access.db")) as store:
                    store.save_peer_access(
                        target, "upstream", "authorized", "new-grant", "new-test-token"
                    )
            await socket.close(4401, "grant_revoked")

        async def start() -> Server:
            return await serve(handler, "127.0.0.1", 0)

        assert client.portal is not None
        server = client.portal.call(start)
        origin = f"http://127.0.0.1:{server.sockets[0].getsockname()[1]}"
        target = authorize(tmp_path, CreatePeerRequest("lan", origin))
        try:
            with client.websocket_connect(
                f"/local/remote-proxy/{target.target_id}/api/{path}?after=1"
            ) as socket:
                socket.send_text("hello")
                assert socket.receive_text() == "hello"
                socket.send_bytes(b"\x00\xff")
                assert socket.receive_bytes() == b"\x00\xff"
                with pytest.raises(WebSocketDisconnect) as closed:
                    socket.receive_text()
                assert (closed.value.code, closed.value.reason) == (4401, "grant_revoked")
            saved = app.state.remote_peers.get_target(target.target_id)
            assert saved.grant_token == ("new-test-token" if stale else None)
        finally:
            client.portal.call(server.close)
            client.portal.call(server.wait_closed)


def test_gate_socket_routes_and_retries_direct(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    target = authorize(tmp_path, CreatePeerRequest("gate", "https://gate.example", "upstream"))
    attempts: list[bool | None] = []

    @asynccontextmanager
    async def open_socket(
        url: str,
        *,
        origin: str,
        additional_headers: dict[str, str],
        proxy: bool | None,
        **options: object,
    ) -> AsyncIterator[object]:
        attempts.append(proxy)
        assert url == "wss://gate.example/api/channel/one/event/stream?after=1&device=upstream"
        assert origin == "https://gate.example"
        assert additional_headers == {
            "Cookie": "conflua_grant_upstream=test-grant",
            "X-Conflua-Device": "upstream",
        }
        assert "ssl" in options
        if proxy:
            raise ConnectionRefusedError
        yield object()

    monkeypatch.setattr(
        "conflua.infrastructure.remote_access.ws_transport.get_proxy",
        lambda uri: "http://localhost",
    )
    monkeypatch.setattr(
        "conflua.infrastructure.remote_access.peer_proxy._PeerSocketConnect", open_socket
    )

    async def scenario() -> None:
        proxy = RemotePeerProxy(Mock())
        try:
            async with proxy.socket(target, "channel/one/event/stream", b"device=other&after=1"):
                assert attempts == [True, None]
        finally:
            await proxy.aclose()

    asyncio.run(scenario())


def test_websocket_handshake_redirect_stays_on_original_path(tmp_path: Path) -> None:
    paths: list[str] = []

    def redirect(socket: ServerConnection, request: HandshakeRequest) -> HandshakeResponse:
        paths.append(request.path)
        return HandshakeResponse(
            307, "Temporary Redirect", Headers({"Location": "/new-location"}), b""
        )

    async def handler(socket: ServerConnection) -> None:
        pytest.fail("redirect produced a WebSocket session")

    async def start() -> Server:
        return await serve(handler, "127.0.0.1", 0, process_request=redirect)

    app = FastAPI()
    mount_remote_peers(app, tmp_path)
    with TestClient(app) as client:
        assert client.portal is not None
        server = client.portal.call(start)
        try:
            origin = f"http://127.0.0.1:{server.sockets[0].getsockname()[1]}"
            target = authorize(tmp_path, CreatePeerRequest("lan", origin))
            path = f"/local/remote-proxy/{target.target_id}/api/channel/one/event/stream"
            with (
                client.websocket_connect(path) as socket,
                pytest.raises(WebSocketDisconnect) as closed,
            ):
                socket.receive_text()
            assert paths == ["/api/channel/one/event/stream"] and closed.value.code == 1011
        finally:
            client.portal.call(server.close)
            client.portal.call(server.wait_closed)


@pytest.mark.parametrize("stale", [False, True])
def test_websocket_gzip_401_revokes_only_matching_credentials(tmp_path: Path, stale: bool) -> None:
    def reject(socket: ServerConnection, request: HandshakeRequest) -> HandshakeResponse:
        if stale:
            with closing(SqliteRemoteAccessStore(tmp_path / "remote_access.db")) as store:
                store.save_peer_access(target, "upstream", "authorized", "new-grant", "new-token")
        body = gzip.compress(b'{"code":"grant_revoked"}')
        headers = Headers(
            {
                "Content-Type": "application/json",
                "Content-Encoding": "GZip",
                "Content-Length": str(len(body)),
            }
        )
        return HandshakeResponse(401, "Unauthorized", headers, body)

    async def handler(socket: ServerConnection) -> None:
        pytest.fail("unauthorized handshake produced a WebSocket session")

    async def start() -> Server:
        return await serve(handler, "127.0.0.1", 0, process_request=reject)

    app = FastAPI()
    mount_remote_peers(app, tmp_path)
    with TestClient(app) as client:
        assert client.portal is not None
        server = client.portal.call(start)
        try:
            origin = f"http://127.0.0.1:{server.sockets[0].getsockname()[1]}"
            target = authorize(tmp_path, CreatePeerRequest("lan", origin))
            path = f"/local/remote-proxy/{target.target_id}/api/channel/one/event/stream"
            with (
                client.websocket_connect(path) as socket,
                pytest.raises(WebSocketDisconnect) as closed,
            ):
                socket.receive_text()
            assert closed.value.code == 4401
            saved = app.state.remote_peers.get_target(target.target_id)
            if stale:
                assert saved.status == "authorized" and saved.grant_token == "new-token"
            else:
                assert saved.status == "revoked" and saved.grant_token is None
        finally:
            client.portal.call(server.close)
            client.portal.call(server.wait_closed)


def test_proxy_relays_workspace_raw_security_headers(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    relayed = dict(
        relay_headers(
            [
                (b"Content-Type", b"image/svg+xml"),
                (b"Cache-Control", b"private, no-cache"),
                (b"X-Content-Type-Options", b"nosniff"),
                (b"Content-Security-Policy", b"sandbox"),
                (b"Set-Cookie", b"secret=blocked"),
            ],
            response=True,
        )
    )
    assert relayed == {
        b"content-type": b"image/svg+xml",
        b"cache-control": b"private, no-cache",
        b"x-content-type-options": b"nosniff",
        b"content-security-policy": b"sandbox",
    }

    target = authorize(tmp_path, CreatePeerRequest("lan", "http://pc.local"))

    def upstream(_request: httpx.Request) -> httpx.Response:
        return httpx.Response(
            200,
            headers={
                "Content-Type": "image/svg+xml",
                "Cache-Control": "private, no-cache",
                "X-Content-Type-Options": "nosniff",
                "Content-Security-Policy": "sandbox",
                "Set-Cookie": "secret=blocked",
            },
            stream=httpx.ByteStream(b"<svg/>"),
        )

    app = application(tmp_path, httpx.MockTransport(upstream), monkeypatch)
    with TestClient(app) as client:
        response = client.get(
            f"/local/remote-proxy/{target.target_id}/api/room/r1/workspace/raw?root_id=main&path=a.svg"
        )
        assert response.status_code == 200
        assert response.content == b"<svg/>"
        assert response.headers["content-type"] == "image/svg+xml"
        assert response.headers["cache-control"] == "no-store"
        assert response.headers["x-content-type-options"] == "nosniff"
        assert "sandbox" in response.headers["content-security-policy"]
        assert "set-cookie" not in response.headers
