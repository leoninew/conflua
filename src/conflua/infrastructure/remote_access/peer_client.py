from __future__ import annotations

import asyncio
import json
import re
import secrets
from dataclasses import dataclass, field
from datetime import UTC, datetime

import httpx2 as httpx

from conflua.application.dto.remote_access import INSTANCE_ID_PATTERN
from conflua.application.dto.remote_peers import (
    AccessState,
    PeerError,
    PeerGrant,
    PeerPairingTicket,
    RemotePeerTarget,
)

_SEGMENT = re.compile(r"[a-zA-Z0-9_-]{1,128}")
_TOKEN = re.compile(r"[a-zA-Z0-9_.~+/=-]{1,2048}")
LAN_ACCESS_TIMEOUT_SECONDS = 3.0
GATE_ACCESS_TIMEOUT_SECONDS = 8.0
DEFAULT_REQUEST_TIMEOUT_SECONDS = 15.0


def _text(body: dict[str, object], key: str, pattern: re.Pattern[str]) -> str:
    value = body.get(key)
    if not isinstance(value, str) or not pattern.fullmatch(value):
        raise PeerError(502, "invalid_peer_response")
    return value


def _peer_label(body: dict[str, object]) -> str | None:
    raw = body.get("label")
    if not isinstance(raw, str):
        return None
    cleaned = "".join(ch for ch in raw if ch.isprintable()).strip()[:128]
    return cleaned or None


def _instance(body: dict[str, object], expected: str) -> str:
    value = _text(body, "instanceId", INSTANCE_ID_PATTERN)
    if expected and value != expected:
        raise PeerError(409, "peer_instance_changed")
    return value


def _ticket(body: dict[str, object], expected: str) -> PeerPairingTicket:
    raw_expiry = body.get("expiresAt")
    try:
        expires = datetime.fromisoformat(raw_expiry) if isinstance(raw_expiry, str) else None
    except ValueError:
        expires = None
    if expires is None or expires.tzinfo is None:
        raise PeerError(502, "invalid_peer_response")
    return PeerPairingTicket(
        _text(body, "requestId", _SEGMENT),
        _text(body, "confirmCode", re.compile(r"[0-9]{6}")),
        _text(body, "status", re.compile("pending|approved|rejected|expired|offline")),
        expires,
        _instance(body, expected),
    )


@dataclass(repr=False)
class _PairSession:
    claim: str | None
    cookies: httpx.Cookies = field(default_factory=httpx.Cookies)
    instance_id: str = ""
    expiry: asyncio.TimerHandle | None = None


