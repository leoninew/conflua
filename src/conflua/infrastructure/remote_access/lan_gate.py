from __future__ import annotations

import asyncio
import json
import re
import secrets
import socket
from collections.abc import Callable
from contextlib import suppress
from datetime import datetime
from functools import partial
from typing import Any
from urllib.parse import urlsplit

from anyio import create_task_group
from starlette.concurrency import run_in_threadpool
from starlette.requests import HTTPConnection, Request
from starlette.responses import RedirectResponse, Response

from conflua.application.dto.remote_access import (
    DeviceGrant,
    PairingApprovalResult,
    read_hostname,
)
from conflua.application.errors.remote_access import DeviceAuthError
from conflua.application.remote_access.device_crypto import format_rfc3339_utc
from conflua.application.remote_access.service import RemoteAccessService
from conflua.infrastructure.remote_access.asgi_dispatch import (
    ASGIApp,
    Message,
    Receive,
    Scope,
    Send,
)
from conflua.infrastructure.remote_access.lan_pairing import (
    _CLAIM_HEADER,
    _FORMAT_HEADER,
    _GRANT_COOKIE,
    _PAIR_PATH,
    _WINDOW,
    _error,
    _json,
    _set_grant_cookie,
)
from conflua.infrastructure.remote_access.lan_pairing import (
    _TTL as _TTL,
)
from conflua.infrastructure.remote_access.lan_pairing import (
    LanConnectionRegistry as LanConnectionRegistry,
)
from conflua.infrastructure.remote_access.lan_pairing import (
    LanPairingBroker as LanPairingBroker,
)
from conflua.infrastructure.remote_access.lan_pairing import (
    SlidingWindowRateLimiter as SlidingWindowRateLimiter,
)

_AUTH_CHALLENGE_PATH = "/lan/auth/challenge"
_AUTH_EXCHANGE_PATH = "/lan/auth/exchange"
_SAFE_METHODS = {"GET", "HEAD", "OPTIONS"}
_AUTH_CHALLENGE_LIMIT = 20


def _authority(value: str, scheme: str) -> tuple[str, int] | None:
    if not re.fullmatch(r"(?:\[[0-9A-Fa-f:.]+\]|[\w.-]+)(?::[0-9]+)?", value, re.ASCII):
        return None
    try:
        parsed = urlsplit(f"{scheme}://{value}")
        if parsed.hostname:
            return parsed.hostname, parsed.port if parsed.port is not None else (
                443 if scheme == "https" else 80
            )
    except ValueError:
        pass
    return None


def _same_origin(connection: HTTPConnection) -> bool:
    origins = connection.headers.getlist("origin")
    hosts = connection.headers.getlist("host")
    if len(origins) != 1 or len(hosts) != 1:
        return False
    scheme = "https" if connection.scope["scheme"] in {"https", "wss"} else "http"
    prefix = scheme + "://"
    origin = origins[0]
    host = _authority(hosts[0], scheme)
    return (
        host is not None
        and origin.startswith(prefix)
        and _authority(origin[len(prefix) :], scheme) == host
    )


def _credential(connection: HTTPConnection) -> tuple[str | None, bool]:
    if _GRANT_COOKIE in connection.cookies:
        return connection.cookies[_GRANT_COOKIE], True
    auth = connection.headers.get("authorization")
    if auth is None:
        return None, False
    scheme, _, token = auth.partition(" ")
    return token.strip() if scheme.lower() == "bearer" else "", False


