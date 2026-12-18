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


def _normalize_optional_gate_url(raw: str) -> str:
    if not raw:
        return ""
    try:
        return validate_gate_url(raw)
    except InvalidRemoteConfigError:
        return ""


def _decode_gateways(
    stored: StoredRemoteAccessPreferences, *, gate_url: str
) -> tuple[RemoteGateway, ...]:
    normalized_gate_url = _normalize_optional_gate_url(gate_url)
    has_explicit_gateway_enabled = any(item.enabled is not None for item in stored.gateways)
    legacy_enabled = bool(stored.enabled)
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
        item_enabled = (
            bool(item.enabled)
            if has_explicit_gateway_enabled
            else bool(
                legacy_enabled and normalized_gate_url and normalized_url == normalized_gate_url
            )
        )
        seen_urls.add(normalized_url)
        seen_ids.add(gateway_id)
        gateways.append(
            RemoteGateway(
                id=gateway_id,
                label=label,
                url=normalized_url,
                enabled=item_enabled,
            )
        )
    should_enable_ensured = bool(
        not has_explicit_gateway_enabled and legacy_enabled and normalized_gate_url
    )
    return ensure_gateway_for_url(
        tuple(gateways),
        normalized_gate_url,
        enabled=should_enable_ensured,
    )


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
            gateways = _decode_gateways(stored, gate_url=gate_url) if stored is not None else ()
            enabled_gateways = tuple(gw for gw in gateways if gw.enabled)
            normalized_gate_url = _normalize_optional_gate_url(gate_url)
            if enabled_gateways:
                effective_enabled = True
                effective_gate_url = (
                    gate_url
                    if normalized_gate_url
                    and any(gw.url == normalized_gate_url for gw in enabled_gateways)
                    else enabled_gateways[0].url
                )
            else:
                effective_enabled = False
                effective_gate_url = gate_url
            return RemoteInstanceConfig(
                enabled=effective_enabled,
                gate_url=effective_gate_url,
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
                gateways=gateways,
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
            if gateways is None:
                normalized_gate_url = _normalize_optional_gate_url(gate_url)
                next_gateways = ensure_gateway_for_url(
                    current.gateways, normalized_gate_url, enabled=enabled
                )
                if enabled and normalized_gate_url:
                    next_gateways = tuple(
                        replace(gw, enabled=True) if gw.url == normalized_gate_url else gw
                        for gw in next_gateways
                    )
                elif not enabled:
                    next_gateways = tuple(replace(gw, enabled=False) for gw in next_gateways)
            else:
                next_gateways = gateways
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
            current = self.get_config()
            if not enabled:
                next_gateways = tuple(replace(gw, enabled=False) for gw in current.gateways)
                return self._persist_config(
                    replace(
                        current,
                        enabled=False,
                        gateways=next_gateways,
                        updated_at=updated_at,
                    )
                )
            if current.enabled_gateways:
                return self._persist_config(
                    replace(current, enabled=True, updated_at=updated_at)
                )
            normalized_gate_url = _normalize_optional_gate_url(current.gate_url)
            gateways_pool = ensure_gateway_for_url(
                current.gateways, normalized_gate_url, enabled=False
            )
            target = next(
                (
                    gw
                    for gw in gateways_pool
                    if normalized_gate_url and gw.url == normalized_gate_url
                ),
                next(iter(gateways_pool), None),
            )
            if target is not None:
                next_gateways = tuple(
                    replace(gw, enabled=True) if gw.id == target.id else gw
                    for gw in gateways_pool
                )
                return self._persist_config(
                    replace(
                        current,
                        enabled=True,
                        gate_url=target.url,
                        gateways=next_gateways,
                        updated_at=updated_at,
                    )
                )
            return self._persist_config(
                replace(current, enabled=False, gateways=gateways_pool, updated_at=updated_at)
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
        enabled_gateways = tuple(gw for gw in config.gateways if gw.enabled)
        summary_enabled = bool(enabled_gateways)
        normalized_current_url = _normalize_optional_gate_url(config.gate_url)
        if enabled_gateways:
            if normalized_current_url and any(
                gw.url == normalized_current_url for gw in enabled_gateways
            ):
                summary_gate_url = config.gate_url
            else:
                summary_gate_url = enabled_gateways[0].url
        else:
            summary_gate_url = config.gate_url
        self._preferences_store.update_remote_access(
            StoredRemoteAccessPreferences(
                enabled=summary_enabled,
                gateUrl=summary_gate_url,
                lanEnabled=config.lan_enabled,
                lanPort=config.lan_port,
                lanHost=config.lan_host,
                lanInterfaces=(
                    list(config.lan_interfaces) if config.lan_interfaces is not None else None
                ),
                gateways=[
                    StoredRemoteGateway(
                        id=gw.id,
                        label=gw.label,
                        url=gw.url,
                        enabled=gw.enabled,
                    )
                    for gw in config.gateways
                ],
            )
        )
        return replace(
            config,
            enabled=summary_enabled,
            gate_url=summary_gate_url,
            server_device_id=resolved_server_device_id,
            device_secret=resolved_secret,
        )
