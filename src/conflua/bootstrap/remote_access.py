from __future__ import annotations

import asyncio
import logging
import threading
from collections.abc import Callable, MutableMapping
from contextlib import suppress
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

from conflua.application.dto.remote_access import (
    DeviceGrant,
    PendingPairing,
    RemoteAccessSnapshot,
    SaveRemoteConfigRequest,
)
from conflua.application.remote_access.service import (
    RemoteAccessService,
    generate_instance_id,
    generate_instance_secret,
)
from conflua.bootstrap.preferences import resolve_preferences_path
from conflua.bootstrap.settings import Settings
from conflua.infrastructure.preferences.store import FilePreferencesStore
from conflua.infrastructure.remote_access.asgi_dispatch import ASGIApp
from conflua.infrastructure.remote_access.dependencies import (
    create_remote_access_service,
    create_remote_access_store,
    create_remote_access_tunnel,
)
from conflua.infrastructure.remote_access.store import SqliteRemoteAccessStore
from conflua.infrastructure.remote_access.tunnel import ConnectFn, RemoteAccessTunnelClient

logger = logging.getLogger("conflua.desktop.remote_access")

_REMOTE_ACCESS_UPDATED_SCRIPT = (
    "window.__confluaRemoteAccessUpdated && window.__confluaRemoteAccessUpdated()"
)


def _format_dt(value: datetime | None) -> str | None:
    if value is None:
        return None
    normalized = value.astimezone(UTC) if value.tzinfo is not None else value.replace(tzinfo=UTC)
    return normalized.isoformat().replace("+00:00", "Z")


def _serialize_pending(item: PendingPairing) -> dict[str, Any]:
    return {
        "requestId": item.request_id,
        "instanceId": item.instance_id,
        "deviceLabel": item.device_label,
        "fingerprint": item.fingerprint,
        "confirmCode": item.confirm_code,
        "receivedAt": _format_dt(item.received_at),
        "expiresAt": _format_dt(item.expires_at),
    }


def _serialize_grant(grant: DeviceGrant) -> dict[str, Any]:
    return {
        "grantId": grant.grant_id,
        "instanceId": grant.instance_id,
        "deviceLabel": grant.device_label,
        "fingerprint": grant.fingerprint,
        "createdAt": _format_dt(grant.created_at),
        "firstUsedAt": _format_dt(grant.first_used_at),
        "lastSeenAt": _format_dt(grant.last_seen_at),
        "revokedAt": _format_dt(grant.revoked_at),
        "status": grant.status,
    }


def snapshot_to_bridge_dict(snapshot: RemoteAccessSnapshot) -> dict[str, Any]:
    return {
        "config": {
            "enabled": snapshot.config.enabled,
            "gateUrl": snapshot.config.gate_url,
            "instanceId": snapshot.config.instance_id,
            "hasInstanceSecret": snapshot.config.has_instance_secret,
            "pairingUrl": snapshot.config.pairing_url or None,
        },
        "connectionStatus": snapshot.connection_status,
        "lastError": snapshot.last_error,
        "connectedAt": _format_dt(snapshot.connected_at),
        "pendingPairings": [_serialize_pending(item) for item in snapshot.pending_pairings],
        "grants": [_serialize_grant(grant) for grant in snapshot.grants],
    }


class DesktopRemoteAccessBridge:
    def __init__(self, service: RemoteAccessService) -> None:
        self._service = service
        self._window: Any = None
        self._notify_lock = threading.Lock()
        self._notify_pending = False
        self._notify_running = False
        self._closed = False

    def attach_window(self, window: Any) -> None:
        with self._notify_lock:
            self._window = window

    def close(self) -> None:
        with self._notify_lock:
            self._closed = True
            self._notify_pending = False
            self._window = None

    def notify_ui(self) -> None:
        with self._notify_lock:
            if self._closed or self._window is None:
                return
            self._notify_pending = True
            if self._notify_running:
                return
            self._notify_running = True
        thread = threading.Thread(
            target=self._drain_notifications,
            name="conflua-remote-ui-notify",
            daemon=True,
        )
        thread.start()

    def _drain_notifications(self) -> None:
        while True:
            with self._notify_lock:
                if self._closed or self._window is None or not self._notify_pending:
                    self._notify_running = False
                    return
                self._notify_pending = False
                window = self._window
            with suppress(Exception):
                window.evaluate_js(_REMOTE_ACCESS_UPDATED_SCRIPT)

    def remote_access_get_state(self) -> dict[str, Any]:
        return snapshot_to_bridge_dict(self._service.get_snapshot())

    def remote_access_save_config(self, payload: dict[str, Any]) -> dict[str, Any]:
        if not isinstance(payload, dict):
            raise ValueError("Remote access configuration payload must be an object")
        gate_url = payload.get("gateUrl")
        instance_id = payload.get("instanceId")
        instance_secret = payload.get("instanceSecret")
        enabled = payload.get("enabled")
        if not isinstance(gate_url, str):
            raise ValueError("gateUrl must be a string")
        if instance_id is not None and not isinstance(instance_id, str):
            raise ValueError("instanceId must be a string when provided")
        if instance_secret is not None and not isinstance(instance_secret, str):
            raise ValueError("instanceSecret must be a string when provided")
        if enabled is not None and not isinstance(enabled, bool):
            raise ValueError("enabled must be a boolean when provided")
        snapshot = self._service.save_config(
            SaveRemoteConfigRequest(
                gate_url=gate_url,
                instance_id=instance_id,
                instance_secret=instance_secret,
                enabled=enabled,
            )
        )
        return snapshot_to_bridge_dict(snapshot)

    def remote_access_set_enabled(self, enabled: bool) -> dict[str, Any]:
        if not isinstance(enabled, bool):
            raise ValueError("enabled must be a boolean")
        return snapshot_to_bridge_dict(self._service.set_enabled(enabled))

    def remote_access_approve_pairing(self, request_id: str) -> dict[str, Any]:
        if not isinstance(request_id, str) or not request_id.strip():
            raise ValueError("requestId must be a non-empty string")
        self._service.approve_pairing(request_id.strip())
        return snapshot_to_bridge_dict(self._service.get_snapshot())

    def remote_access_reject_pairing(self, request_id: str) -> dict[str, Any]:
        if not isinstance(request_id, str) or not request_id.strip():
            raise ValueError("requestId must be a non-empty string")
        self._service.reject_pairing(request_id.strip())
        return snapshot_to_bridge_dict(self._service.get_snapshot())

    def remote_access_revoke_grant(self, grant_id: str) -> dict[str, Any]:
        if not isinstance(grant_id, str) or not grant_id.strip():
            raise ValueError("grantId must be a non-empty string")
        self._service.revoke_grant(grant_id.strip())
        return snapshot_to_bridge_dict(self._service.get_snapshot())