class LanAccessAsgiGate:
    def __init__(
        self,
        app: ASGIApp,
        service: RemoteAccessService,
        broker: LanPairingBroker,
        registry: LanConnectionRegistry,
        *,
        now: Callable[[], datetime] | None = None,
    ) -> None:
        self._app = app
        self._service = service
        self._broker = broker
        self._registry = registry
        self._now = now or broker.now
        self._auth_challenge_limiter = SlidingWindowRateLimiter(
            limit=_AUTH_CHALLENGE_LIMIT,
            window=_WINDOW,
        )
        self._auth_exchange_limiter = SlidingWindowRateLimiter(
            limit=_AUTH_CHALLENGE_LIMIT,
            window=_WINDOW,
        )

    def clear_rate_limits(self) -> None:
        self._auth_challenge_limiter.clear()
        self._auth_exchange_limiter.clear()

    def _verify(self, token: str) -> DeviceGrant | None:
        server_device_id = self._service.get_config().server_device_id
        return self._service.verify_grant_token(server_device_id, token, access_mode="lan")

    async def __call__(self, scope: Scope, receive: Receive, send: Send) -> None:
        if scope["type"] == "lifespan":
            await self._app(scope, receive, send)
            return
        connection = HTTPConnection(scope)
        inner_scope = dict(
            scope,
            conflua_remote=True,
            conflua_access_mode="lan",
            headers=[
                (name, value)
                for name, value in scope["headers"]
                if not name.lower().startswith(b"x-conflua-")
                and name.lower() not in {b"authorization", b"cookie"}
            ],
        )
        if scope["type"] == "websocket":
            await self._websocket(connection, inner_scope, receive, send)
            return
        request = Request(scope, receive)
        path = scope["path"]
        if path == "/local" or path.startswith("/local/"):
            response: Response = _error(403, "local_only")
        elif path == "/" or path == "/static" or path.startswith("/static/"):
            if request.method not in {"GET", "HEAD"}:
                response = _error(405, "method_not_allowed")
            elif path == "/":
                response = RedirectResponse("/static/", 307)
            else:
                await self._app(inner_scope, receive, send)
                return
        elif path.startswith("/lan/"):
            response = await self._lan_request(request)
        elif path.startswith("/api/"):
            token, cookie = _credential(connection)
            if token is None:
                response = _error(401, "grant_missing")
            elif cookie and request.method not in _SAFE_METHODS and not _same_origin(connection):
                response = _error(403, "origin_forbidden")
            elif not await run_in_threadpool(self._verify, token):
                response = _error(401, "grant_revoked")
            else:
                await self._app(inner_scope, receive, send)
                return
        else:
            response = _error(404, "not_found")
        await response(scope, receive, send)

    async def _lan_request(self, request: Request) -> Response:
        path = request.scope["path"]
        if path == "/lan/access":
            if request.method != "GET":
                return _error(405, "method_not_allowed")
            return await run_in_threadpool(self._access, request)
        if request.method == "POST" and "origin" in request.headers and not _same_origin(request):
            return _error(403, "origin_forbidden")
        if path == _AUTH_CHALLENGE_PATH:
            if request.method != "POST":
                return _error(405, "method_not_allowed")
            return await self._auth_challenge(request)
        if path == _AUTH_EXCHANGE_PATH:
            if request.method != "POST":
                return _error(405, "method_not_allowed")
            return await self._auth_exchange(request)
        if path == _PAIR_PATH:
            if request.method != "POST":
                return _error(405, "method_not_allowed")
            return await self._create_pairing(request)
        match = re.fullmatch(r"/lan/pairing/([\w-]+)(/claim)?", path)
        if not match:
            return _error(404, "not_found")
        claim = bool(match[2])
        if request.method != ("POST" if claim else "GET"):
            return _error(405, "method_not_allowed")
        if claim and _CLAIM_HEADER not in request.headers and not _same_origin(request):
            return _error(403, "origin_forbidden")
        return await run_in_threadpool(self._broker.lookup, request, match[1], claim=claim)

    def _admit_auth_attempt(self, limiter: SlidingWindowRateLimiter, request: Request) -> bool:
        ip = request.client.host if request.client else "unknown"
        return limiter.allow(ip, self._now())

    async def _read_json_dict(
        self, request: Request, *, error_code: str = "invalid_request"
    ) -> dict[str, Any] | Response:
        body = bytearray()
        async for chunk in request.stream():
            if len(body) + len(chunk) > 4096:
                return _error(413, "payload_too_large")
            body.extend(chunk)
        try:
            data = json.loads(body or b"{}")
        except (ValueError, RecursionError):
            return _error(400, error_code)
        if not isinstance(data, dict):
            return _error(400, error_code)
        return data

    def _access(self, request: Request) -> Response:
        server_device_id = self._service.get_config().server_device_id
        token, _ = _credential(request)
        state = "unpaired"
        if token is not None:
            grant = self._service.verify_grant_token(server_device_id, token, access_mode="lan")
            state = "authorized" if grant else "revoked"
        return _json(
            {
                "mode": "lan",
                "serverDeviceId": server_device_id,
                "state": state,
                "label": read_hostname(socket.gethostname) or server_device_id,
            }
        )

    async def _create_pairing(self, request: Request) -> Response:
        parsed = await self._read_json_dict(request, error_code="invalid_request")
        if isinstance(parsed, Response):
            return parsed
        label = parsed.get("deviceLabel", "")
        if (
            not isinstance(label, str)
            or len(label) > 128
            or any(not char.isprintable() for char in label)
        ):
            return _error(400, "invalid_request")
        secret = request.headers.get(_CLAIM_HEADER)
        if secret is None:
            secret = secrets.token_urlsafe(32)
        elif not re.fullmatch(r"[A-Za-z0-9_-]{32,256}", secret):
            return _error(400, "invalid_pairing_claim")

        client_device_id = parsed.get("clientDeviceId")
        client_key_algorithm = parsed.get("clientKeyAlgorithm")
        client_public_key = parsed.get("clientPublicKey")
        client_proof = parsed.get("clientProof")
        client_proof_issued_at = parsed.get("clientProofIssuedAt")
        server_device_id = self._service.get_config().server_device_id
        try:
            verified_fingerprint = await run_in_threadpool(
                self._service.validate_pairing_proof,
                server_device_id=server_device_id,
                access_mode="lan",
                client_device_id=client_device_id,
                client_key_algorithm=client_key_algorithm,
                client_public_key=client_public_key,
                client_proof=client_proof,
                client_proof_issued_at=client_proof_issued_at,
            )
        except DeviceAuthError as exc:
            return _error(exc.status_code, exc.code)

        has_identity = verified_fingerprint is not None
        return await run_in_threadpool(
            self._broker.create,
            request,
            label.strip() or "Web Browser",
            secret,
            server_device_id=server_device_id,
            client_device_id=client_device_id if has_identity else None,
            client_key_algorithm=client_key_algorithm if has_identity else None,
            client_public_key=client_public_key if has_identity else None,
            client_proof=client_proof if has_identity else None,
            client_proof_issued_at=client_proof_issued_at if has_identity else None,
            verified_fingerprint=verified_fingerprint,
            verified_proof=True,
        )

    async def _auth_challenge(self, request: Request) -> Response:
        if not self._admit_auth_attempt(self._auth_challenge_limiter, request):
            return _error(429, "pairing_rate_limited")
        parsed = await self._read_json_dict(request, error_code="invalid_device_auth")
        if isinstance(parsed, Response):
            return parsed
        client_device_id = parsed.get("clientDeviceId")
        if not isinstance(client_device_id, str):
            return _error(400, "invalid_device_auth")
        try:
            challenge = await run_in_threadpool(
                self._service.issue_device_auth_challenge,
                client_device_id=client_device_id,
                access_mode="lan",
            )
        except DeviceAuthError as exc:
            return _error(exc.status_code, exc.code)
        return _json(
            {
                "challengeId": challenge.challenge_id,
                "nonce": challenge.nonce,
                "serverDeviceId": challenge.server_device_id,
                "expiresAt": format_rfc3339_utc(challenge.expires_at),
            }
        )

    async def _auth_exchange(self, request: Request) -> Response:
        if not self._admit_auth_attempt(self._auth_exchange_limiter, request):
            return _error(429, "pairing_rate_limited")
        parsed = await self._read_json_dict(request, error_code="invalid_device_auth")
        if isinstance(parsed, Response):
            return parsed
        challenge_id = parsed.get("challengeId")
        client_device_id = parsed.get("clientDeviceId")
        signature = parsed.get("signature")
        if (
            not isinstance(challenge_id, str)
            or not isinstance(client_device_id, str)
            or not isinstance(signature, str)
        ):
            return _error(400, "invalid_device_auth")
        try:
            grant, raw_token = await run_in_threadpool(
                self._service.exchange_device_auth,
                challenge_id=challenge_id,
                client_device_id=client_device_id,
                signature=signature,
                access_mode="lan",
            )
        except DeviceAuthError as exc:
            return _error(exc.status_code, exc.code)
        payload = {
            "status": "authorized",
            "serverDeviceId": grant.server_device_id,
            "grantId": grant.grant_id,
        }
        if request.headers.get(_FORMAT_HEADER) == "token":
            return _json({**payload, "grantToken": raw_token})
        response = _json(payload)
        _set_grant_cookie(response, raw_token)
        return response

    async def _websocket(
        self, connection: HTTPConnection, scope: Scope, receive: Receive, send: Send
    ) -> None:
        first = await receive()
        if first["type"] != "websocket.connect":
            return
        if not scope["path"].startswith("/api/"):
            await send({"type": "websocket.close", "code": 4403})
            return
        if not _same_origin(connection):
            await self._close_ws(send, 4403, "origin_forbidden")
            return
        revoked = asyncio.Event()
        loop = asyncio.get_running_loop()

        def kick() -> None:
            with suppress(RuntimeError):
                loop.call_soon_threadsafe(revoked.set)

        token, _ = _credential(connection)
        grant = None
        if token is not None:
            grant = await run_in_threadpool(
                self._registry.authorize, partial(self._verify, token), kick
            )
        try:
            if not grant:
                await self._close_ws(
                    send, 4401, "grant_missing" if token is None else "grant_revoked"
                )
            else:
                await self._run_socket(scope, receive, send, first, revoked)
        finally:
            if grant:
                self._registry.remove(grant.grant_id, kick)

    @staticmethod
    async def _close_ws(send: Send, code: int, reason: str, *, accepted: bool = False) -> None:
        if not accepted:
            await send({"type": "websocket.accept"})
        await send({"type": "websocket.close", "code": code, "reason": reason})

    async def _run_socket(
        self, scope: Scope, receive: Receive, send: Send, first: Message, revoked: asyncio.Event
    ) -> None:
        initial: Message | None = first
        accepted = False
        closed = False
        send_lock = asyncio.Lock()

        async def next_message() -> Message:
            nonlocal initial
            if initial is not None:
                result, initial = initial, None
                return result
            return await receive()

        async def forward(message: Message) -> None:
            nonlocal accepted, closed
            async with send_lock:
                if revoked.is_set() or closed:
                    return
                await send(message)
                if message["type"] == "websocket.accept":
                    accepted = True
                if message["type"] == "websocket.close":
                    closed = True

        async with create_task_group() as tasks:

            async def run_app() -> None:
                try:
                    if not revoked.is_set():
                        await self._app(scope, next_message, forward)
                finally:
                    if not revoked.is_set():
                        tasks.cancel_scope.cancel()

            tasks.start_soon(run_app)
            await revoked.wait()
            async with send_lock:
                if not closed:
                    await self._close_ws(send, 4401, "grant_revoked", accepted=accepted)
                    closed = True
            tasks.cancel_scope.cancel()


class LanAccessRuntime:
    """Adapter bridging RemoteAccessService's LanRuntimePort to LAN broker, gate, and registry."""

    def __init__(
        self,
        broker: LanPairingBroker,
        gate: LanAccessAsgiGate,
        registry: LanConnectionRegistry,
    ) -> None:
        self._broker = broker
        self._gate = gate
        self._registry = registry

    def send_pair_decision(self, result: PairingApprovalResult) -> None:
        self._broker.decide(result)

    def on_lan_disabled(self) -> None:
        self._broker.clear()
        self._gate.clear_rate_limits()

    def revoke_grant(self, grant: DeviceGrant) -> None:
        self._registry.revoke(grant)
