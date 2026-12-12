import asyncio
from collections.abc import AsyncIterator
from contextlib import closing
from pathlib import Path

import httpx2 as httpx
import pytest
from fastapi import FastAPI
from starlette.types import Message, Scope
from websockets.asyncio.server import ServerConnection, serve

from conflua.application.dto.remote_peers import CreatePeerRequest
from conflua.bootstrap.remote_access import mount_remote_peers
from conflua.infrastructure.remote_access.peer_proxy import RemotePeerProxy
from conflua.infrastructure.remote_access.store import SqliteRemoteAccessStore


@pytest.mark.thread
def test_concurrent_disconnect_and_shutdown_release_streams(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    async def scenario() -> None:
        count = 8
        opened = asyncio.Event()
        starts = 0
        closed_http = 0
        closed_sockets = 0
        transport_closed = False
        never = asyncio.Event()

        class PendingBody(httpx.AsyncByteStream):
            async def __aiter__(self) -> AsyncIterator[bytes]:
                yield b"first part"
                await never.wait()

            async def aclose(self) -> None:
                nonlocal closed_http
                closed_http += 1

        class Transport(httpx.AsyncBaseTransport):
            async def handle_async_request(self, request: httpx.Request) -> httpx.Response:
                return httpx.Response(200, stream=PendingBody())

            async def aclose(self) -> None:
                nonlocal transport_closed
                transport_closed = True

        async def upstream(socket: ServerConnection) -> None:
            nonlocal closed_sockets
            await socket.wait_closed()
            closed_sockets += 1

        async def send(message: Message) -> None:
            nonlocal starts
            if message["type"] == "websocket.accept" or message.get("body") == b"first part":
                starts += 1
                if starts == 2 * count:
                    opened.set()

        async with serve(upstream, "127.0.0.1", 0) as server:
            port = server.sockets[0].getsockname()[1]
            with closing(SqliteRemoteAccessStore(tmp_path / "remote_access.db")) as store:
                target = store.create_peer(CreatePeerRequest("lan", f"http://127.0.0.1:{port}"))
                store.save_peer_access(target, "upstream", "authorized", "grant", "test-token")

            monkeypatch.setattr(
                "conflua.bootstrap.remote_access.create_remote_peer_proxy",
                lambda peers: RemotePeerProxy(peers, transport=Transport()),
            )
            app = FastAPI()
            mount_remote_peers(app, tmp_path)
            active: list[asyncio.Task[None]] = []
            queues: list[asyncio.Queue[Message]] = []
            async with app.router.lifespan_context(app):
                for index in range(2 * count):
                    ws = index % 2 == 1
                    path = f"/local/remote-proxy/{target.target_id}/api/" + (
                        "channel/one/event/stream" if ws else "app"
                    )
                    scope: Scope = {
                        "type": "websocket" if ws else "http",
                        "asgi": {"version": "3.0", "spec_version": "2.3"},
                        "scheme": "ws" if ws else "http",
                        "method": "GET",
                        "http_version": "1.1",
                        "path": path,
                        "raw_path": path.encode(),
                        "query_string": b"",
                        "headers": [],
                        "client": ("127.0.0.1", 1234),
                        "server": ("127.0.0.1", 9081),
                        "subprotocols": [],
                    }
                    queue: asyncio.Queue[Message] = asyncio.Queue()
                    queue.put_nowait(
                        {"type": "websocket.connect"}
                        if ws
                        else {"type": "http.request", "body": b"", "more_body": False}
                    )
                    queues.append(queue)
                    active.append(asyncio.create_task(app(scope, queue.get, send)))
                await asyncio.wait_for(opened.wait(), 5)
                for index, queue in enumerate(queues[:count]):
                    queue.put_nowait(
                        {"type": "websocket.disconnect", "code": 4401}
                        if index % 2
                        else {"type": "http.disconnect"}
                    )
                await asyncio.wait_for(asyncio.gather(*active[:count]), 5)
                assert closed_http == count // 2
                assert app.state.remote_peers.get_target(target.target_id).status == "authorized"
            assert all(task.done() for task in active) and transport_closed
            assert closed_http == count
        assert closed_sockets == count

    asyncio.run(asyncio.wait_for(scenario(), 15))