class DesktopRemoteAccessRuntime:
    def __init__(
        self,
        *,
        store: SqliteRemoteAccessStore,
        service: RemoteAccessService,
        tunnel: RemoteAccessTunnelClient | None,
        bridge: DesktopRemoteAccessBridge,
    ) -> None:
        self.store = store
        self.service = service
        self.tunnel = tunnel
        self.bridge = bridge
        self._closed = False
        self._lock = threading.Lock()

    def attach_window(self, window: Any) -> None:
        self.bridge.attach_window(window)

    def start(self) -> None:
        self.service.start()

    async def close_async(self) -> None:
        self.bridge.close()
        if self.tunnel is not None:
            await self.tunnel.close_async()

    def close(self) -> None:
        with self._lock:
            if self._closed:
                return
            self._closed = True
        self.bridge.close()
        if self.tunnel is not None:
            with suppress(Exception):
                self.tunnel.close()
        with suppress(Exception):
            self.store.close()


async def _noop_asgi_app(
    scope: MutableMapping[str, Any],
    receive: Callable[[], Any],
    send: Callable[[MutableMapping[str, Any]], Any],
) -> None:
    raise RuntimeError("Local FastAPI ASGI app is unavailable")


def create_desktop_remote_access(
    *,
    app: ASGIApp | None,
    loop: asyncio.AbstractEventLoop | None,
    user_root: Path,
    settings: Settings,
    db_path: Path | None = None,
    preferences_store: FilePreferencesStore | None = None,
    connect_fn: ConnectFn | None = None,
) -> DesktopRemoteAccessRuntime:
    resolved_db = (db_path or (user_root / "remote_access.db")).resolve()
    resolved_prefs = preferences_store or FilePreferencesStore(
        resolve_preferences_path(settings, user_root=user_root)
    )
    store = create_remote_access_store(resolved_db, preferences_store=resolved_prefs)
    app_config = settings.to_app_config()
    service = create_remote_access_service(
        store,
        last_seen_throttle_seconds=app_config.remote_access.last_seen_throttle_seconds,
    )
    bridge = DesktopRemoteAccessBridge(service)
    service.set_on_state_changed(bridge.notify_ui)

    existing = store.get_config()
    seed = settings.remote_access
    seed_secret = seed.instance_secret.get_secret_value().strip() if seed.instance_secret else ""

    gate_url = existing.gate_url or seed.gate_url
    instance_id = existing.instance_id or seed.instance_id
    instance_secret = existing.instance_secret or seed_secret
    enabled = (
        existing.enabled
        if (existing.gate_url or existing.instance_id or existing.has_instance_secret)
        else bool(seed.enabled)
    )

    needs_persist = False
    if not instance_id:
        instance_id = generate_instance_id()
        needs_persist = True
    if not instance_secret:
        instance_secret = generate_instance_secret()
        needs_persist = True
    if (
        needs_persist
        or gate_url != existing.gate_url
        or instance_id != existing.instance_id
        or instance_secret != existing.instance_secret
        or enabled != existing.enabled
    ):
        can_enable = bool(enabled and gate_url and instance_id and instance_secret)
        store.save_config(
            enabled=can_enable,
            gate_url=gate_url,
            instance_id=instance_id,
            instance_secret=instance_secret,
            updated_at=datetime.now(UTC),
        )

    tunnel = create_remote_access_tunnel(
        app if app is not None else _noop_asgi_app,
        service,
        config=app_config.remote_access,
        loop=loop,
        connect_fn=connect_fn,
    )
    return DesktopRemoteAccessRuntime(
        store=store,
        service=service,
        tunnel=tunnel,
        bridge=bridge,
    )
