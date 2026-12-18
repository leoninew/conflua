from __future__ import annotations

import threading
from collections.abc import Sequence
from dataclasses import replace
from datetime import datetime

from conflua.application.dto.preferences import (
    StoredRemoteAccessPreferences,
    StoredRemoteGateway,
)
from conflua.application.dto.remote_access import (
    RemoteGateway,
    RemoteInstanceConfig,
    default_gateway_label,
    ensure_gateway_for_url,
    sanitize_printable_label,
    stable_gateway_id,
    validate_gate_url,
)
from conflua.application.errors.remote_access import InvalidRemoteConfigError
from conflua.infrastructure.preferences.store import FilePreferencesStore
from conflua.infrastructure.remote_access.device_identity import DeviceIdentityStore


def _decode_gateways(
    stored: StoredRemoteAccessPreferences, *, gate_url: str
) -> tuple[RemoteGateway, ...]:
    gateways: list[RemoteGateway] = []
    seen_urls: set[str] = set()
    seen_ids: set[str] = set()
    for item in stored.gateways:
        try:
            normalized_url = validate_gate_url(item.url)
        except InvalidRemoteConfigError:
            continue
        if normalized_url in seen_urls:
            continue
        gateway_id = item.id.strip() or stable_gateway_id(normalized_url)
        if gateway_id in seen_ids:
            gateway_id = stable_gateway_id(normalized_url)
        cleaned_label = sanitize_printable_label(item.label)
        label = cleaned_label or default_gateway_label(normalized_url)
        seen_urls.add(normalized_url)
        seen_ids.add(gateway_id)
        gateways.append(RemoteGateway(id=gateway_id, label=label, url=normalized_url))
    normalized_gate_url = ""
    if gate_url:
        try:
            normalized_gate_url = validate_gate_url(gate_url)
        except InvalidRemoteConfigError:
            normalized_gate_url = ""
    return ensure_gateway_for_url(tuple(gateways), normalized_gate_url)


def _decode_lan_interfaces(raw: Sequence[str] | None) -> tuple[str, ...] | None:
    if raw is None:
        return None
    decoded: list[str] = []
    seen: set[str] = set()
    for item in raw:
        if not isinstance(item, str):
            continue
        cleaned = sanitize_printable_label(item, max_length=128)
        if not cleaned:
            continue
        key = cleaned.casefold()
        if key not in seen:
            seen.add(key)
            decoded.append(cleaned)
    return tuple(decoded)


class RemoteConfigStore:
    def __init__(
        self,
        *,
        preferences_store: FilePreferencesStore,
        device_identity_store: DeviceIdentityStore,
    ) -> None:
        self._preferences_store = preferences_store
        self._device_identity_store = device_identity_store
        self._lock = threading.RLock()

    @property
    def device_identity_store(self) -> DeviceIdentityStore:
        return self._device_identity_store

    def get_config(self) -> RemoteInstanceConfig:
        with self._lock:
            stored = self._preferences_store.get_remote_access()
            identity = self._device_identity_store.load()
            if stored is None and identity is None:
                return RemoteInstanceConfig()
            gate_url = str(stored.gate_url or "") if stored is not None else ""
            return RemoteInstanceConfig(
                enabled=bool(stored.enabled) if stored is not None else False,
                gate_url=gate_url,
                server_device_id=identity.device_id if identity is not None else "",
                device_secret=identity.device_secret if identity is not None else "",
                lan_enabled=(
                    bool(stored.lan_enabled)
                    if stored is not None and stored.lan_enabled is not None
                    else False
                ),
                lan_port=stored.lan_port if stored is not None else 9082,
                lan_host=stored.lan_host if stored is not None else "",
                lan_interfaces=(
                    _decode_lan_interfaces(stored.lan_interfaces) if stored is not None else None
                ),
                gateways=_decode_gateways(stored, gate_url=gate_url) if stored is not None else (),
            )

    def save_config(
        self,
        *,
        enabled: bool,
        gate_url: str,
        server_device_id: str,
        device_secret: str,
        updated_at: datetime,
        gateways: tuple[RemoteGateway, ...] | None = None,
    ) -> RemoteInstanceConfig:
        with self._lock:
            current = self.get_config()
            next_gateways = (
                ensure_gateway_for_url(current.gateways, gate_url) if gateways is None else gateways
            )
            return self._persist_config(
                replace(
                    current,
                    enabled=enabled,
                    gate_url=gate_url,
                    server_device_id=server_device_id,
                    device_secret=device_secret,
                    updated_at=updated_at,
                    gateways=next_gateways,
                )
            )

    def save_gateways(
        self,
        *,
        gateways: tuple[RemoteGateway, ...],
        gate_url: str | None = None,
        enabled: bool | None = None,
        server_device_id: str | None = None,
        device_secret: str | None = None,
        updated_at: datetime,
    ) -> RemoteInstanceConfig:
        with self._lock:
            current = self.get_config()
            return self._persist_config(
                replace(
                    current,
                    gateways=gateways,
                    gate_url=current.gate_url if gate_url is None else gate_url,
                    enabled=current.enabled if enabled is None else enabled,
                    server_device_id=(
                        current.server_device_id if server_device_id is None else server_device_id
                    ),
                    device_secret=(
                        current.device_secret if device_secret is None else device_secret
                    ),
                    updated_at=updated_at,
                )
            )

    def save_lan_config(
        self,
        *,
        enabled: bool,
        port: int,
        host: str,
        server_device_id: str,
        updated_at: datetime,
        interfaces: tuple[str, ...] | None = None,
    ) -> RemoteInstanceConfig:
        with self._lock:
            current = self.get_config()
            return self._persist_config(
                replace(
                    current,
                    lan_enabled=enabled,
                    lan_port=port,
                    lan_host=host,
                    lan_interfaces=(
                        current.lan_interfaces if interfaces is None else tuple(interfaces)
                    ),
                    server_device_id=server_device_id,
                    updated_at=updated_at,
                )
            )

    def set_enabled(self, enabled: bool, *, updated_at: datetime) -> RemoteInstanceConfig:
        with self._lock:
            return self._persist_config(
                replace(self.get_config(), enabled=enabled, updated_at=updated_at)
            )

    def _persist_config(self, config: RemoteInstanceConfig) -> RemoteInstanceConfig:
        resolved_server_device_id = config.server_device_id
        resolved_secret = config.device_secret
        if resolved_server_device_id or resolved_secret:
            identity = self._device_identity_store.ensure_identity(
                device_id=resolved_server_device_id,
                device_secret=resolved_secret,
            )
            resolved_server_device_id = identity.device_id
            resolved_secret = identity.device_secret
        self._preferences_store.update_remote_access(
            StoredRemoteAccessPreferences(
                enabled=config.enabled,
                gateUrl=config.gate_url,
                lanEnabled=config.lan_enabled,
                lanPort=config.lan_port,
                lanHost=config.lan_host,
                lanInterfaces=(
                    list(config.lan_interfaces) if config.lan_interfaces is not None else None
                ),
                gateways=[
                    StoredRemoteGateway(id=gw.id, label=gw.label, url=gw.url)
                    for gw in config.gateways
                ],
            )
        )
        return replace(
            config,
            server_device_id=resolved_server_device_id,
            device_secret=resolved_secret,
        )
