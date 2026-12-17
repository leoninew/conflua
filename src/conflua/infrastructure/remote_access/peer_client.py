from __future__ import annotations

import asyncio
import json
import logging
import re
import secrets
from dataclasses import dataclass, field, replace
from datetime import UTC, datetime
from http.cookiejar import CookieJar, DefaultCookiePolicy

import httpx2 as httpx

from conflua.application.dto.remote_access import (
    SERVER_DEVICE_ID_PATTERN,
    sanitize_printable_label,
)
from conflua.application.dto.remote_peers import (
    AccessState,
    PeerError,
    PeerGrant,
    PeerPairingTicket,
    PeerProjectRoomView,
    RemotePeerTarget,
)
from conflua.application.remote_access.ports import DeviceIdentityPort, DeviceIdentityStorePort
from conflua.infrastructure.remote_access.peer_proxy import (
    credential_cookie,
    is_grant_error,
    peer_url,
)

_SEGMENT = re.compile(r"[a-zA-Z0-9_-]{1,128}")
_TOKEN = re.compile(r"[a-zA-Z0-9_.~+/=-]{1,2048}")
_ROOMS_RESPONSE_LIMIT = 2 * 1024 * 1024
_ERROR_RESPONSE_LIMIT = 16384
LAN_ACCESS_TIMEOUT_SECONDS = 3.0
GATE_ACCESS_TIMEOUT_SECONDS = 8.0
DEFAULT_REQUEST_TIMEOUT_SECONDS = 15.0
logger = logging.getLogger(__name__)


def _text(body: dict[str, object], key: str, pattern: re.Pattern[str]) -> str:
    value = body.get(key)
    if not isinstance(value, str) or not pattern.fullmatch(value):
        raise PeerError(502, "invalid_peer_response")
    return value


def _peer_label(body: dict[str, object]) -> str | None:
    raw = body.get("label")
    if not isinstance(raw, str):
        return None
    cleaned = sanitize_printable_label(raw)
    return cleaned or None


def _server_device_id(
    body: dict[str, object],
    expected: str,
    *,
    target_id: str = "",
    base_url: str = "",
) -> str:
    value = _text(body, "serverDeviceId", SERVER_DEVICE_ID_PATTERN)
    if expected and value != expected:
        logger.warning(
            "peer_device_changed target_id=%s base_url=%s "
            "expected_server_device_id=%s actual_server_device_id=%s",
            target_id or "-",
            base_url or "-",
            expected,
            value,
        )
        raise PeerError(409, "peer_device_changed")
    return value


def _ticket(
    body: dict[str, object],
    expected: str,
    *,
    target_id: str = "",
    base_url: str = "",
) -> PeerPairingTicket:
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
        _server_device_id(body, expected, target_id=target_id, base_url=base_url),
    )


@dataclass(repr=False)
class _PairSession:
    claim: str | None
    cookies: httpx.Cookies = field(default_factory=httpx.Cookies)
    server_device_id: str = ""
    expiry: asyncio.TimerHandle | None = None


