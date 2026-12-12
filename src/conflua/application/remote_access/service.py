from __future__ import annotations

import hashlib
import re
import secrets
import socket
import threading
from collections import OrderedDict
from collections.abc import Callable
from dataclasses import replace
from datetime import UTC, datetime, timedelta
from uuid import uuid4

from conflua.application.dto.remote_access import (
    AccessMode,
    AddGatewayRequest,
    DeviceAuthChallenge,
    DeviceGrant,
    LanListenerStatus,
    PairingApprovalResult,
    PendingPairing,
    RemoteAccessSnapshot,
    RemoteGateway,
    RemoteInstanceConfig,
    SaveLanConfigRequest,
    SaveRemoteConfigRequest,
    TunnelStatus,
    UpdateGatewayRequest,
    default_gateway_label,
    generate_gateway_id,
    normalize_gateway_label,
    validate_gate_url,
    validate_server_device_id,
)
from conflua.application.errors.remote_access import (
    DeviceAuthError,
    GatewayAlreadyExistsError,
    GatewayInUseError,
    GatewayNotFoundError,
    GrantNotFoundError,
    InvalidRemoteConfigError,
    PairingAlreadyDecidedError,
    PairingExpiredError,
    PairingNotFoundError,
)
from conflua.application.remote_access.device_crypto import (
    b64url_encode,
    is_valid_client_device_id,
    verify_device_auth_signature,
    verify_pairing_proof,
)
from conflua.application.remote_access.ports import (
    LanListenerPort,
    RemoteAccessStorePort,
    RemoteAccessTunnelPort,
)

_MAX_DECIDED_HISTORY = 512
_MAX_AUTH_CHALLENGES = 512
MAX_PAIRING_TTL = timedelta(minutes=3)
DEVICE_AUTH_CHALLENGE_TTL = timedelta(seconds=30)
_SERVER_DEVICE_ID_MAX_LENGTH = 32
_SERVER_DEVICE_SUFFIX_LENGTH = 8
_SERVER_DEVICE_SUFFIX_ALPHABET = "0123456789abcdefghjkmnpqrstvwxyz"
_SERVER_DEVICE_PREFIX_MAX_LENGTH = _SERVER_DEVICE_ID_MAX_LENGTH - 1 - _SERVER_DEVICE_SUFFIX_LENGTH
_SERVER_DEVICE_PREFIX_FALLBACK = "pc"
_INVALID_PREFIX_CHARS = re.compile(r"[^a-z0-9_-]+")
_COLLAPSE_HYPHENS = re.compile(r"-{2,}")


def hash_token(token: str) -> str:
    return hashlib.sha256(token.encode("utf-8")).hexdigest()


def generate_device_token() -> str:
    return secrets.token_urlsafe(32)


def _normalize_server_device_prefix(hostname: str | None) -> str:
    raw = hostname
    if raw is None:
        try:
            raw = socket.gethostname()
        except OSError:
            raw = ""
    short_host = raw.strip().split(".", 1)[0].lower()
    cleaned = _INVALID_PREFIX_CHARS.sub("-", short_host)
    cleaned = _COLLAPSE_HYPHENS.sub("-", cleaned).strip("-_")
    if len(cleaned) > _SERVER_DEVICE_PREFIX_MAX_LENGTH:
        cleaned = cleaned[:_SERVER_DEVICE_PREFIX_MAX_LENGTH].rstrip("-_")
    return cleaned or _SERVER_DEVICE_PREFIX_FALLBACK


def generate_server_device_id(hostname: str | None = None) -> str:
    prefix = _normalize_server_device_prefix(hostname)
    suffix = "".join(
        secrets.choice(_SERVER_DEVICE_SUFFIX_ALPHABET) for _ in range(_SERVER_DEVICE_SUFFIX_LENGTH)
    )
    return validate_server_device_id(f"{prefix}-{suffix}")


def generate_device_secret() -> str:
    return secrets.token_urlsafe(32)


def generate_grant_id() -> str:
    return f"grant_{uuid4().hex}"


def _default_now() -> datetime:
    return datetime.now(UTC)


