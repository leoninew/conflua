from __future__ import annotations

import re

from starlette.requests import HTTPConnection, Request
from starlette.types import ASGIApp, Receive, Scope, Send

from conflua.interfaces.http.errors import error_json_response

_LOOPBACK_HOSTS = frozenset({"127.0.0.1", "::1", "localhost", "testclient"})
_ORIGIN = re.compile(r"https?://(?:127\.0\.0\.1|\[::1\]|localhost)(?::([0-9]{1,5}))?", re.I)


def is_local_peer_path(path: str) -> bool:
    return any(
        path == root or path.startswith(root + "/")
        for root in (
            "/local/remote-peers",
            "/local/remote-proxy",
        )
    )


class LocalPeerGuard:
    def __init__(self, app: ASGIApp) -> None:
        self.app = app

    async def __call__(self, scope: Scope, receive: Receive, send: Send) -> None:
        if scope["type"] in {"http", "websocket"} and is_local_peer_path(scope["path"]):
            connection = HTTPConnection(scope)
            local = connection.client is not None and connection.client.host in _LOOPBACK_HOSTS
            if (
                scope.get("method") not in {"GET", "HEAD", "OPTIONS"}
                or scope["type"] == "websocket"
            ):
                origins = connection.headers.getlist("origin")
                if origins:
                    origin = _ORIGIN.fullmatch(origins[0]) if len(origins) == 1 else None
                    local = (
                        local
                        and origin is not None
                        and (origin[1] is None or 0 < int(origin[1]) <= 65535)
                    )
            if scope.get("conflua_remote") or not local:
                if scope["type"] == "websocket":
                    await send({"type": "websocket.close", "code": 4403, "reason": "forbidden"})
                else:
                    await error_json_response(Request(scope), 403)(scope, receive, send)
                return
        await self.app(scope, receive, send)
