from __future__ import annotations

import hashlib
import re
import secrets
import socket
import threading
from collections import OrderedDict
from collections.abc import Callable
from datetime import UTC, datetime
from uuid import uuid4

from conflua.application.dto.remote_access import (
    DeviceGrant,
    PairingApprovalResult,
    PendingPairing,
    RemoteAccessSnapshot,
    RemoteInstanceConfig,
    SaveRemoteConfigRequest,
    TunnelStatus,
    validate_gate_url,
    validate_instance_id,
)
from conflua.application.errors.remote_access import (
    GrantNotFoundError,
    InvalidRemoteConfigError,
    PairingAlreadyDecidedError,
    PairingExpiredError,
    PairingNotFoundError,
)
from conflua.application.remote_access.ports import (
    RemoteAccessStorePort,
    RemoteAccessTunnelPort,
)

_MAX_DECIDED_HISTORY = 512
_INSTANCE_ID_MAX_LENGTH = 32
_INSTANCE_SUFFIX_LENGTH = 8
_INSTANCE_SUFFIX_ALPHABET = "0123456789abcdefghjkmnpqrstvwxyz"
_INSTANCE_PREFIX_MAX_LENGTH = _INSTANCE_ID_MAX_LENGTH - 1 - _INSTANCE_SUFFIX_LENGTH
_INSTANCE_PREFIX_FALLBACK = "pc"
_INVALID_PREFIX_CHARS = re.compile(r"[^a-z0-9_-]+")
_COLLAPSE_HYPHENS = re.compile(r"-{2,}")


def hash_token(token: str) -> str:
    return hashlib.sha256(token.encode("utf-8")).hexdigest()


def generate_device_token() -> str:
    return secrets.token_urlsafe(32)


def _normalize_instance_prefix(hostname: str | None) -> str:
    raw = hostname
    if raw is None:
        try:
            raw = socket.gethostname()
        except OSError:
            raw = ""
    short_host = raw.strip().split(".", 1)[0].lower()
    cleaned = _INVALID_PREFIX_CHARS.sub("-", short_host)
    cleaned = _COLLAPSE_HYPHENS.sub("-", cleaned).strip("-_")
    if len(cleaned) > _INSTANCE_PREFIX_MAX_LENGTH:
        cleaned = cleaned[:_INSTANCE_PREFIX_MAX_LENGTH].rstrip("-_")
    return cleaned or _INSTANCE_PREFIX_FALLBACK


def generate_instance_id(hostname: str | None = None) -> str:
    prefix = _normalize_instance_prefix(hostname)
    suffix = "".join(
        secrets.choice(_INSTANCE_SUFFIX_ALPHABET) for _ in range(_INSTANCE_SUFFIX_LENGTH)
    )
    return validate_instance_id(f"{prefix}-{suffix}")


def generate_instance_secret() -> str:
    return secrets.token_urlsafe(32)


def generate_grant_id() -> str:
    return f"grant_{uuid4().hex}"


