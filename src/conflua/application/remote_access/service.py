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
    validate_instance_id,
)
from conflua.application.errors.remote_access import (
    GatewayAlreadyExistsError,
    GatewayInUseError,
    GatewayNotFoundError,
    GrantNotFoundError,
    InvalidRemoteConfigError,
    PairingAlreadyDecidedError,
    PairingExpiredError,
    PairingNotFoundError,
)
from conflua.application.remote_access.ports import (
    LanListenerPort,
    RemoteAccessStorePort,
    RemoteAccessTunnelPort,
)

_MAX_DECIDED_HISTORY = 512
MAX_PAIRING_TTL = timedelta(minutes=3)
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
                if not config.instance_id:
                    config = self._store.save_lan_config(
                        enabled=True,
                        port=config.lan_port,
                        host=config.lan_host,
                        instance_id=generate_instance_id(),
                        updated_at=self._now_fn(),
                    )
                if self._lan_listener is not None:
                    self._lan_listener.apply_config(config)
            if config.enabled and self._tunnel is not None:
                self._tunnel.apply_config(config)

    def get_config(self) -> RemoteInstanceConfig:
        return self._store.get_config()

    def _ensure_identity(self, existing: RemoteInstanceConfig) -> tuple[str, str]:
        instance_id = (
            validate_instance_id(existing.instance_id)
            if existing.instance_id
            else generate_instance_id()
        )
        instance_secret = (
            existing.instance_secret
            if existing.instance_id == instance_id and existing.instance_secret
            else generate_instance_secret()
        )
        return instance_id, instance_secret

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
            instance_id=instance_id,
            instance_secret=instance_secret,
            updated_at=self._now_fn(),
            gateways=next_gateways,
        )
        if existing.instance_id and existing.instance_id != instance_id:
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
                instance_id, instance_secret = self._ensure_identity(existing)
                saved = self._store.save_gateways(
                    gateways=next_gateways,
                    gate_url=normalized_url,
                    enabled=True,
                    instance_id=instance_id,
                    instance_secret=instance_secret,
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
            instance_id, instance_secret = self._ensure_identity(existing)
            saved = self._store.save_gateways(
                gateways=existing.gateways,
                gate_url=target.url,
                enabled=True,
                instance_id=instance_id,
                instance_secret=instance_secret,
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
            validate_instance_id(existing.instance_id)
            if not existing.has_instance_secret:
                raise InvalidRemoteConfigError(
                    "instanceSecret is required before enabling remote access"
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
                instance_id=current.instance_id or (generate_instance_id() if enabled else ""),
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

    def register_pair_request(self, pending: PendingPairing) -> bool:
        now = self._now_fn()
        if pending.expires_at <= now:
            return False
        max_expires_at = now + MAX_PAIRING_TTL
        if pending.expires_at > max_expires_at:
            pending = replace(pending, expires_at=max_expires_at)
        with self._lock:
            config = self._store.get_config()
            if (
                not config.mode_enabled(pending.access_mode)
                or config.instance_id != pending.instance_id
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

        raw_token = generate_device_token()
        grant = self._store.create_grant(
            grant_id=generate_grant_id(),
            instance_id=pending.instance_id,
            device_label=pending.device_label,
            fingerprint=pending.fingerprint,
            token_hash=hash_token(raw_token),
            created_at=now,
            access_mode=pending.access_mode,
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
        self, instance_id: str, grant_token: str, *, access_mode: AccessMode = "gate"
    ) -> DeviceGrant | None:
        if not instance_id or not grant_token:
            return None
        config = self._store.get_config()
        if not config.mode_enabled(access_mode) or config.instance_id != instance_id:
            return None
        return self._store.verify_grant_token(
            instance_id=instance_id,
            token_hash=hash_token(grant_token),
            now=self._now_fn(),
            last_seen_throttle_seconds=self._last_seen_throttle_seconds,
            access_mode=access_mode,
        )

    def revoke_grant(self, grant_id: str) -> DeviceGrant:
        revoked = self._store.revoke_grant(grant_id, revoked_at=self._now_fn())
        if revoked is None:
            raise GrantNotFoundError(grant_id)
        with self._lock:
            self._session_revoked_grants[revoked.grant_id] = revoked
        if revoked.access_mode == "gate" and self._tunnel is not None:
            self._tunnel.revoke_grant_streams(grant_id)
        if self._on_grant_revoked is not None:
            self._on_grant_revoked(revoked)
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