class _PendingAuthChallenge:
    __slots__ = (
        "challenge_id",
        "nonce",
        "server_device_id",
        "access_mode",
        "client_device_id",
        "expires_at",
    )

    def __init__(
        self,
        *,
        challenge_id: str,
        nonce: str,
        server_device_id: str,
        access_mode: AccessMode,
        client_device_id: str,
        expires_at: datetime,
    ) -> None:
        self.challenge_id = challenge_id
        self.nonce = nonce
        self.server_device_id = server_device_id
        self.access_mode: AccessMode = access_mode
        self.client_device_id = client_device_id
        self.expires_at = expires_at


class RemoteAccessService:
    def __init__(
        self,
        store: RemoteAccessStorePort,
        *,
        tunnel: RemoteAccessTunnelPort | None = None,
        last_seen_throttle_seconds: float = 60.0,
        now_fn: Callable[[], datetime] = _default_now,
        on_state_changed: Callable[[], None] | None = None,
    ) -> None:
        self._store = store
        self._tunnel = tunnel
        self._lan_listener: LanListenerPort | None = None
        self._on_lan_decision: Callable[[PairingApprovalResult], None] | None = None
        self._on_lan_disabled: Callable[[], None] | None = None
        self._on_grant_revoked: Callable[[DeviceGrant], None] | None = None
        self._config_lock = threading.Lock()
        self._last_seen_throttle_seconds = max(0.0, last_seen_throttle_seconds)
        self._now_fn = now_fn
        self._on_state_changed = on_state_changed
        self._lock = threading.Lock()
        self._pending: dict[str, PendingPairing] = {}
        self._decided: OrderedDict[str, bool] = OrderedDict()
        self._session_revoked_grants: dict[str, DeviceGrant] = {}
        self._auth_challenges: OrderedDict[str, _PendingAuthChallenge] = OrderedDict()

    def attach_tunnel(self, tunnel: RemoteAccessTunnelPort) -> None:
        self._tunnel = tunnel

    def attach_lan_listener(self, listener: LanListenerPort) -> None:
        self._lan_listener = listener

    def set_on_lan_decision(self, callback: Callable[[PairingApprovalResult], None]) -> None:
        self._on_lan_decision = callback

    def set_on_lan_disabled(self, callback: Callable[[], None]) -> None:
        self._on_lan_disabled = callback

    def set_on_grant_revoked(self, callback: Callable[[DeviceGrant], None]) -> None:
        self._on_grant_revoked = callback

    def set_on_state_changed(self, callback: Callable[[], None] | None) -> None:
        self._on_state_changed = callback

    def notify_state_changed(self) -> None:
        callback = self._on_state_changed
        if callback is not None:
            callback()

    def start(self) -> None:
        with self._config_lock:
            config = self._store.get_config()
            if config.lan_enabled:
                if not config.server_device_id:
                    config = self._store.save_lan_config(
                        enabled=True,
                        port=config.lan_port,
                        host=config.lan_host,
                        server_device_id=generate_server_device_id(),
                        updated_at=self._now_fn(),
                    )
                if self._lan_listener is not None:
                    self._lan_listener.apply_config(config)
            if config.enabled and self._tunnel is not None:
                self._tunnel.apply_config(config)

    def get_config(self) -> RemoteInstanceConfig:
        return self._store.get_config()

    def _ensure_identity(self, existing: RemoteInstanceConfig) -> tuple[str, str]:
        server_device_id = (
            validate_server_device_id(existing.server_device_id)
            if existing.server_device_id
            else generate_server_device_id()
        )
        device_secret = (
            existing.device_secret
            if existing.server_device_id == server_device_id and existing.device_secret
            else generate_device_secret()
        )
        return server_device_id, device_secret

    def _find_gateway(self, config: RemoteInstanceConfig, gateway_id: str) -> RemoteGateway:
        normalized_id = gateway_id.strip()
        for gateway in config.gateways:
            if gateway.id == normalized_id:
                return gateway
        raise GatewayNotFoundError(normalized_id)

    def save_config(self, request: SaveRemoteConfigRequest) -> RemoteAccessSnapshot:
        with self._config_lock:
            return self._save_gate_config(request)

    def _save_gate_config(self, request: SaveRemoteConfigRequest) -> RemoteAccessSnapshot:
        raw_gate_url = request.gate_url.strip()
        gate_url = validate_gate_url(raw_gate_url) if raw_gate_url else ""
        existing = self._store.get_config()
        raw_server_device_id = (request.server_device_id or "").strip()
        if raw_server_device_id:
            server_device_id = validate_server_device_id(raw_server_device_id)
        elif existing.server_device_id:
            server_device_id = validate_server_device_id(existing.server_device_id)
        else:
            server_device_id = generate_server_device_id()

        incoming_secret = (request.device_secret or "").strip()
        if incoming_secret:
            device_secret = incoming_secret
        elif existing.server_device_id == server_device_id and existing.device_secret:
            device_secret = existing.device_secret
        else:
            device_secret = generate_device_secret()

        if not gate_url:
            next_enabled = False
        elif request.enabled is None:
            next_enabled = True
        else:
            next_enabled = bool(request.enabled)

        next_gateways = existing.gateways
        if gate_url and not any(gw.url == gate_url for gw in next_gateways):
            next_gateways = (
                *next_gateways,
                RemoteGateway(
                    id=generate_gateway_id(),
                    label=default_gateway_label(gate_url),
                    url=gate_url,
                ),
            )

        saved = self._store.save_config(
            enabled=next_enabled,
            gate_url=gate_url,
            server_device_id=server_device_id,
            device_secret=device_secret,
            updated_at=self._now_fn(),
            gateways=next_gateways,
        )
        if existing.server_device_id and existing.server_device_id != server_device_id:
            with self._lock:
                self._pending.clear()
        elif not saved.enabled:
            with self._lock:
                self._clear_mode_locked("gate")
        if self._tunnel is not None:
            self._tunnel.apply_config(saved)
        self.notify_state_changed()
        return self.get_snapshot()

    def add_gateway(self, request: AddGatewayRequest) -> RemoteAccessSnapshot:
        with self._config_lock:
            existing = self._store.get_config()
            normalized_url = validate_gate_url(request.url)
            if any(gw.url == normalized_url for gw in existing.gateways):
                raise GatewayAlreadyExistsError(normalized_url)
            label = normalize_gateway_label(request.label, normalized_url, allow_fallback=True)
            gateway = RemoteGateway(
                id=generate_gateway_id(),
                label=label,
                url=normalized_url,
            )
            next_gateways = (*existing.gateways, gateway)
            if request.activate:
                server_device_id, device_secret = self._ensure_identity(existing)
                saved = self._store.save_gateways(
                    gateways=next_gateways,
                    gate_url=normalized_url,
                    enabled=True,
                    server_device_id=server_device_id,
                    device_secret=device_secret,
                    updated_at=self._now_fn(),
                )
                if self._tunnel is not None:
                    self._tunnel.apply_config(saved)
            else:
                self._store.save_gateways(gateways=next_gateways, updated_at=self._now_fn())
        self.notify_state_changed()
        return self.get_snapshot()

    def update_gateway(self, request: UpdateGatewayRequest) -> RemoteAccessSnapshot:
        with self._config_lock:
            existing = self._store.get_config()
            target = self._find_gateway(existing, request.gateway_id)
            if request.label is None and request.url is None:
                raise InvalidRemoteConfigError("At least one of label or url must be provided")
            next_url = validate_gate_url(request.url) if request.url is not None else target.url
            if next_url != target.url and any(
                gw.id != target.id and gw.url == next_url for gw in existing.gateways
            ):
                raise GatewayAlreadyExistsError(next_url)
            next_label = (
                normalize_gateway_label(request.label, next_url, allow_fallback=False)
                if request.label is not None
                else target.label
            )
            updated_gateway = RemoteGateway(id=target.id, label=next_label, url=next_url)
            next_gateways = tuple(
                updated_gateway if gw.id == target.id else gw for gw in existing.gateways
            )
            url_changed = next_url != target.url
            is_selected = existing.gate_url == target.url
            saved = self._store.save_gateways(
                gateways=next_gateways,
                gate_url=next_url if (is_selected and url_changed) else None,
                updated_at=self._now_fn(),
            )
            if existing.enabled and is_selected and url_changed and self._tunnel is not None:
                self._tunnel.apply_config(saved)
        self.notify_state_changed()
        return self.get_snapshot()

    def select_gateway(self, gateway_id: str) -> RemoteAccessSnapshot:
        with self._config_lock:
            existing = self._store.get_config()
            target = self._find_gateway(existing, gateway_id)
            server_device_id, device_secret = self._ensure_identity(existing)
            saved = self._store.save_gateways(
                gateways=existing.gateways,
                gate_url=target.url,
                enabled=True,
                server_device_id=server_device_id,
                device_secret=device_secret,
                updated_at=self._now_fn(),
            )
            if self._tunnel is not None:
                self._tunnel.apply_config(saved)
        self.notify_state_changed()
        return self.get_snapshot()

    def delete_gateway(self, gateway_id: str) -> RemoteAccessSnapshot:
        with self._config_lock:
            existing = self._store.get_config()
            target = self._find_gateway(existing, gateway_id)
            if existing.enabled and existing.gate_url == target.url:
                raise GatewayInUseError(target.id)
            next_gateways = tuple(gw for gw in existing.gateways if gw.id != target.id)
            clear_gate_url = existing.gate_url == target.url
            self._store.save_gateways(
                gateways=next_gateways,
                gate_url="" if clear_gate_url else None,
                updated_at=self._now_fn(),
            )
        self.notify_state_changed()
        return self.get_snapshot()

    def set_enabled(self, enabled: bool) -> RemoteAccessSnapshot:
        with self._config_lock:
            return self._set_gate_enabled(enabled)

    def _set_gate_enabled(self, enabled: bool) -> RemoteAccessSnapshot:
        existing = self._store.get_config()
        if enabled:
            validate_gate_url(existing.gate_url)
            validate_server_device_id(existing.server_device_id)
            if not existing.has_device_secret:
                raise InvalidRemoteConfigError(
                    "deviceSecret is required before enabling remote access"
                )
        updated = self._store.set_enabled(enabled, updated_at=self._now_fn())
        if not updated.enabled:
            with self._lock:
                self._clear_mode_locked("gate")
        if self._tunnel is not None:
            self._tunnel.apply_config(updated)
        self.notify_state_changed()
        return self.get_snapshot()

    def save_lan_config(self, request: SaveLanConfigRequest) -> RemoteAccessSnapshot:
        with self._config_lock:
            current = self._store.get_config()
            host = current.lan_host if request.host is None else request.host
            enabled = current.lan_enabled if request.enabled is None else request.enabled
            if request.host == "" and request.enabled is None:
                enabled = False
            saved = self._store.save_lan_config(
                enabled=enabled,
                port=current.lan_port if request.port is None else request.port,
                host=host,
                server_device_id=(
                    current.server_device_id or (generate_server_device_id() if enabled else "")
                ),
                updated_at=self._now_fn(),
            )
            if not enabled:
                with self._lock:
                    self._clear_mode_locked("lan")
                if self._on_lan_disabled is not None:
                    self._on_lan_disabled()
            if self._lan_listener is not None:
                self._lan_listener.apply_config(saved)
        self.notify_state_changed()
        return self.get_snapshot()

    def validate_pairing_proof(
        self,
        *,
        server_device_id: str,
        access_mode: AccessMode,
        client_device_id: object,
        client_key_algorithm: object,
        client_public_key: object,
        client_proof: object,
        client_proof_issued_at: object,
    ) -> str | None:
        raw_fields = (
            client_device_id,
            client_key_algorithm,
            client_public_key,
            client_proof,
            client_proof_issued_at,
        )
        if all(field is None or field == "" for field in raw_fields):
            return None
        if not all(isinstance(field, str) and bool(field) for field in raw_fields):
            raise DeviceAuthError(400, "invalid_device_auth", "Incomplete device pairing identity")
        assert isinstance(client_device_id, str)
        assert isinstance(client_key_algorithm, str)
        assert isinstance(client_public_key, str)
        assert isinstance(client_proof, str)
        assert isinstance(client_proof_issued_at, str)
        return verify_pairing_proof(
            expected_server_device_id=server_device_id,
            access_mode=access_mode,
            client_device_id=client_device_id,
            client_key_algorithm=client_key_algorithm,
            client_public_key=client_public_key,
            client_proof=client_proof,
            client_proof_issued_at=client_proof_issued_at,
            now=self._now_fn(),
        )

    def register_pair_request(self, pending: PendingPairing) -> bool:
        now = self._now_fn()
        if pending.expires_at <= now:
            return False
        max_expires_at = now + MAX_PAIRING_TTL
        if pending.expires_at > max_expires_at:
            pending = replace(pending, expires_at=max_expires_at)
        try:
            verified_fingerprint = self.validate_pairing_proof(
                server_device_id=pending.server_device_id,
                access_mode=pending.access_mode,
                client_device_id=pending.client_device_id,
                client_key_algorithm=pending.client_key_algorithm,
                client_public_key=pending.client_public_key,
                client_proof=pending.client_proof,
                client_proof_issued_at=pending.client_proof_issued_at,
            )
        except DeviceAuthError:
            return False
        if verified_fingerprint is not None:
            pending = replace(pending, fingerprint=verified_fingerprint)
        with self._lock:
            config = self._store.get_config()
            if (
                not config.mode_enabled(pending.access_mode)
                or config.server_device_id != pending.server_device_id
            ):
                return False
            self._purge_expired_locked(now)
            if pending.request_id in self._decided or pending.request_id in self._pending:
                return False
            self._pending[pending.request_id] = pending
        self.notify_state_changed()
        return True

    def approve_pairing(self, request_id: str) -> PairingApprovalResult:
        now = self._now_fn()
        with self._lock:
            if request_id in self._decided:
                raise PairingAlreadyDecidedError(request_id)
            pending = self._pending.pop(request_id, None)
            self._purge_expired_locked(now)
            if pending is None:
                raise PairingNotFoundError(request_id)
            if pending.expires_at <= now:
                self._record_decided_locked(request_id, approved=False)
                expired = True
            else:
                self._record_decided_locked(request_id, approved=True)
                expired = False

        if expired:
            self.notify_state_changed()
            raise PairingExpiredError(request_id)

        if pending.client_device_id and pending.client_key_algorithm and pending.client_public_key:
            self._store.upsert_trusted_device(
                client_device_id=pending.client_device_id,
                server_device_id=pending.server_device_id,
                device_label=pending.device_label,
                key_algorithm=pending.client_key_algorithm,
                public_key=pending.client_public_key,
                fingerprint=pending.fingerprint,
                now=now,
            )

        raw_token = generate_device_token()
        grant = self._store.create_grant(
            grant_id=generate_grant_id(),
            server_device_id=pending.server_device_id,
            device_label=pending.device_label,
            fingerprint=pending.fingerprint,
            token_hash=hash_token(raw_token),
            created_at=now,
            access_mode=pending.access_mode,
            client_device_id=pending.client_device_id,
        )
        result = PairingApprovalResult(
            request_id=request_id,
            approved=True,
            grant=grant,
            device_token=raw_token,
        )
        self._send_pair_decision(pending, result)
        self.notify_state_changed()
        return result

    def reject_pairing(self, request_id: str) -> PairingApprovalResult:
        now = self._now_fn()
        with self._lock:
            if request_id in self._decided:
                raise PairingAlreadyDecidedError(request_id)
            pending = self._pending.pop(request_id, None)
            self._purge_expired_locked(now)
            if pending is None:
                raise PairingNotFoundError(request_id)
            self._record_decided_locked(request_id, approved=False)
            expired = pending.expires_at <= now

        result = PairingApprovalResult(request_id=request_id, approved=False)
        if not expired:
            self._send_pair_decision(pending, result)
        self.notify_state_changed()
        return result

    def _send_pair_decision(self, pending: PendingPairing, result: PairingApprovalResult) -> None:
        if pending.access_mode == "lan":
            if self._on_lan_decision is not None:
                self._on_lan_decision(result)
        elif self._tunnel is not None:
            self._tunnel.send_pair_decision(result)

    def verify_grant_token(
        self, server_device_id: str, grant_token: str, *, access_mode: AccessMode = "gate"
    ) -> DeviceGrant | None:
        if not server_device_id or not grant_token:
            return None
        config = self._store.get_config()
        if not config.mode_enabled(access_mode) or config.server_device_id != server_device_id:
            return None
        return self._store.verify_grant_token(
            server_device_id=server_device_id,
            token_hash=hash_token(grant_token),
            now=self._now_fn(),
            last_seen_throttle_seconds=self._last_seen_throttle_seconds,
            access_mode=access_mode,
        )

    def issue_device_auth_challenge(
        self, *, client_device_id: str, access_mode: AccessMode
    ) -> DeviceAuthChallenge:
        if access_mode not in ("lan", "gate") or not is_valid_client_device_id(client_device_id):
            raise DeviceAuthError(400, "invalid_device_auth", "Invalid device auth parameters")
        config = self._store.get_config()
        if not config.mode_enabled(access_mode) or not config.server_device_id:
            raise DeviceAuthError(503, "device_offline", "Target access mode is disabled")
        trusted = self._store.get_trusted_device(client_device_id)
        if (
            trusted is None
            or trusted.server_device_id != config.server_device_id
            or trusted.revoked_at is not None
        ):
            raise DeviceAuthError(401, "device_not_trusted", "Device is not trusted")

        now = self._now_fn()
        challenge_id = f"chl_{secrets.token_urlsafe(18)}"
        nonce = b64url_encode(secrets.token_bytes(32))
        expires_at = now + DEVICE_AUTH_CHALLENGE_TTL
        record = _PendingAuthChallenge(
            challenge_id=challenge_id,
            nonce=nonce,
            server_device_id=config.server_device_id,
            access_mode=access_mode,
            client_device_id=client_device_id,
            expires_at=expires_at,
        )
        with self._lock:
            self._purge_expired_challenges_locked(now)
            while len(self._auth_challenges) >= _MAX_AUTH_CHALLENGES:
                self._auth_challenges.popitem(last=False)
            self._auth_challenges[challenge_id] = record
        return DeviceAuthChallenge(
            challenge_id=challenge_id,
            nonce=nonce,
            server_device_id=config.server_device_id,
            expires_at=expires_at,
        )

    def exchange_device_auth(
        self,
        *,
        challenge_id: str,
        client_device_id: str,
        signature: str,
        access_mode: AccessMode,
    ) -> tuple[DeviceGrant, str]:
        if (
            access_mode not in ("lan", "gate")
            or not isinstance(challenge_id, str)
            or not challenge_id
            or len(challenge_id) > 128
            or not is_valid_client_device_id(client_device_id)
            or not isinstance(signature, str)
            or not signature
            or len(signature) > 512
        ):
            raise DeviceAuthError(
                400, "invalid_device_auth", "Invalid device auth exchange payload"
            )

        now = self._now_fn()
        with self._lock:
            self._purge_expired_challenges_locked(now)
            challenge = self._auth_challenges.pop(challenge_id, None)

        if challenge is None or challenge.expires_at <= now:
            raise DeviceAuthError(
                410, "auth_challenge_expired", "Auth challenge expired or missing"
            )
        if challenge.access_mode != access_mode or challenge.client_device_id != client_device_id:
            raise DeviceAuthError(
                401, "invalid_device_signature", "Challenge does not match device or mode"
            )

        config = self._store.get_config()
        if (
            not config.mode_enabled(access_mode)
            or config.server_device_id != challenge.server_device_id
        ):
            raise DeviceAuthError(503, "device_offline", "Target access mode is disabled")

        trusted = self._store.get_trusted_device(client_device_id)
        if (
            trusted is None
            or trusted.server_device_id != challenge.server_device_id
            or trusted.revoked_at is not None
        ):
            raise DeviceAuthError(401, "device_not_trusted", "Device is not trusted")

        if not verify_device_auth_signature(
            public_key=trusted.public_key,
            challenge_id=challenge_id,
            nonce=challenge.nonce,
            server_device_id=challenge.server_device_id,
            access_mode=access_mode,
            client_device_id=client_device_id,
            signature=signature,
        ):
            raise DeviceAuthError(401, "invalid_device_signature", "Invalid device signature")

        self._store.touch_trusted_device(client_device_id, now=now)
        raw_token = generate_device_token()
        grant = self._store.create_grant(
            grant_id=generate_grant_id(),
            server_device_id=challenge.server_device_id,
            device_label=trusted.device_label,
            fingerprint=trusted.fingerprint,
            token_hash=hash_token(raw_token),
            created_at=now,
            access_mode=access_mode,
            client_device_id=client_device_id,
        )
        self.notify_state_changed()
        return grant, raw_token

    def _apply_revoked_grants(self, revoked_grants: list[DeviceGrant]) -> None:
        with self._lock:
            for grant in revoked_grants:
                self._session_revoked_grants[grant.grant_id] = grant
        for grant in revoked_grants:
            if grant.access_mode == "gate" and self._tunnel is not None:
                self._tunnel.revoke_grant_streams(grant.grant_id)
            if self._on_grant_revoked is not None:
                self._on_grant_revoked(grant)

    def revoke_grant(self, grant_id: str) -> DeviceGrant:
        now = self._now_fn()
        revoked = self._store.revoke_grant(grant_id, revoked_at=now)
        if revoked is None:
            raise GrantNotFoundError(grant_id)
        revoked_grants = [revoked]
        if revoked.client_device_id:
            _, extra_revoked = self._store.revoke_trusted_device(
                revoked.client_device_id,
                server_device_id=revoked.server_device_id,
                revoked_at=now,
            )
            revoked_grants.extend(
                grant for grant in extra_revoked if grant.grant_id != revoked.grant_id
            )
        self._apply_revoked_grants(revoked_grants)
        self.notify_state_changed()
        return revoked

    def clear_pending_pairings(self) -> None:
        changed = False
        with self._lock:
            if self._pending:
                self._pending.clear()
                changed = True
        if changed:
            self.notify_state_changed()

    def get_snapshot(self) -> RemoteAccessSnapshot:
        config = self._store.get_config()
        now = self._now_fn()
        with self._lock:
            self._purge_expired_locked(now)
            pending = tuple(
                sorted(
                    self._pending.values(),
                    key=lambda item: (item.received_at, item.request_id),
                )
            )
            session_revoked = dict(self._session_revoked_grants)
        tunnel_status = (
            self._tunnel.status()
            if self._tunnel is not None
            else TunnelStatus(connection_status="disconnected" if config.enabled else "disabled")
        )
        if not config.enabled:
            tunnel_status = TunnelStatus(connection_status="disabled")
        active_grants = self._store.list_grants(include_revoked=False)
        active_ids = {grant.grant_id for grant in active_grants}
        grants = tuple(
            sorted(
                (
                    *active_grants,
                    *(
                        grant
                        for grant_id, grant in session_revoked.items()
                        if grant_id not in active_ids
                    ),
                ),
                key=lambda grant: (grant.created_at, grant.grant_id),
                reverse=True,
            )
        )
        return RemoteAccessSnapshot(
            config=config,
            connection_status=tunnel_status.connection_status,
            last_error=tunnel_status.last_error,
            connected_at=tunnel_status.connected_at,
            pending_pairings=pending,
            grants=grants,
            lan_status=(self._lan_listener.status() if self._lan_listener else LanListenerStatus()),
        )

    def _clear_mode_locked(self, access_mode: AccessMode) -> None:
        self._pending = {
            key: item for key, item in self._pending.items() if item.access_mode != access_mode
        }
        stale_challenges = [
            challenge_id
            for challenge_id, challenge in self._auth_challenges.items()
            if challenge.access_mode == access_mode
        ]
        for challenge_id in stale_challenges:
            self._auth_challenges.pop(challenge_id, None)

    def _purge_expired_locked(self, now: datetime) -> None:
        expired_ids = [
            request_id for request_id, item in self._pending.items() if item.expires_at <= now
        ]
        for request_id in expired_ids:
            self._pending.pop(request_id, None)

    def _purge_expired_challenges_locked(self, now: datetime) -> None:
        expired_ids = [
            challenge_id
            for challenge_id, item in self._auth_challenges.items()
            if item.expires_at <= now
        ]
        for challenge_id in expired_ids:
            self._auth_challenges.pop(challenge_id, None)

    def _record_decided_locked(self, request_id: str, *, approved: bool) -> None:
        self._decided[request_id] = approved
        self._decided.move_to_end(request_id)
        while len(self._decided) > _MAX_DECIDED_HISTORY:
            self._decided.popitem(last=False)