def _default_now() -> datetime:
    return datetime.now(UTC)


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
        self._last_seen_throttle_seconds = max(0.0, last_seen_throttle_seconds)
        self._now_fn = now_fn
        self._on_state_changed = on_state_changed
        self._lock = threading.Lock()
        self._pending: dict[str, PendingPairing] = {}
        self._decided: OrderedDict[str, bool] = OrderedDict()

    def attach_tunnel(self, tunnel: RemoteAccessTunnelPort) -> None:
        self._tunnel = tunnel

    def set_on_state_changed(self, callback: Callable[[], None] | None) -> None:
        self._on_state_changed = callback

    def notify_state_changed(self) -> None:
        callback = self._on_state_changed
        if callback is not None:
            callback()

    def start(self) -> None:
        config = self._store.get_config()
        if config.enabled and self._tunnel is not None:
            self._tunnel.apply_config(config)

    def get_config(self) -> RemoteInstanceConfig:
        return self._store.get_config()

    def save_config(self, request: SaveRemoteConfigRequest) -> RemoteAccessSnapshot:
        raw_gate_url = request.gate_url.strip()
        gate_url = validate_gate_url(raw_gate_url) if raw_gate_url else ""
        existing = self._store.get_config()
        raw_instance_id = (request.instance_id or "").strip()
        if raw_instance_id:
            instance_id = validate_instance_id(raw_instance_id)
        elif existing.instance_id:
            instance_id = validate_instance_id(existing.instance_id)
        else:
            instance_id = generate_instance_id()

        incoming_secret = (request.instance_secret or "").strip()
        if incoming_secret:
            instance_secret = incoming_secret
        elif existing.instance_id == instance_id and existing.instance_secret:
            instance_secret = existing.instance_secret
        else:
            instance_secret = generate_instance_secret()

        if not gate_url:
            next_enabled = False
        elif request.enabled is None:
            next_enabled = True
        else:
            next_enabled = bool(request.enabled)

        saved = self._store.save_config(
            enabled=next_enabled,
            gate_url=gate_url,
            instance_id=instance_id,
            instance_secret=instance_secret,
            updated_at=self._now_fn(),
        )
        if existing.instance_id and existing.instance_id != instance_id:
            with self._lock:
                self._pending.clear()
        if not saved.enabled:
            with self._lock:
                self._pending.clear()
        if self._tunnel is not None:
            self._tunnel.apply_config(saved)
        self.notify_state_changed()
        return self.get_snapshot()

    def set_enabled(self, enabled: bool) -> RemoteAccessSnapshot:
        existing = self._store.get_config()
        if enabled:
            validate_gate_url(existing.gate_url)
            validate_instance_id(existing.instance_id)
            if not existing.has_instance_secret:
                raise InvalidRemoteConfigError(
                    "instanceSecret is required before enabling remote access"
                )
        updated = self._store.set_enabled(enabled, updated_at=self._now_fn())
        if not updated.enabled:
            with self._lock:
                self._pending.clear()
        if self._tunnel is not None:
            self._tunnel.apply_config(updated)
        self.notify_state_changed()
        return self.get_snapshot()

    def register_pair_request(self, pending: PendingPairing) -> bool:
        config = self._store.get_config()
        now = self._now_fn()
        if not config.enabled or config.instance_id != pending.instance_id:
            return False
        if pending.expires_at <= now:
            return False
        with self._lock:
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

        raw_token = generate_device_token()
        grant = self._store.create_grant(
            grant_id=generate_grant_id(),
            instance_id=pending.instance_id,
            device_label=pending.device_label,
            fingerprint=pending.fingerprint,
            token_hash=hash_token(raw_token),
            created_at=now,
        )
        result = PairingApprovalResult(
            request_id=request_id,
            approved=True,
            grant=grant,
            device_token=raw_token,
        )
        if self._tunnel is not None:
            self._tunnel.send_pair_decision(result)
        self.notify_state_changed()
        return result

    def reject_pairing(self, request_id: str) -> PairingApprovalResult:
        now = self._now_fn()
        with self._lock:
            if request_id in self._decided:
                raise PairingAlreadyDecidedError(request_id)
            pending = self._pending.pop(request_id, None)
            if pending is None:
                raise PairingNotFoundError(request_id)
            self._record_decided_locked(request_id, approved=False)
            expired = pending.expires_at <= now

        result = PairingApprovalResult(request_id=request_id, approved=False)
        if not expired and self._tunnel is not None:
            self._tunnel.send_pair_decision(result)
        self.notify_state_changed()
        return result

    def verify_grant_token(self, instance_id: str, grant_token: str) -> DeviceGrant | None:
        if not instance_id or not grant_token:
            return None
        config = self._store.get_config()
        if not config.enabled or config.instance_id != instance_id:
            return None
        return self._store.verify_grant_token(
            instance_id=instance_id,
            token_hash=hash_token(grant_token),
            now=self._now_fn(),
            last_seen_throttle_seconds=self._last_seen_throttle_seconds,
        )

    def revoke_grant(self, grant_id: str) -> DeviceGrant:
        revoked = self._store.revoke_grant(grant_id, revoked_at=self._now_fn())
        if revoked is None:
            raise GrantNotFoundError(grant_id)
        if self._tunnel is not None:
            self._tunnel.revoke_grant_streams(grant_id)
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
        tunnel_status = (
            self._tunnel.status()
            if self._tunnel is not None
            else TunnelStatus(connection_status="disconnected" if config.enabled else "disabled")
        )
        if not config.enabled:
            tunnel_status = TunnelStatus(connection_status="disabled")
        grants = tuple(self._store.list_grants())
        return RemoteAccessSnapshot(
            config=config,
            connection_status=tunnel_status.connection_status,
            last_error=tunnel_status.last_error,
            connected_at=tunnel_status.connected_at,
            pending_pairings=pending,
            grants=grants,
        )

    def _purge_expired_locked(self, now: datetime) -> None:
        expired_ids = [
            request_id for request_id, item in self._pending.items() if item.expires_at <= now
        ]
        for request_id in expired_ids:
            self._pending.pop(request_id, None)

    def _record_decided_locked(self, request_id: str, *, approved: bool) -> None:
        self._decided[request_id] = approved
        self._decided.move_to_end(request_id)
        while len(self._decided) > _MAX_DECIDED_HISTORY:
            self._decided.popitem(last=False)
