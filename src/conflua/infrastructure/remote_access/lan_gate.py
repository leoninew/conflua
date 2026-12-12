from __future__ import annotations

import asyncio
import hashlib
import json
import logging
import re
import secrets
import socket
import threading
from collections.abc import Callable
from contextlib import suppress
from dataclasses import dataclass, field
from datetime import UTC, datetime, timedelta
from functools import partial
from http import HTTPStatus
from typing import Any
from urllib.parse import urlsplit
from uuid import uuid4

from anyio import create_task_group
from starlette.concurrency import run_in_threadpool
from starlette.requests import HTTPConnection, Request
from starlette.responses import JSONResponse, RedirectResponse, Response

from conflua.application.dto.remote_access import (
    DeviceGrant,
    PairingApprovalResult,
    PendingPairing,
    read_hostname,
)
from conflua.application.errors.remote_access import DeviceAuthError
from conflua.application.remote_access.device_crypto import format_rfc3339_utc
from conflua.application.remote_access.service import MAX_PAIRING_TTL, RemoteAccessService
from conflua.infrastructure.remote_access.asgi_dispatch import (
    ASGIApp,
    Message,
    Receive,
    Scope,
    Send,
)

_PAIR_PATH = "/lan/pairing"
_AUTH_CHALLENGE_PATH = "/lan/auth/challenge"
_AUTH_EXCHANGE_PATH = "/lan/auth/exchange"
_CLAIM_COOKIE = "conflua_lan_pair_claim"
_GRANT_COOKIE = "conflua_lan_grant"
_CLAIM_HEADER = "x-conflua-pairing-claim"
_FORMAT_HEADER = "x-conflua-claim-format"
_SAFE_METHODS = {"GET", "HEAD", "OPTIONS"}
_TTL = min(timedelta(seconds=120), MAX_PAIRING_TTL)
_CLAIM_TTL = timedelta(seconds=60)
_WINDOW = timedelta(minutes=1)
_AUTH_CHALLENGE_LIMIT = 20


def _json(payload: dict[str, Any], status: int = 200) -> JSONResponse:
    return JSONResponse(payload, status, headers={"Cache-Control": "no-store"})


def _error(status: int, code: str) -> JSONResponse:
    request_id = f"req_{uuid4().hex}"
    response = _json(
        {"code": code, "error": HTTPStatus(status).phrase, "requestId": request_id}, status
    )
    response.headers["X-Request-Id"] = request_id
    if status == 429:
        response.headers["Retry-After"] = "60"
    return response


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


@dataclass
class _Ticket:
    pending: PendingPairing
    claim_digest: bytes = field(repr=False)
    status: str = "pending"
    grant_id: str = ""
    token: str | None = field(default=None, repr=False)
    timer: threading.Timer | None = field(default=None, repr=False)
    claim_until: datetime | None = None

    def expire(self) -> None:
        self.status = "expired"
        self.token = None
        if self.timer is not None:
            self.timer.cancel()
            self.timer = None

    def public(self) -> dict[str, str]:
        return {
            "requestId": self.pending.request_id,
            "serverDeviceId": self.pending.server_device_id,
            "confirmCode": self.pending.confirm_code,
            "status": self.status,
            "expiresAt": self.pending.expires_at.isoformat(),
        }