class RemotePeerClient:
    def __init__(
        self,
        *,
        transport: httpx.AsyncBaseTransport | None = None,
        max_sessions: int = 128,
        session_ttl: float = 600,
        device_identity: DeviceIdentityStorePort | None = None,
    ) -> None:
        self._transport = transport
        self._max_sessions = max_sessions
        self._session_ttl = session_ttl
        self._device_identity = device_identity
        self._creating = 0
        self._sessions: dict[tuple[str, str], _PairSession] = {}

    async def _resolve_identity(
        self, explicit: DeviceIdentityPort | None
    ) -> DeviceIdentityPort | None:
        if explicit is not None:
            return explicit
        if self._device_identity is not None:
            return await asyncio.to_thread(self._device_identity.get_or_create)
        return None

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
            headers["X-Conflua-Device"] = target.server_device_id
            if access and target.grant_token:
                cookies.set(f"conflua_grant_{target.server_device_id}", target.grant_token)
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
                        status if status in {400, 401, 403, 404, 405, 409, 410, 429} else 502,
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

    async def _fetch_access_body(
        self,
        target: RemotePeerTarget,
        *,
        access: bool,
        timeout_seconds: float,
    ) -> dict[str, object] | None:
        try:
            body, _ = await self._request(
                target, "GET", "access", access=access, timeout_seconds=timeout_seconds
            )
            return body
        except PeerError as error:
            if error.status in {404, 502, 503}:
                return None
            raise

    @staticmethod
    def _validate_probe_response(
        target: RemotePeerTarget,
        body: dict[str, object],
        *,
        expected_server_device_id: str,
        allow_authorized: bool,
    ) -> tuple[AccessState, str, str | None]:
        state = body.get("state")
        if state not in ("authorized", "unpaired", "revoked", "offline"):
            raise PeerError(502, "invalid_peer_response")
        server_device_id = _server_device_id(
            body,
            expected_server_device_id,
            target_id=target.target_id,
            base_url=target.base_url,
        )
        if state == "authorized" and not allow_authorized:
            raise PeerError(502, "invalid_peer_response")
        label = _peer_label(body) if target.mode == "lan" else None
        return state, server_device_id, label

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
        if target.mode == "lan" and target.grant_token and target.server_device_id:
            anon_body = await self._fetch_access_body(
                target, access=False, timeout_seconds=effective_timeout
            )
            if anon_body is None:
                return "offline", target.server_device_id, None
            anon_state, probed_id, anon_label = self._validate_probe_response(
                target,
                anon_body,
                expected_server_device_id=target.server_device_id,
                allow_authorized=False,
            )
            if anon_state == "offline":
                return "offline", probed_id, anon_label
            auth_body = await self._fetch_access_body(
                target, access=True, timeout_seconds=effective_timeout
            )
            if auth_body is None:
                return "offline", target.server_device_id, None
            return self._validate_probe_response(
                target,
                auth_body,
                expected_server_device_id=probed_id,
                allow_authorized=True,
            )

        send_access = bool(target.grant_token)
        body = await self._fetch_access_body(
            target, access=send_access, timeout_seconds=effective_timeout
        )
        if body is None:
            return "offline", target.server_device_id, None
        return self._validate_probe_response(
            target,
            body,
            expected_server_device_id=target.server_device_id,
            allow_authorized=send_access,
        )

    async def check_access(self, target: RemotePeerTarget) -> tuple[AccessState, str]:
        state, server_device_id, _ = await self.probe_access(target)
        return state, server_device_id

    async def fetch_rooms(
        self, target: RemotePeerTarget, *, timeout_seconds: float | None = None
    ) -> list[PeerProjectRoomView]:
        cookie_header = credential_cookie(target)
        url = peer_url(target, "room", b"")
        headers = {
            "Origin": target.base_url,
            "Accept-Encoding": "identity",
            "Cookie": cookie_header,
        }
        if target.mode == "gate":
            headers["X-Conflua-Device"] = target.server_device_id
        effective_timeout = (
            timeout_seconds
            if timeout_seconds is not None
            else (
                LAN_ACCESS_TIMEOUT_SECONDS if target.mode == "lan" else GATE_ACCESS_TIMEOUT_SECONDS
            )
        )
        try:
            async with (
                asyncio.timeout(effective_timeout),
                httpx.AsyncClient(
                    cookies=CookieJar(policy=DefaultCookiePolicy(allowed_domains=())),
                    transport=self._transport,
                    follow_redirects=False,
                    trust_env=False,
                    timeout=effective_timeout,
                ) as client,
                client.stream("GET", url, headers=headers) as response,
            ):
                encoding = response.headers.get("Content-Encoding", "identity").lower()
                if response.status_code == 401:
                    if encoding not in {"identity", "gzip", "deflate"}:
                        raise PeerError(502, "peer_request_rejected")
                    error_body = bytearray()
                    async for chunk in response.aiter_bytes():
                        if len(error_body) + len(chunk) > _ERROR_RESPONSE_LIMIT:
                            raise PeerError(502, "peer_request_rejected")
                        error_body.extend(chunk)
                    if is_grant_error(error_body, "identity"):
                        raise PeerError(401, "grant_revoked")
                    raise PeerError(502, "peer_request_rejected")
                if not response.is_success:
                    raise PeerError(502, "peer_request_rejected")
                if encoding != "identity":
                    raise PeerError(502, "invalid_peer_response")
                content = bytearray()
                async for chunk in response.aiter_bytes():
                    if len(content) + len(chunk) > _ROOMS_RESPONSE_LIMIT:
                        raise PeerError(502, "invalid_peer_response")
                    content.extend(chunk)
                payload = json.loads(content)
                if not isinstance(payload, list):
                    raise PeerError(502, "invalid_peer_response")
                rooms: list[PeerProjectRoomView] = []
                for item in payload:
                    if not isinstance(item, dict):
                        continue
                    room_id = item.get("id")
                    if not isinstance(room_id, str) or not room_id.strip():
                        continue
                    name = item.get("name")
                    workspace_path = item.get("workspacePath")
                    raw_workspace_path = item.get("rawWorkspacePath")
                    raw_repo_key = item.get("repositoryKey")
                    resolved_workspace = workspace_path if isinstance(workspace_path, str) else ""
                    resolved_raw_workspace = (
                        raw_workspace_path
                        if isinstance(raw_workspace_path, str)
                        else resolved_workspace
                    )
                    resolved_repo_key = (
                        raw_repo_key.strip()
                        if isinstance(raw_repo_key, str) and raw_repo_key.strip()
                        else None
                    )
                    rooms.append(
                        PeerProjectRoomView(
                            id=room_id,
                            name=name if isinstance(name, str) else "",
                            workspacePath=resolved_workspace,
                            rawWorkspacePath=resolved_raw_workspace,
                            repositoryKey=resolved_repo_key,
                        )
                    )
                return rooms
        except PeerError:
            raise
        except (httpx.RequestError, TimeoutError):
            raise PeerError(503, "peer_offline") from None
        except (ValueError, RecursionError):
            raise PeerError(502, "invalid_peer_response") from None

    async def create_pairing(
        self,
        target: RemotePeerTarget,
        device_label: str,
        *,
        device_identity: DeviceIdentityPort | None = None,
    ) -> PeerPairingTicket:
        if len(self._sessions) + self._creating >= self._max_sessions:
            raise PeerError(429, "pairing_rate_limited")
        self._creating += 1
        try:
            session = _PairSession(secrets.token_urlsafe(32) if target.mode == "lan" else None)
            payload: dict[str, str] = {"deviceLabel": device_label}
            identity = await self._resolve_identity(device_identity)
            if identity is not None:
                proof, issued_at = identity.sign_pairing_proof(
                    server_device_id=target.server_device_id,
                    access_mode=target.mode,
                )
                payload.update(
                    {
                        "clientDeviceId": identity.device_id,
                        "clientKeyAlgorithm": identity.key_algorithm,
                        "clientPublicKey": identity.public_key,
                        "clientProof": proof,
                        "clientProofIssuedAt": issued_at,
                    }
                )
            body, cookies = await self._request(
                target, "POST", "pairing", session=session, payload=payload
            )
            ticket = _ticket(
                body,
                target.server_device_id,
                target_id=target.target_id,
                base_url=target.base_url,
            )
            key = (target.target_id, ticket.requestId)
            if ticket.status != "pending" or key in self._sessions:
                raise PeerError(502, "invalid_peer_response")
            if target.mode == "gate":
                self._cookie(cookies, "conflua_claim")
                session.cookies = cookies
            session.server_device_id = ticket.serverDeviceId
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
        ticket = _ticket(
            body,
            session.server_device_id,
            target_id=target.target_id,
            base_url=target.base_url,
        )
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
        server_device_id = _server_device_id(
            body,
            session.server_device_id,
            target_id=target.target_id,
            base_url=target.base_url,
        )
        token = (
            self._cookie(cookies, f"conflua_grant_{server_device_id}")
            if target.mode == "gate"
            else _text(body, "grantToken", _TOKEN)
        )
        return PeerGrant(server_device_id, _text(body, "grantId", _SEGMENT), token)

    async def authenticate_device(
        self,
        target: RemotePeerTarget,
        server_device_id: str,
        *,
        device_identity: DeviceIdentityPort | None = None,
    ) -> PeerGrant:
        identity = await self._resolve_identity(device_identity)
        if identity is None or not server_device_id:
            raise PeerError(400, "invalid_device_auth")
        effective_target = (
            target
            if target.server_device_id
            else replace(target, server_device_id=server_device_id)
        )
        timeout = (
            LAN_ACCESS_TIMEOUT_SECONDS if target.mode == "lan" else GATE_ACCESS_TIMEOUT_SECONDS
        )
        challenge_body, _ = await self._request(
            effective_target,
            "POST",
            "auth/challenge",
            payload={"clientDeviceId": identity.device_id},
            timeout_seconds=timeout,
        )
        challenge_id = _text(challenge_body, "challengeId", _SEGMENT)
        nonce = _text(challenge_body, "nonce", _TOKEN)
        challenged_server_device = _server_device_id(
            challenge_body,
            server_device_id,
            target_id=effective_target.target_id,
            base_url=effective_target.base_url,
        )
        signature = identity.sign_auth_challenge(
            challenge_id=challenge_id,
            nonce=nonce,
            server_device_id=challenged_server_device,
            access_mode=target.mode,
        )
        exchange_body, cookies = await self._request(
            effective_target,
            "POST",
            "auth/exchange",
            claim=True,
            payload={
                "challengeId": challenge_id,
                "clientDeviceId": identity.device_id,
                "signature": signature,
            },
            timeout_seconds=timeout,
        )
        if exchange_body.get("status") != "authorized":
            raise PeerError(502, "invalid_peer_response")
        authorized_server_device = _server_device_id(
            exchange_body,
            challenged_server_device,
            target_id=effective_target.target_id,
            base_url=effective_target.base_url,
        )
        grant_id = _text(exchange_body, "grantId", _SEGMENT)
        token = (
            self._cookie(cookies, f"conflua_grant_{authorized_server_device}")
            if target.mode == "gate"
            else _text(exchange_body, "grantToken", _TOKEN)
        )
        return PeerGrant(authorized_server_device, grant_id, token)

    def _forget(self, key: tuple[str, str]) -> None:
        session = self._sessions.pop(key, None)
        if session and session.expiry:
            session.expiry.cancel()

    def clear(self, target_id: str | None = None) -> None:
        for key in list(self._sessions):
            if target_id is None or key[0] == target_id:
                self._forget(key)
