from __future__ import annotations

import threading
from collections.abc import Callable, Sequence
from dataclasses import replace
from datetime import UTC, datetime

from conflua.application.dto.remote_access import (
    AccessMode,
    AddGatewayRequest,
    DeviceAuthChallenge,
    DeviceGrant,
    LanInterface,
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
    aggregate_tunnel_statuses,
    ensure_gateway_for_url,
    generate_gateway_id,
    normalize_gateway_label,
    validate_gate_url,
    validate_server_device_id,
)
from conflua.application.errors.remote_access import (
    GatewayAlreadyExistsError,
    GatewayInUseError,
    GatewayNotFoundError,
    GrantNotFoundError,
    InvalidRemoteConfigError,
)
from conflua.application.remote_access.device_auth import (
    DEVICE_AUTH_CHALLENGE_TTL as DEVICE_AUTH_CHALLENGE_TTL,
)
from conflua.application.remote_access.device_auth import DeviceAuthCoordinator
from conflua.application.remote_access.identity import (
    _normalize_server_device_prefix as _normalize_server_device_prefix,
)
from conflua.application.remote_access.identity import (
    generate_device_secret as generate_device_secret,
)
from conflua.application.remote_access.identity import (
    generate_device_token as generate_device_token,
)
from conflua.application.remote_access.identity import (
    generate_grant_id as generate_grant_id,
)
from conflua.application.remote_access.identity import (
    generate_server_device_id as generate_server_device_id,
)
from conflua.application.remote_access.identity import (
    hash_token as hash_token,
)
from conflua.application.remote_access.pairing import (
    MAX_PAIRING_TTL as MAX_PAIRING_TTL,
)
from conflua.application.remote_access.pairing import PairingCoordinator
from conflua.application.remote_access.ports import (
    LanListenerPort,
    LanRuntimePort,
    RemoteAccessStorePort,
    RemoteAccessTunnelPort,
)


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
        self._lan_runtime: LanRuntimePort | None = None
        self._config_lock = threading.Lock()
        self._now_fn = now_fn
        self._on_state_changed = on_state_changed
        self._pairing = PairingCoordinator(store, now_fn=now_fn)
        self._device_auth = DeviceAuthCoordinator(
            store,
            last_seen_throttle_seconds=last_seen_throttle_seconds,
            now_fn=now_fn,
        )

    def attach_tunnel(self, tunnel: RemoteAccessTunnelPort) -> None:
        self._tunnel = tunnel

    def attach_lan_listener(self, listener: LanListenerPort) -> None:
        self._lan_listener = listener

    def set_lan_runtime(self, runtime: LanRuntimePort | None) -> None:
        self._lan_runtime = runtime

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

    def _resolve_identity(
        self,
        existing: RemoteInstanceConfig,
        *,
        requested_device_id: str | None = None,
        requested_secret: str | None = None,
    ) -> tuple[str, str]:
        raw_device_id = (requested_device_id or "").strip()
        if raw_device_id:
            server_device_id = validate_server_device_id(raw_device_id)
        elif existing.server_device_id:
            server_device_id = validate_server_device_id(existing.server_device_id)
        else:
            server_device_id = generate_server_device_id()

        incoming_secret = (requested_secret or "").strip()
        if incoming_secret:
            device_secret = incoming_secret
        elif existing.server_device_id == server_device_id and existing.device_secret:
            device_secret = existing.device_secret
        else:
            device_secret = generate_device_secret()
        return server_device_id, device_secret

    def _activate_gateway_locked(
        self,
        existing: RemoteInstanceConfig,
        *,
        gateways: tuple[RemoteGateway, ...],
        gate_url: str,
    ) -> None:
        server_device_id, device_secret = self._resolve_identity(existing)
        saved = self._store.save_gateways(
            gateways=gateways,
            gate_url=gate_url,
            enabled=True,
            server_device_id=server_device_id,
            device_secret=device_secret,
            updated_at=self._now_fn(),
        )
        if self._tunnel is not None:
            self._tunnel.apply_config(saved)

    @staticmethod
    def _find_gateway(config: RemoteInstanceConfig, gateway_id: str) -> RemoteGateway:
        normalized_id = gateway_id.strip()
        for gateway in config.gateways:
            if gateway.id == normalized_id:
                return gateway
        raise GatewayNotFoundError(normalized_id)

    def save_config(self, request: SaveRemoteConfigRequest) -> RemoteAccessSnapshot:
        with self._config_lock:
            self._save_gate_config(request)
        self.notify_state_changed()
        return self.get_snapshot()

    def _save_gate_config(self, request: SaveRemoteConfigRequest) -> None:
        raw_gate_url = request.gate_url.strip()
        gate_url = validate_gate_url(raw_gate_url) if raw_gate_url else ""
        existing = self._store.get_config()
        server_device_id, device_secret = self._resolve_identity(
            existing,
            requested_device_id=request.server_device_id,
            requested_secret=request.device_secret,
        )

        if not gate_url:
            next_enabled = False
        elif request.enabled is None:
            next_enabled = True
        else:
            next_enabled = bool(request.enabled)

        ensured_gateways = ensure_gateway_for_url(
            existing.gateways, gate_url, enabled=next_enabled
        )
        next_gateways = tuple(
            replace(gw, enabled=bool(next_enabled and gate_url and gw.url == gate_url))
            for gw in ensured_gateways
        )
        disabled_gateway_ids = [
            gw.id
            for gw in existing.gateways
            if gw.enabled and not any(item.id == gw.id and item.enabled for item in next_gateways)
        ]

        saved = self._store.save_config(
            enabled=next_enabled,
            gate_url=gate_url,
            server_device_id=server_device_id,
            device_secret=device_secret,
            updated_at=self._now_fn(),
            gateways=next_gateways,
        )
        if existing.server_device_id and existing.server_device_id != server_device_id:
            self._pairing.clear_all()
            self._device_auth.clear_all_challenges()
        elif not saved.enabled:
            self._clear_mode("gate")
        else:
            for disabled_id in disabled_gateway_ids:
                self._pairing.clear_gateway(disabled_id)
        if self._tunnel is not None:
            self._tunnel.apply_config(saved)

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
                enabled=bool(request.activate),
            )
            next_gateways = (*existing.gateways, gateway)
            if request.activate:
                self._activate_gateway_locked(
                    existing,
                    gateways=next_gateways,
                    gate_url=normalized_url,
                )
            else:
                self._store.save_gateways(gateways=next_gateways, updated_at=self._now_fn())
        self.notify_state_changed()
        return self.get_snapshot()

    def update_gateway(self, request: UpdateGatewayRequest) -> RemoteAccessSnapshot:
        with self._config_lock:
            existing = self._store.get_config()
            target = self._find_gateway(existing, request.gateway_id)
            if request.label is None and request.url is None and request.enabled is None:
                raise InvalidRemoteConfigError(
                    "At least one of label, url, or enabled must be provided"
                )
            if request.enabled is not None and not isinstance(request.enabled, bool):
                raise InvalidRemoteConfigError("enabled must be a boolean")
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
            next_enabled = target.enabled if request.enabled is None else request.enabled
            updated_gateway = RemoteGateway(
                id=target.id,
                label=next_label,
                url=next_url,
                enabled=next_enabled,
            )
            next_gateways = tuple(
                updated_gateway if gw.id == target.id else gw for gw in existing.gateways
            )
            url_changed = next_url != target.url
            enabled_changed = next_enabled != target.enabled
            enabled_gateways = [gw for gw in next_gateways if gw.enabled]

            server_device_id: str | None = None
            device_secret: str | None = None
            if next_enabled:
                server_device_id, device_secret = self._resolve_identity(existing)

            next_gate_url: str | None
            if enabled_gateways:
                if existing.gate_url == target.url and next_enabled:
                    next_gate_url = next_url
                elif any(gw.url == existing.gate_url for gw in enabled_gateways):
                    next_gate_url = existing.gate_url
                else:
                    next_gate_url = enabled_gateways[0].url
            elif target.enabled and not next_enabled:
                next_gate_url = ""
            elif existing.gate_url == target.url and url_changed:
                next_gate_url = next_url
            else:
                next_gate_url = None

            saved = self._store.save_gateways(
                gateways=next_gateways,
                gate_url=next_gate_url,
                enabled=bool(enabled_gateways),
                server_device_id=server_device_id,
                device_secret=device_secret,
                updated_at=self._now_fn(),
            )
            if target.enabled and not next_enabled:
                if not saved.enabled:
                    self._clear_mode("gate")
                else:
                    self._pairing.clear_gateway(target.id)
            elif target.enabled and next_enabled and url_changed:
                self._pairing.clear_gateway(target.id)

            if self._tunnel is not None and (enabled_changed or (next_enabled and url_changed)):
                self._tunnel.apply_config(saved)
        self.notify_state_changed()
        return self.get_snapshot()

    def select_gateway(self, gateway_id: str) -> RemoteAccessSnapshot:
        with self._config_lock:
            existing = self._store.get_config()
            target = self._find_gateway(existing, gateway_id)
            was_enabled = target.enabled
            next_gateways = tuple(
                replace(gw, enabled=True) if gw.id == target.id else gw for gw in existing.gateways
            )
            self._activate_gateway_locked(
                existing,
                gateways=next_gateways,
                gate_url=target.url,
            )
            if was_enabled and self._tunnel is not None:
                reconnect = getattr(self._tunnel, "reconnect_gateway", None)
                if callable(reconnect):
                    reconnect(target.id)
        self.notify_state_changed()
        return self.get_snapshot()

    def delete_gateway(self, gateway_id: str) -> RemoteAccessSnapshot:
        with self._config_lock:
            existing = self._store.get_config()
            target = self._find_gateway(existing, gateway_id)
            if target.enabled:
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
            self._set_gate_enabled(enabled)
        self.notify_state_changed()
        return self.get_snapshot()

    def _set_gate_enabled(self, enabled: bool) -> None:
        existing = self._store.get_config()
        if enabled:
            if existing.enabled_gateways:
                target_url = existing.enabled_gateways[0].url
            else:
                matched = next(
                    (
                        gw
                        for gw in existing.gateways
                        if existing.gate_url and gw.url == existing.gate_url
                    ),
                    None,
                )
                fallback = matched or next(iter(existing.gateways), None)
                target_url = fallback.url if fallback is not None else existing.gate_url
            validate_gate_url(target_url)
            validate_server_device_id(existing.server_device_id)
            if not existing.has_device_secret:
                raise InvalidRemoteConfigError(
                    "deviceSecret is required before enabling remote access"
                )
        updated = self._store.set_enabled(enabled, updated_at=self._now_fn())
        if not updated.enabled:
            self._clear_mode("gate")
        if self._tunnel is not None:
            self._tunnel.apply_config(updated)

    def _apply_lan_listener(
        self,
        config: RemoteInstanceConfig,
        *,
        interfaces: Sequence[LanInterface] | None = None,
    ) -> None:
        if self._lan_listener is None:
            return
        if interfaces is None:
            self._lan_listener.apply_config(config)
        else:
            self._lan_listener.apply_config(config, interfaces=interfaces)

    def save_lan_config(
        self,
        request: SaveLanConfigRequest,
        *,
        interfaces: Sequence[LanInterface] | None = None,
    ) -> RemoteAccessSnapshot:
        with self._config_lock:
            current = self._store.get_config()
            host = current.lan_host if request.host is None else request.host
            enabled = current.lan_enabled if request.enabled is None else request.enabled
            next_interfaces = current.lan_interfaces

            if request.interfaces is not None:
                next_interfaces = request.interfaces
                if request.interfaces == ():
                    enabled = False
                    host = ""
                elif request.enabled is None:
                    enabled = True
            else:
                if request.host == "" and request.enabled is None:
                    enabled = False
                    if next_interfaces is not None:
                        next_interfaces = ()
                elif request.host and next_interfaces is not None and interfaces is not None:
                    matched = next(
                        (item.label for item in interfaces if item.host == request.host),
                        None,
                    )
                    if matched is not None:
                        next_interfaces = (matched,)

            saved = self._store.save_lan_config(
                enabled=enabled,
                port=current.lan_port if request.port is None else request.port,
                host=host,
                interfaces=next_interfaces,
                server_device_id=(
                    current.server_device_id or (generate_server_device_id() if enabled else "")
                ),
                updated_at=self._now_fn(),
            )
            if not enabled:
                self._clear_mode("lan")
                if self._lan_runtime is not None:
                    self._lan_runtime.on_lan_disabled()
            self._apply_lan_listener(saved, interfaces=interfaces)
        self.notify_state_changed()
        return self.get_snapshot()

    def reconcile_lan_listener(
        self, interfaces: Sequence[LanInterface] | None = None
    ) -> RemoteAccessSnapshot:
        changed = False
        with self._config_lock:
            config = self._store.get_config()
            if self._lan_listener is not None:
                before = self._lan_listener.status()
                self._apply_lan_listener(config, interfaces=interfaces)
                changed = self._lan_listener.status() != before
        if changed:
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
        return self._pairing.validate_pairing_proof(
            server_device_id=server_device_id,
            access_mode=access_mode,
            client_device_id=client_device_id,
            client_key_algorithm=client_key_algorithm,
            client_public_key=client_public_key,
            client_proof=client_proof,
            client_proof_issued_at=client_proof_issued_at,
        )

    def register_pair_request(
        self, pending: PendingPairing, *, verified_proof: bool = False
    ) -> bool:
        config = self._store.get_config()
        registered = self._pairing.register_pair_request(
            pending,
            config=config,
            verified_proof=verified_proof,
            validate_proof=self.validate_pairing_proof,
        )
        if registered:
            self.notify_state_changed()
        return registered

    def approve_pairing(self, request_id: str) -> PairingApprovalResult:
        pending, result = self._pairing.approve_pairing(
            request_id, on_expired=self.notify_state_changed
        )
        self._send_pair_decision(pending, result)
        self.notify_state_changed()
        return result

    def reject_pairing(self, request_id: str) -> PairingApprovalResult:
        pending, result, expired = self._pairing.reject_pairing(request_id)
        if not expired:
            self._send_pair_decision(pending, result)
        self.notify_state_changed()
        return result

    def _send_pair_decision(self, pending: PendingPairing, result: PairingApprovalResult) -> None:
        if pending.access_mode == "lan":
            if self._lan_runtime is not None:
                self._lan_runtime.send_pair_decision(result)
        elif self._tunnel is not None:
            if pending.gateway_id is not None:
                self._tunnel.send_pair_decision(result, gateway_id=pending.gateway_id)
            else:
                self._tunnel.send_pair_decision(result)

    def verify_grant_token(
        self, server_device_id: str, grant_token: str, *, access_mode: AccessMode = "gate"
    ) -> DeviceGrant | None:
        return self._device_auth.verify_grant_token(
            server_device_id, grant_token, access_mode=access_mode
        )

    def issue_device_auth_challenge(
        self, *, client_device_id: str, access_mode: AccessMode
    ) -> DeviceAuthChallenge:
        return self._device_auth.issue_device_auth_challenge(
            client_device_id=client_device_id,
            access_mode=access_mode,
        )

    def exchange_device_auth(
        self,
        *,
        challenge_id: str,
        client_device_id: str,
        signature: str,
        access_mode: AccessMode,
    ) -> tuple[DeviceGrant, str]:
        grant, raw_token = self._device_auth.exchange_device_auth(
            challenge_id=challenge_id,
            client_device_id=client_device_id,
            signature=signature,
            access_mode=access_mode,
        )
        self.notify_state_changed()
        return grant, raw_token

    def _apply_revoked_grants(self, revoked_grants: list[DeviceGrant]) -> None:
        self._device_auth.record_revoked_grants(revoked_grants)
        for grant in revoked_grants:
            if grant.access_mode == "gate" and self._tunnel is not None:
                self._tunnel.revoke_grant_streams(grant.grant_id)
            if self._lan_runtime is not None:
                self._lan_runtime.revoke_grant(grant)

    def revoke_grant(self, grant_id: str) -> DeviceGrant:
        now = self._now_fn()
        revoked, revoked_grants = self._store.revoke_grant_and_device(grant_id, revoked_at=now)
        if revoked is None:
            raise GrantNotFoundError(grant_id)
        self._apply_revoked_grants(revoked_grants)
        self.notify_state_changed()
        return revoked

    def get_snapshot(self) -> RemoteAccessSnapshot:
        config = self._store.get_config()
        now = self._now_fn()
        pending = self._pairing.list_pending(now)
        session_revoked = self._device_auth.snapshot_session_revoked_grants()

        status_map: dict[str, TunnelStatus] = {}
        if self._tunnel is not None:
            status_by_gw_fn = getattr(self._tunnel, "status_by_gateway", None)
            raw_statuses = status_by_gw_fn() if callable(status_by_gw_fn) else None
            if isinstance(raw_statuses, dict):
                status_map = {
                    gw_id: st
                    for gw_id, st in raw_statuses.items()
                    if isinstance(gw_id, str) and isinstance(st, TunnelStatus)
                }

        if not config.enabled:
            tunnel_status = TunnelStatus(connection_status="disabled")
            gateway_statuses = tuple(
                (gw.id, TunnelStatus(connection_status="disabled")) for gw in config.gateways
            )
        elif self._tunnel is None:
            tunnel_status = TunnelStatus(connection_status="disconnected")
            gateway_statuses = tuple(
                (
                    gw.id,
                    TunnelStatus(
                        connection_status="disconnected" if gw.enabled else "disabled"
                    ),
                )
                for gw in config.gateways
            )
        else:
            fallback_status = self._tunnel.status()
            per_gateway: list[tuple[str, TunnelStatus]] = []
            enabled_statuses: list[TunnelStatus] = []
            for gw in config.gateways:
                if not gw.enabled:
                    st = TunnelStatus(connection_status="disabled")
                elif status_map:
                    st = status_map.get(gw.id, TunnelStatus(connection_status="disconnected"))
                    enabled_statuses.append(st)
                else:
                    st = fallback_status
                    enabled_statuses.append(st)
                per_gateway.append((gw.id, st))
            gateway_statuses = tuple(per_gateway)
            tunnel_status = (
                aggregate_tunnel_statuses(enabled_statuses)
                if enabled_statuses and status_map
                else fallback_status
            )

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
            gateway_statuses=gateway_statuses,
        )

    def _clear_mode(self, access_mode: AccessMode) -> None:
        self._pairing.clear_mode(access_mode)
        self._device_auth.clear_mode_challenges(access_mode)