class LanPairingBroker:
    def __init__(
        self,
        service: RemoteAccessService,
        *,
        now: Callable[[], datetime] = lambda: datetime.now(UTC),
    ) -> None:
        self._service = service
        self._now = now
        self._lock = threading.Lock()
        self._tickets: dict[str, _Ticket] = {}
        self._attempts: dict[str, list[datetime]] = {}

    def _expire(self, request_id: str) -> None:
        with self._lock:
            ticket = self._tickets.get(request_id)
            if ticket:
                ticket.expire()

    def clear(self) -> None:
        with self._lock:
            for ticket in self._tickets.values():
                ticket.expire()
            self._tickets.clear()
            self._attempts.clear()

    def decide(self, result: PairingApprovalResult) -> None:
        with self._lock:
            ticket = self._tickets.get(result.request_id)
            now = self._now()
            if not ticket or ticket.status != "pending" or ticket.pending.expires_at <= now:
                return
            if not result.approved or not result.grant or not result.device_token:
                ticket.status = "rejected"
                return
            ticket.status = "approved"
            ticket.token = result.device_token
            ticket.grant_id = result.grant.grant_id
            ticket.claim_until = min(ticket.pending.expires_at, now + _CLAIM_TTL)
            ticket.timer = threading.Timer(
                (ticket.claim_until - now).total_seconds(), self._expire, (result.request_id,)
            )
            ticket.timer.daemon = True
            ticket.timer.start()

    def _admit(self, ip: str, now: datetime) -> bool:
        for address, attempts in list(self._attempts.items()):
            recent = [stamp for stamp in attempts if stamp > now - _WINDOW]
            if recent:
                self._attempts[address] = recent
            else:
                del self._attempts[address]
        for key, ticket in list(self._tickets.items()):
            if now >= ticket.pending.expires_at + _WINDOW:
                ticket.expire()
                del self._tickets[key]
        if len(self._tickets) >= 256 or len(self._attempts.get(ip, ())) >= 10:
            return False
        self._attempts.setdefault(ip, []).append(now)
        return True

    def create(
        self,
        request: Request,
        label: str,
        secret: str,
        *,
        client_device_id: str | None = None,
        client_key_algorithm: str | None = None,
        client_public_key: str | None = None,
        client_proof: str | None = None,
        client_proof_issued_at: str | None = None,
        verified_fingerprint: str | None = None,
    ) -> Response:
        now = self._now()
        ip = request.client.host if request.client else "unknown"
        digest = hashlib.sha256(secret.encode()).digest()
        server_device_id = self._service.get_config().server_device_id
        fallback_fp = hashlib.sha256(
            f"{ip}\n{request.headers.get('user-agent', '')}".encode()
        ).hexdigest()[:12]
        pending = PendingPairing(
            request_id=f"lan_{secrets.token_urlsafe(18)}",
            server_device_id=server_device_id,
            device_label=label,
            fingerprint=verified_fingerprint or fallback_fp,
            confirm_code=f"{secrets.randbelow(1_000_000):06d}",
            received_at=now,
            expires_at=now + _TTL,
            access_mode="lan",
            client_device_id=client_device_id,
            client_key_algorithm=client_key_algorithm,
            client_public_key=client_public_key,
            client_proof=client_proof,
            client_proof_issued_at=client_proof_issued_at,
        )
        ticket = _Ticket(pending, digest)
        with self._lock:
            if not self._admit(ip, now):
                return _error(429, "pairing_rate_limited")
            payload = ticket.public()
            self._tickets[pending.request_id] = ticket
        if not self._service.register_pair_request(pending):
            with self._lock:
                self._tickets.pop(pending.request_id, None)
            return _error(503, "device_offline")
        response = _json(payload, 201)
        response.set_cookie(
            _CLAIM_COOKIE,
            secret,
            max_age=int(_TTL.total_seconds()),
            path=_PAIR_PATH,
            httponly=True,
            samesite="lax",
        )
        return response

    def lookup(self, request: Request, request_id: str, *, claim: bool) -> Response:
        header = request.headers.get(_CLAIM_HEADER)
        secret = header if header is not None else request.cookies.get(_CLAIM_COOKIE, "")
        with self._lock:
            ticket = self._tickets.get(request_id)
            if not ticket or not secrets.compare_digest(
                ticket.claim_digest, hashlib.sha256(secret.encode()).digest()
            ):
                return _error(410, "pairing_expired")
            now = self._now()
            if now >= (ticket.claim_until or ticket.pending.expires_at):
                ticket.expire()
            if not claim:
                return _json(ticket.public())
            if ticket.status != "approved" or not ticket.token:
                return _error(410, "pairing_expired")
            token = ticket.token
            ticket.expire()
            del self._tickets[request_id]
            payload = {
                "status": "claimed",
                "serverDeviceId": ticket.pending.server_device_id,
                "grantId": ticket.grant_id,
            }
        if header is not None and request.headers.get(_FORMAT_HEADER) == "token":
            return _json({**payload, "grantToken": token})
        response = _json(payload)
        response.set_cookie(
            _GRANT_COOKIE, token, max_age=31536000, path="/", httponly=True, samesite="lax"
        )
        response.delete_cookie(_CLAIM_COOKIE, path=_PAIR_PATH, httponly=True, samesite="lax")
        return response


class LanConnectionRegistry:
    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._connections: dict[str, set[Callable[[], None]]] = {}

    def authorize(
        self, verify: Callable[[], DeviceGrant | None], kick: Callable[[], None]
    ) -> DeviceGrant | None:
        with self._lock:
            grant = verify()
            if grant:
                self._connections.setdefault(grant.grant_id, set()).add(kick)
            return grant

    def remove(self, grant_id: str, kick: Callable[[], None]) -> None:
        with self._lock:
            connections = self._connections.get(grant_id)
            if connections:
                connections.discard(kick)
                if not connections:
                    del self._connections[grant_id]

    def revoke(self, grant: DeviceGrant) -> None:
        if grant.access_mode != "lan":
            return
        with self._lock:
            connections = self._connections.pop(grant.grant_id, ())
        for kick in connections:
            try:
                kick()
            except Exception:
                logging.getLogger(__name__).exception("Failed to notify a revoked LAN connection")


class LanAccessAsgiGate:
    def __init__(
        self,
        app: ASGIApp,
        service: RemoteAccessService,
        broker: LanPairingBroker,
        registry: LanConnectionRegistry,
    ) -> None:
        self._app = app
        self._service = service
        self._broker = broker
        self._registry = registry
        self._auth_lock = threading.Lock()
        self._auth_challenge_attempts: dict[str, list[datetime]] = {}
        self._auth_exchange_attempts: dict[str, list[datetime]] = {}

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

    def _admit_auth_attempt(
        self, attempts_by_ip: dict[str, list[datetime]], request: Request
    ) -> bool:
        ip = request.client.host if request.client else "unknown"
        now = self._broker._now()
        with self._auth_lock:
            for address, attempts in list(attempts_by_ip.items()):
                recent = [stamp for stamp in attempts if stamp > now - _WINDOW]
                if recent:
                    attempts_by_ip[address] = recent
                else:
                    del attempts_by_ip[address]
            if len(attempts_by_ip.get(ip, ())) >= _AUTH_CHALLENGE_LIMIT:
                return False
            attempts_by_ip.setdefault(ip, []).append(now)
            return True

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
            client_device_id=client_device_id if has_identity else None,
            client_key_algorithm=client_key_algorithm if has_identity else None,
            client_public_key=client_public_key if has_identity else None,
            client_proof=client_proof if has_identity else None,
            client_proof_issued_at=client_proof_issued_at if has_identity else None,
            verified_fingerprint=verified_fingerprint,
        )

    async def _auth_challenge(self, request: Request) -> Response:
        if not self._admit_auth_attempt(self._auth_challenge_attempts, request):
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
        if not self._admit_auth_attempt(self._auth_exchange_attempts, request):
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
        response.set_cookie(
            _GRANT_COOKIE, raw_token, max_age=31536000, path="/", httponly=True, samesite="lax"
        )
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