class RemotePeerClient:
    def __init__(
        self,
        *,
        transport: httpx.AsyncBaseTransport | None = None,
        max_sessions: int = 128,
        session_ttl: float = 600,
    ) -> None:
        self._transport = transport
        self._max_sessions = max_sessions
        self._session_ttl = session_ttl
        self._creating = 0
        self._sessions: dict[tuple[str, str], _PairSession] = {}

    async def _request(
        self,
        target: RemotePeerTarget,
        method: str,
        path: str,
        *,
        session: _PairSession | None = None,
        claim: bool = False,
        access: bool = False,
        payload: dict[str, str] | None = None,
        timeout_seconds: float | None = None,
    ) -> tuple[dict[str, object], httpx.Cookies]:
        headers = {"Origin": target.base_url, "Accept-Encoding": "identity"}
        cookies = httpx.Cookies(session.cookies if session else None)
        if target.mode == "gate":
            headers["X-Conflua-Instance"] = target.instance_id
            if access and target.grant_token:
                cookies.set(f"conflua_grant_{target.instance_id}", target.grant_token)
        else:
            if access and target.grant_token:
                headers["Authorization"] = f"Bearer {target.grant_token}"
            if session and session.claim:
                headers["X-Conflua-Pairing-Claim"] = session.claim
            if claim:
                headers["X-Conflua-Claim-Format"] = "token"
        url = f"{target.base_url}/{target.mode}/{path}"
        effective_timeout = (
            timeout_seconds if timeout_seconds is not None else DEFAULT_REQUEST_TIMEOUT_SECONDS
        )
        try:
            async with (
                asyncio.timeout(effective_timeout),
                httpx.AsyncClient(
                    cookies=cookies,
                    transport=self._transport,
                    follow_redirects=False,
                    trust_env=False,
                    timeout=min(effective_timeout, 10.0),
                ) as client,
                client.stream(method, url, headers=headers, json=payload) as response,
            ):
                if not response.is_success:
                    status = response.status_code
                    raise PeerError(
                        status if status in {401, 403, 404, 409, 410, 429} else 502,
                        "peer_request_rejected",
                    )
                if response.headers.get("Content-Encoding", "identity").lower() != "identity":
                    raise PeerError(502, "invalid_peer_response")
                content = bytearray()
                async for chunk in response.aiter_bytes():
                    if len(content) + len(chunk) > 16384:
                        raise PeerError(502, "invalid_peer_response")
                    content.extend(chunk)
                body = json.loads(content)
                if not isinstance(body, dict):
                    raise PeerError(502, "invalid_peer_response")
                return body, response.cookies
        except (httpx.RequestError, TimeoutError):
            raise PeerError(503, "peer_offline") from None
        except (ValueError, RecursionError):
            raise PeerError(502, "invalid_peer_response") from None

    async def probe_access(
        self, target: RemotePeerTarget, *, timeout_seconds: float | None = None
    ) -> tuple[AccessState, str, str | None]:
        effective_timeout = (
            timeout_seconds
            if timeout_seconds is not None
            else (
                LAN_ACCESS_TIMEOUT_SECONDS if target.mode == "lan" else GATE_ACCESS_TIMEOUT_SECONDS
            )
        )
        try:
            body, _ = await self._request(
                target, "GET", "access", access=True, timeout_seconds=effective_timeout
            )
        except PeerError as error:
            if error.status in {404, 502, 503}:
                return "offline", target.instance_id, None
            raise
        state = body.get("state")
        if state not in ("authorized", "unpaired", "revoked", "offline") or (
            state == "authorized" and not target.grant_token
        ):
            raise PeerError(502, "invalid_peer_response")
        label = _peer_label(body) if target.mode == "lan" else None
        return state, _instance(body, target.instance_id), label

    async def check_access(self, target: RemotePeerTarget) -> tuple[AccessState, str]:
        state, instance_id, _ = await self.probe_access(target)
        return state, instance_id

    async def create_pairing(
        self, target: RemotePeerTarget, device_label: str
    ) -> PeerPairingTicket:
        if len(self._sessions) + self._creating >= self._max_sessions:
            raise PeerError(429, "pairing_rate_limited")
        self._creating += 1
        try:
            session = _PairSession(secrets.token_urlsafe(32) if target.mode == "lan" else None)
            body, cookies = await self._request(
                target, "POST", "pairing", session=session, payload={"deviceLabel": device_label}
            )
            ticket = _ticket(body, target.instance_id)
            key = (target.target_id, ticket.requestId)
            if ticket.status != "pending" or key in self._sessions:
                raise PeerError(502, "invalid_peer_response")
            if target.mode == "gate":
                self._cookie(cookies, "conflua_claim")
                session.cookies = cookies
            session.instance_id = ticket.instanceId
            lifetime = min(
                self._session_ttl, (ticket.expiresAt - datetime.now(UTC)).total_seconds()
            )
            if lifetime <= 0:
                raise PeerError(410, "pairing_expired")
            session.expiry = asyncio.get_running_loop().call_later(lifetime, self._forget, key)
            self._sessions[key] = session
            return ticket
        finally:
            self._creating -= 1

    @staticmethod
    def _cookie(cookies: httpx.Cookies, name: str) -> str:
        try:
            value = cookies.get(name)
        except httpx.CookieConflict:
            value = None
        if not value or not _TOKEN.fullmatch(value):
            raise PeerError(502, "invalid_peer_response")
        return value

    def _session(self, key: tuple[str, str]) -> _PairSession:
        session = self._sessions.get(key)
        if session is None or session.expiry is None:
            raise PeerError(410, "pairing_expired")
        if session.expiry.when() <= asyncio.get_running_loop().time():
            self._forget(key)
            raise PeerError(410, "pairing_expired")
        return session

    async def get_pairing_status(
        self, target: RemotePeerTarget, request_id: str
    ) -> PeerPairingTicket:
        key = (target.target_id, request_id)
        session = self._session(key)
        body, _ = await self._request(target, "GET", f"pairing/{request_id}", session=session)
        ticket = _ticket(body, session.instance_id)
        if ticket.requestId != request_id:
            raise PeerError(502, "invalid_peer_response")
        if ticket.status in {"expired", "rejected"}:
            self._forget(key)
        return ticket

    async def claim_pairing(self, target: RemotePeerTarget, request_id: str) -> PeerGrant:
        key = (target.target_id, request_id)
        session = self._session(key)
        body, cookies = await self._request(
            target, "POST", f"pairing/{request_id}/claim", session=session, claim=True
        )
        if self._session(key) is not session:
            raise PeerError(410, "pairing_expired")
        self._forget(key)
        if body.get("status") != "claimed":
            raise PeerError(502, "invalid_peer_response")
        instance_id = _instance(body, session.instance_id)
        token = (
            self._cookie(cookies, f"conflua_grant_{instance_id}")
            if target.mode == "gate"
            else _text(body, "grantToken", _TOKEN)
        )
        return PeerGrant(instance_id, _text(body, "grantId", _SEGMENT), token)

    def _forget(self, key: tuple[str, str]) -> None:
        session = self._sessions.pop(key, None)
        if session and session.expiry:
            session.expiry.cancel()

    def clear(self, target_id: str | None = None) -> None:
        for key in list(self._sessions):
            if target_id is None or key[0] == target_id:
                self._forget(key)
