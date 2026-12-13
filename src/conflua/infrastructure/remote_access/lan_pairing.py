from __future__ import annotations

import hashlib
import logging
import secrets
import threading
from collections.abc import Callable
from dataclasses import dataclass, field
from datetime import UTC, datetime, timedelta
from http import HTTPStatus
from typing import Any
from uuid import uuid4

from starlette.requests import Request
from starlette.responses import JSONResponse, Response

from conflua.application.dto.remote_access import (
    DeviceGrant,
    PairingApprovalResult,
    PendingPairing,
)
from conflua.application.remote_access.pairing import MAX_PAIRING_TTL
from conflua.application.remote_access.service import RemoteAccessService

_PAIR_PATH = "/lan/pairing"
_CLAIM_COOKIE = "conflua_lan_pair_claim"
_GRANT_COOKIE = "conflua_lan_grant"
_CLAIM_HEADER = "x-conflua-pairing-claim"
_FORMAT_HEADER = "x-conflua-claim-format"
_TTL = min(timedelta(seconds=120), MAX_PAIRING_TTL)
_CLAIM_TTL = timedelta(seconds=60)
_WINDOW = timedelta(minutes=1)
_PAIRING_ATTEMPT_LIMIT = 10
_GRANT_COOKIE_MAX_AGE_SECONDS = 31536000


def _set_grant_cookie(response: Response, token: str) -> None:
    response.set_cookie(
        _GRANT_COOKIE,
        token,
        max_age=_GRANT_COOKIE_MAX_AGE_SECONDS,
        path="/",
        httponly=True,
        samesite="lax",
    )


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


class SlidingWindowRateLimiter:
    def __init__(self, *, limit: int, window: timedelta) -> None:
        self._limit = limit
        self._window = window
        self._lock = threading.Lock()
        self._attempts: dict[str, list[datetime]] = {}

    def _prune_locked(self, now: datetime) -> None:
        cutoff = now - self._window
        for key, attempts in list(self._attempts.items()):
            recent = [stamp for stamp in attempts if stamp > cutoff]
            if recent:
                self._attempts[key] = recent
            else:
                del self._attempts[key]

    def prune(self, now: datetime) -> None:
        with self._lock:
            self._prune_locked(now)

    def allow(self, key: str, now: datetime) -> bool:
        with self._lock:
            self._prune_locked(now)
            if len(self._attempts.get(key, ())) >= self._limit:
                return False
            self._attempts.setdefault(key, []).append(now)
            return True

    def clear(self) -> None:
        with self._lock:
            self._attempts.clear()


@dataclass
class _Ticket:
    pending: PendingPairing
    claim_digest: bytes = field(repr=False)
    status: str = "pending"
    grant_id: str = ""
    token: str | None = field(default=None, repr=False)
    claim_until: datetime | None = None

    def deadline(self) -> datetime:
        return self.claim_until or self.pending.expires_at

    def expire(self) -> None:
        self.status = "expired"
        self.token = None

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
        self._rate_limiter = SlidingWindowRateLimiter(
            limit=_PAIRING_ATTEMPT_LIMIT,
            window=_WINDOW,
        )

    def now(self) -> datetime:
        return self._now()

    def _prune_locked(self, now: datetime) -> None:
        self._rate_limiter.prune(now)
        for key, ticket in list(self._tickets.items()):
            if now >= ticket.deadline():
                ticket.expire()
            if now >= ticket.pending.expires_at + _WINDOW:
                del self._tickets[key]

    def clear(self) -> None:
        with self._lock:
            for ticket in self._tickets.values():
                ticket.expire()
            self._tickets.clear()
        self._rate_limiter.clear()

    def decide(self, result: PairingApprovalResult) -> None:
        with self._lock:
            now = self._now()
            self._prune_locked(now)
            ticket = self._tickets.get(result.request_id)
            if not ticket or ticket.status != "pending" or ticket.pending.expires_at <= now:
                return
            if not result.approved or not result.grant or not result.device_token:
                ticket.status = "rejected"
                return
            ticket.status = "approved"
            ticket.token = result.device_token
            ticket.grant_id = result.grant.grant_id
            ticket.claim_until = min(ticket.pending.expires_at, now + _CLAIM_TTL)

    def _admit(self, ip: str, now: datetime) -> bool:
        self._prune_locked(now)
        if len(self._tickets) >= 256:
            return False
        return self._rate_limiter.allow(ip, now)

    def create(
        self,
        request: Request,
        label: str,
        secret: str,
        *,
        server_device_id: str | None = None,
        client_device_id: str | None = None,
        client_key_algorithm: str | None = None,
        client_public_key: str | None = None,
        client_proof: str | None = None,
        client_proof_issued_at: str | None = None,
        verified_fingerprint: str | None = None,
        verified_proof: bool = False,
    ) -> Response:
        now = self._now()
        ip = request.client.host if request.client else "unknown"
        digest = hashlib.sha256(secret.encode()).digest()
        resolved_server_device_id = (
            server_device_id
            if server_device_id is not None
            else self._service.get_config().server_device_id
        )
        fallback_fp = hashlib.sha256(
            f"{ip}\n{request.headers.get('user-agent', '')}".encode()
        ).hexdigest()[:12]
        pending = PendingPairing(
            request_id=f"lan_{secrets.token_urlsafe(18)}",
            server_device_id=resolved_server_device_id,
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
        if not self._service.register_pair_request(pending, verified_proof=verified_proof):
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
            now = self._now()
            self._prune_locked(now)
            ticket = self._tickets.get(request_id)
            if not ticket or not secrets.compare_digest(
                ticket.claim_digest, hashlib.sha256(secret.encode()).digest()
            ):
                return _error(410, "pairing_expired")
            if now >= ticket.deadline():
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
        _set_grant_cookie(response, token)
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
