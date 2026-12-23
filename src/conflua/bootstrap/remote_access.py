from __future__ import annotations

import asyncio
import logging
import threading
import time
from collections.abc import AsyncIterator, Callable, MutableMapping, Sequence
from contextlib import asynccontextmanager, suppress
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

from fastapi import APIRouter, FastAPI

from conflua.application.dto.remote_access import (
    AddGatewayRequest,
    DeviceGrant,
    LanListenerStatus,
    PendingPairing,
    RemoteAccessSnapshot,
    SaveLanConfigRequest,
    SaveRemoteConfigRequest,
    TunnelStatus,
    UpdateGatewayRequest,
    pairing_url_for,
)
from conflua.application.dto.remote_peers import PeerError
from conflua.application.remote_access.peer_projects import RemotePeerProjectsService
from conflua.application.remote_access.peer_service import RemotePeerService
from conflua.application.remote_access.service import (
    RemoteAccessService,
    generate_device_secret,
    generate_server_device_id,
)
from conflua.bootstrap.desktop.host.events import (
    REMOTE_ACCESS_UPDATED_EVENT_NAME,
    DesktopUiEventSink,
    wrap_window_event_sink,
)
from conflua.bootstrap.paths import user_data_root
from conflua.bootstrap.preferences import resolve_preferences_path
from conflua.bootstrap.settings import Settings
from conflua.infrastructure.preferences.dependencies import (
    FilePreferencesStore,
    create_preferences_store,
)
from conflua.infrastructure.remote_access.dependencies import (
    ASGIApp,
    ConnectFn,
    DeviceIdentityStore,
    LanAccessListener,
    LanInterface,
    LanInterfaceWatcher,
    LanPairingBroker,
    RemoteAccessDatabase,
    RemoteAccessTunnelClient,
    RemoteAccessTunnelPool,
    SqliteRemoteAccessStore,
    active_lan_interfaces,
    create_device_identity_store,
    create_lan_access_runtime,
    create_lan_interface_watcher,
    create_peer_store,
    create_remote_access_database,
    create_remote_access_service,
    create_remote_access_store,
    create_remote_access_tunnel,
    create_remote_peer_client,
    create_remote_peer_proxy,
)
from conflua.interfaces.http.local_peer_guard import LocalPeerGuard
from conflua.interfaces.http.local_remote_peers import peer_error
from conflua.interfaces.http.local_remote_peers import router as peer_router
from conflua.interfaces.http.local_remote_proxy import router as proxy_router

logger = logging.getLogger("conflua.desktop.remote_access")


class _SharedRemoteAccessDb:
    def __init__(self, database: RemoteAccessDatabase) -> None:
        self.database = database
        self.refcount = 1
        self.closed = False


_SHARED_DB_LOCK = threading.Lock()


def _acquire_shared_database(
    app: Any, db_path: Path
) -> tuple[RemoteAccessDatabase, Callable[[], None]]:
    resolved = Path(db_path).expanduser().resolve()
    state = getattr(app, "state", None) if app is not None else None
    with _SHARED_DB_LOCK:
        registry: dict[Path, _SharedRemoteAccessDb] | None = None
        if state is not None:
            existing_registry = getattr(state, "_remote_access_dbs", None)
            if isinstance(existing_registry, dict):
                registry = existing_registry
            else:
                registry = {}
                state._remote_access_dbs = registry
            handle = registry.get(resolved)
            if handle is not None and not handle.closed:
                handle.refcount += 1
            else:
                handle = _SharedRemoteAccessDb(create_remote_access_database(resolved))
                registry[resolved] = handle
        else:
            handle = _SharedRemoteAccessDb(create_remote_access_database(resolved))

    released = False

    def release() -> None:
        nonlocal released
        with _SHARED_DB_LOCK:
            if released:
                return
            released = True
            handle.refcount -= 1
            if handle.refcount > 0:
                return
            handle.closed = True
            if registry is not None and registry.get(resolved) is handle:
                registry.pop(resolved, None)
        handle.database.close()

    return handle.database, release


def mount_remote_peers(app: FastAPI, user_root: Path) -> None:
    @asynccontextmanager
    async def lifespan(server: FastAPI) -> AsyncIterator[None]:
        database, release_db = await asyncio.to_thread(
            _acquire_shared_database, server, user_root / "remote_access.db"
        )
        peer_store = create_peer_store(database)
        device_identity = create_device_identity_store(user_root / "device.json")
        client = create_remote_peer_client()
        try:
            peers = RemotePeerService(peer_store, client, device_identity=device_identity)
            peer_projects = RemotePeerProjectsService(peers, client)
            server.state.remote_peers = peers
            server.state.remote_peer_projects = peer_projects
            proxy = create_remote_peer_proxy(peers)
            server.state.remote_proxy = proxy
            try:
                yield
            finally:
                peer_projects.clear()
                await proxy.aclose()
        finally:
            client.clear()
            await asyncio.to_thread(release_db)

    router = APIRouter(lifespan=lifespan)
    router.include_router(peer_router)
    router.include_router(proxy_router)
    app.include_router(router)
    app.exception_handler(PeerError)(peer_error)
    app.add_middleware(LocalPeerGuard)


def _format_dt(value: datetime | None) -> str | None:
    if value is None:
        return None
    normalized = value.astimezone(UTC) if value.tzinfo is not None else value.replace(tzinfo=UTC)
    return normalized.isoformat().replace("+00:00", "Z")


def _serialize_pending(item: PendingPairing) -> dict[str, Any]:
    return {
        "requestId": item.request_id,
        "accessMode": item.access_mode,
        "serverDeviceId": item.server_device_id,
        "deviceLabel": item.device_label,
        "fingerprint": item.fingerprint,
        "confirmCode": item.confirm_code,
        "receivedAt": _format_dt(item.received_at),
        "expiresAt": _format_dt(item.expires_at),
    }


def _serialize_grant(grant: DeviceGrant) -> dict[str, Any]:
    return {
        "grantId": grant.grant_id,
        "accessMode": grant.access_mode,
        "serverDeviceId": grant.server_device_id,
        "clientDeviceId": grant.client_device_id,
        "deviceLabel": grant.device_label,
        "fingerprint": grant.fingerprint,
        "createdAt": _format_dt(grant.created_at),
        "firstUsedAt": _format_dt(grant.first_used_at),
        "lastSeenAt": _format_dt(grant.last_seen_at),
        "revokedAt": _format_dt(grant.revoked_at),
        "status": grant.status,
    }


_LAN_INTERFACES_TTL_SECONDS = 15.0


def snapshot_to_bridge_dict(
    snapshot: RemoteAccessSnapshot,
    *,
    interfaces: list[LanInterface] | None = None,
) -> dict[str, Any]:
    resolved_interfaces = active_lan_interfaces() if interfaces is None else interfaces
    config = snapshot.config
    lan_status = snapshot.lan_status
    listening_hosts = set(lan_status.listening_hosts)
    error_map = lan_status.host_error_map()

    if not config.lan_enabled:
        enabled_interfaces: list[str] = []
        enabled_keys: set[str] = set()
    elif config.lan_interfaces is not None:
        enabled_interfaces = list(config.lan_interfaces)
        enabled_keys = {label.casefold() for label in config.lan_interfaces}
    else:
        legacy_target = next(
            (
                item
                for item in resolved_interfaces
                if config.lan_host and item.host == config.lan_host
            ),
            next(iter(resolved_interfaces), None),
        )
        enabled_interfaces = [legacy_target.label] if legacy_target is not None else []
        enabled_keys = {legacy_target.label.casefold()} if legacy_target is not None else set()

    listening_active = [item.host for item in resolved_interfaces if item.host in listening_hosts]
    enabled_active = [
        item.host for item in resolved_interfaces if item.label.casefold() in enabled_keys
    ]
    if not config.lan_enabled:
        selected: str | None = None
    elif listening_active:
        selected = config.lan_host if config.lan_host in listening_active else listening_active[0]
    elif enabled_active:
        selected = config.lan_host if config.lan_host in enabled_active else enabled_active[0]
    else:
        selected = None

    addresses = [
        {
            "host": item.host,
            "label": item.label,
            "url": f"http://{item.host}:{config.lan_port}",
            "preferred": item.host == selected,
            "enabled": item.label.casefold() in enabled_keys,
            "listening": item.host in listening_hosts,
            "isVirtual": item.is_virtual,
            "error": error_map.get(item.host),
        }
        for item in resolved_interfaces
    ]
    gateway_status_map = snapshot.gateway_status_map()
    gateways = []
    for gateway in config.gateways:
        gw_status = (
            gateway_status_map.get(gateway.id, TunnelStatus(connection_status="disabled"))
            if gateway.enabled
            else TunnelStatus(connection_status="disabled")
        )
        gw_pairing_url = (
            pairing_url_for(gateway.url, config.server_device_id) or None
            if gateway.enabled and config.server_device_id
            else None
        )
        gateways.append(
            {
                "id": gateway.id,
                "label": gateway.label,
                "url": gateway.url,
                "enabled": gateway.enabled,
                "connectionStatus": gw_status.connection_status,
                "lastError": gw_status.last_error,
                "connectedAt": _format_dt(gw_status.connected_at),
                "pairingUrl": gw_pairing_url,
            }
        )
    return {
        "lan": {
            "enabled": config.lan_enabled,
            "port": config.lan_port,
            "status": lan_status.status,
            "lastError": lan_status.last_error,
            "selectedHost": selected,
            "enabledInterfaces": enabled_interfaces,
            "addresses": addresses,
            "pairingUrl": f"http://{selected}:{config.lan_port}"
            if config.lan_enabled and selected and lan_status.status == "listening"
            else None,
        },
        "config": {
            "enabled": snapshot.config.enabled,
            "gateUrl": snapshot.config.gate_url,
            "serverDeviceId": snapshot.config.server_device_id,
            "hasDeviceSecret": snapshot.config.has_device_secret,
            "pairingUrl": (
                (snapshot.config.pairing_url or None) if snapshot.config.enabled else None
            ),
        },
        "gateways": gateways,
        "connectionStatus": snapshot.connection_status,
        "lastError": snapshot.last_error,
        "connectedAt": _format_dt(snapshot.connected_at),
        "pendingPairings": [_serialize_pending(item) for item in snapshot.pending_pairings],
        "grants": [_serialize_grant(grant) for grant in snapshot.grants],
    }


class DesktopRemoteAccessBridge:
    def __init__(
        self,
        service: RemoteAccessService,
        *,
        lan_interfaces_ttl_seconds: float = _LAN_INTERFACES_TTL_SECONDS,
        monotonic_fn: Callable[[], float] = time.monotonic,
    ) -> None:
        self._service = service
        self._event_sink: DesktopUiEventSink | None = None
        self._notify_lock = threading.Lock()
        self._notify_pending = False
        self._notify_running = False
        self._closed = False
        self._interfaces_lock = threading.Lock()
        self._lan_interfaces_ttl_seconds = max(0.0, lan_interfaces_ttl_seconds)
        self._monotonic_fn = monotonic_fn
        self._cached_interfaces: list[LanInterface] | None = None
        self._cached_interfaces_at = 0.0

    def attach_event_sink(self, sink: DesktopUiEventSink | None) -> None:
        with self._notify_lock:
            self._event_sink = sink

    def attach_window(self, window: Any) -> None:
        self.attach_event_sink(wrap_window_event_sink(window))

    def close(self) -> None:
        with self._notify_lock:
            self._closed = True
            self._notify_pending = False
            self._event_sink = None

    def notify_ui(self) -> None:
        with self._notify_lock:
            if self._closed or self._event_sink is None:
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
                if self._closed or self._event_sink is None or not self._notify_pending:
                    self._notify_running = False
                    return
                self._notify_pending = False
                sink = self._event_sink
            with suppress(Exception):
                sink.publish(REMOTE_ACCESS_UPDATED_EVENT_NAME, {})

    def update_cached_interfaces(self, interfaces: Sequence[LanInterface]) -> None:
        with self._interfaces_lock:
            self._cached_interfaces = list(interfaces)
            self._cached_interfaces_at = self._monotonic_fn()

    def _get_lan_interfaces(self, *, refresh: bool = False) -> list[LanInterface]:
        with self._interfaces_lock:
            now = self._monotonic_fn()
            if (
                not refresh
                and self._cached_interfaces is not None
                and self._lan_interfaces_ttl_seconds > 0
                and (now - self._cached_interfaces_at) < self._lan_interfaces_ttl_seconds
            ):
                return self._cached_interfaces
            interfaces = active_lan_interfaces()
            self._cached_interfaces = interfaces
            self._cached_interfaces_at = self._monotonic_fn()
            return interfaces

    def _bridge_dict(
        self, snapshot: RemoteAccessSnapshot, *, refresh_interfaces: bool = False
    ) -> dict[str, Any]:
        return snapshot_to_bridge_dict(
            snapshot, interfaces=self._get_lan_interfaces(refresh=refresh_interfaces)
        )

    def remote_access_get_state(self, *, refresh_interfaces: bool = False) -> dict[str, Any]:
        return self._bridge_dict(
            self._service.get_snapshot(), refresh_interfaces=refresh_interfaces
        )

    def remote_access_refresh_state(self) -> dict[str, Any]:
        interfaces = self._get_lan_interfaces(refresh=True)
        snapshot = self._service.reconcile_lan_listener(interfaces)
        return snapshot_to_bridge_dict(snapshot, interfaces=interfaces)

    def remote_access_save_config(self, payload: dict[str, Any]) -> dict[str, Any]:
        if not isinstance(payload, dict):
            raise ValueError("Remote access configuration payload must be an object")
        gate_url = payload.get("gateUrl")
        server_device_id = payload.get("serverDeviceId")
        device_secret = payload.get("deviceSecret")
        enabled = payload.get("enabled")
        if not isinstance(gate_url, str):
            raise ValueError("gateUrl must be a string")
        if server_device_id is not None and not isinstance(server_device_id, str):
            raise ValueError("serverDeviceId must be a string when provided")
        if device_secret is not None and not isinstance(device_secret, str):
            raise ValueError("deviceSecret must be a string when provided")
        if enabled is not None and not isinstance(enabled, bool):
            raise ValueError("enabled must be a boolean when provided")
        snapshot = self._service.save_config(
            SaveRemoteConfigRequest(
                gate_url=gate_url,
                server_device_id=server_device_id,
                device_secret=device_secret,
                enabled=enabled,
            )
        )
        return self._bridge_dict(snapshot)

    def remote_access_set_enabled(self, enabled: bool) -> dict[str, Any]:
        if not isinstance(enabled, bool):
            raise ValueError("enabled must be a boolean")
        return self._bridge_dict(self._service.set_enabled(enabled))

    def remote_access_save_lan_config(self, payload: dict[str, Any]) -> dict[str, Any]:
        if not isinstance(payload, dict) or payload.keys() - {
            "enabled",
            "port",
            "host",
            "interfaces",
        }:
            raise ValueError("Invalid LAN configuration fields")
        if any(value is None for value in payload.values()):
            raise ValueError("LAN configuration fields cannot be null")
        if "interfaces" in payload:
            raw_interfaces = payload["interfaces"]
            if not isinstance(raw_interfaces, list) or not all(
                isinstance(item, str) for item in raw_interfaces
            ):
                raise ValueError("interfaces must be a list of strings")
        request = SaveLanConfigRequest(**payload)
        interfaces = self._get_lan_interfaces(refresh=True)
        snapshot = self._service.save_lan_config(request, interfaces=interfaces)
        return snapshot_to_bridge_dict(snapshot, interfaces=interfaces)

    def remote_access_set_lan_enabled(self, enabled: bool) -> dict[str, Any]:
        return self.remote_access_save_lan_config({"enabled": enabled})

    def remote_access_approve_pairing(self, request_id: str) -> dict[str, Any]:
        if not isinstance(request_id, str) or not request_id.strip():
            raise ValueError("requestId must be a non-empty string")
        self._service.approve_pairing(request_id.strip())
        return self._bridge_dict(self._service.get_snapshot())

    def remote_access_reject_pairing(self, request_id: str) -> dict[str, Any]:
        if not isinstance(request_id, str) or not request_id.strip():
            raise ValueError("requestId must be a non-empty string")
        self._service.reject_pairing(request_id.strip())
        return self._bridge_dict(self._service.get_snapshot())

    def remote_access_revoke_grant(self, grant_id: str) -> dict[str, Any]:
        if not isinstance(grant_id, str) or not grant_id.strip():
            raise ValueError("grantId must be a non-empty string")
        self._service.revoke_grant(grant_id.strip())
        return self._bridge_dict(self._service.get_snapshot())

    def remote_access_add_gateway(self, payload: dict[str, Any]) -> dict[str, Any]:
        if not isinstance(payload, dict) or payload.keys() - {"url", "label", "activate"}:
            raise ValueError("Invalid gateway payload fields")
        url = payload.get("url")
        label = payload.get("label")
        activate = payload.get("activate", False)
        if not isinstance(url, str):
            raise ValueError("url must be a string")
        if label is not None and not isinstance(label, str):
            raise ValueError("label must be a string when provided")
        if not isinstance(activate, bool):
            raise ValueError("activate must be a boolean when provided")
        snapshot = self._service.add_gateway(
            AddGatewayRequest(url=url, label=label, activate=activate)
        )
        return self._bridge_dict(snapshot)

    def remote_access_update_gateway(self, payload: dict[str, Any]) -> dict[str, Any]:
        if not isinstance(payload, dict) or payload.keys() - {
            "gatewayId",
            "label",
            "url",
            "enabled",
        }:
            raise ValueError("Invalid gateway update payload fields")
        gateway_id = payload.get("gatewayId")
        label = payload.get("label")
        url = payload.get("url")
        enabled = payload.get("enabled")
        if not isinstance(gateway_id, str) or not gateway_id.strip():
            raise ValueError("gatewayId must be a non-empty string")
        if label is not None and not isinstance(label, str):
            raise ValueError("label must be a string when provided")
        if url is not None and not isinstance(url, str):
            raise ValueError("url must be a string when provided")
        if enabled is not None and not isinstance(enabled, bool):
            raise ValueError("enabled must be a boolean when provided")
        snapshot = self._service.update_gateway(
            UpdateGatewayRequest(
                gateway_id=gateway_id,
                label=label,
                url=url,
                enabled=enabled,
            )
        )
        return self._bridge_dict(snapshot)

    def remote_access_select_gateway(self, gateway_id: str) -> dict[str, Any]:
        if not isinstance(gateway_id, str) or not gateway_id.strip():
            raise ValueError("gatewayId must be a non-empty string")
        return self._bridge_dict(self._service.select_gateway(gateway_id))

    def remote_access_delete_gateway(self, gateway_id: str) -> dict[str, Any]:
        if not isinstance(gateway_id, str) or not gateway_id.strip():
            raise ValueError("gatewayId must be a non-empty string")
        return self._bridge_dict(self._service.delete_gateway(gateway_id))


class DesktopRemoteAccessRuntime:
    def __init__(
        self,
        *,
        store: SqliteRemoteAccessStore,
        service: RemoteAccessService,
        tunnel: RemoteAccessTunnelPool | RemoteAccessTunnelClient | None,
        bridge: DesktopRemoteAccessBridge,
        lan_listener: LanAccessListener,
        lan_broker: LanPairingBroker,
        lan_watcher: LanInterfaceWatcher | None = None,
    ) -> None:
        self.store = store
        self.service = service
        self.tunnel = tunnel
        self.bridge = bridge
        self.lan_listener = lan_listener
        self.lan_broker = lan_broker
        self.lan_watcher = lan_watcher
        self._closed = False
        self._lock = threading.Lock()

    def attach_event_sink(self, sink: DesktopUiEventSink | None) -> None:
        self.bridge.attach_event_sink(sink)

    def attach_window(self, window: Any) -> None:
        self.bridge.attach_window(window)

    def start(self) -> None:
        self.service.start()
        if self.lan_watcher is not None:
            self.lan_watcher.start()

    async def close_async(self) -> None:
        self.bridge.close()
        if self.lan_watcher is not None:
            await asyncio.to_thread(self.lan_watcher.close)
        await asyncio.to_thread(self.lan_listener.close)
        self.lan_broker.clear()
        if self.tunnel is not None:
            await self.tunnel.close_async()

    def close(self) -> None:
        with self._lock:
            if self._closed:
                return
            self._closed = True
        self.bridge.close()
        if self.lan_watcher is not None:
            self.lan_watcher.close()
        self.lan_listener.close()
        self.lan_broker.clear()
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


def resolve_device_identity_path(settings: Settings, *, user_root: Path | None = None) -> Path:
    if user_root is not None:
        return user_root / "device.json"
    if settings.profile == "dev":
        return settings.data.directory / "device.json"
    return user_data_root() / "device.json"


def create_desktop_remote_access(
    *,
    app: ASGIApp | None,
    loop: asyncio.AbstractEventLoop | None,
    user_root: Path,
    settings: Settings,
    db_path: Path | None = None,
    preferences_store: FilePreferencesStore | None = None,
    device_identity_store: DeviceIdentityStore | None = None,
    connect_fn: ConnectFn | None = None,
) -> DesktopRemoteAccessRuntime:
    resolved_db = (db_path or (user_root / "remote_access.db")).resolve()
    resolved_prefs = preferences_store or create_preferences_store(
        resolve_preferences_path(settings, user_root=user_root)
    )
    resolved_device_identity = device_identity_store or create_device_identity_store(
        resolve_device_identity_path(settings, user_root=user_root),
    )
    database, release_db = _acquire_shared_database(app, resolved_db)
    try:
        store = create_remote_access_store(
            resolved_db,
            preferences_store=resolved_prefs,
            device_identity_store=resolved_device_identity,
            database=database,
            close_database=release_db,
        )
        app_config = settings.to_app_config()
        service = create_remote_access_service(
            store,
            last_seen_throttle_seconds=app_config.remote_access.last_seen_throttle_seconds,
        )
        bridge = DesktopRemoteAccessBridge(service)
        lan_listener, lan_broker = create_lan_access_runtime(
            app if app is not None else _noop_asgi_app,
            service,
            interfaces_fn=lambda: active_lan_interfaces(),
        )

        def _reconcile_lan(interfaces: Sequence[LanInterface]) -> LanListenerStatus:
            bridge.update_cached_interfaces(interfaces)
            return service.reconcile_lan_listener(interfaces).lan_status

        lan_watcher = create_lan_interface_watcher(
            is_enabled_fn=lambda: service.get_config().lan_enabled,
            reconcile_fn=_reconcile_lan,
            get_status_fn=lan_listener.status,
            interfaces_fn=lambda: active_lan_interfaces(),
        )
        service.set_on_state_changed(bridge.notify_ui)

        stored_remote = resolved_prefs.get_remote_access()
        has_explicit_lan_enabled = (
            stored_remote is not None and stored_remote.lan_enabled is not None
        )
        existing = store.get_config()
        seed = settings.remote_access
        seed_secret = seed.device_secret.get_secret_value().strip() if seed.device_secret else ""

        has_existing_identity = bool(
            existing.gate_url
            or existing.gateways
            or existing.server_device_id
            or existing.has_device_secret
        )
        gate_url = existing.gate_url or ("" if existing.gateways else seed.gate_url)
        server_device_id = existing.server_device_id or seed.server_device_id
        device_secret = existing.device_secret or seed_secret
        enabled = existing.enabled if has_existing_identity else bool(seed.enabled)

        needs_persist = False
        if not server_device_id:
            server_device_id = generate_server_device_id()
            needs_persist = True
        if not device_secret:
            device_secret = generate_device_secret()
            needs_persist = True
        if (
            needs_persist
            or gate_url != existing.gate_url
            or server_device_id != existing.server_device_id
            or device_secret != existing.device_secret
            or enabled != existing.enabled
        ):
            can_enable = bool(enabled and gate_url and server_device_id and device_secret)
            store.save_config(
                enabled=can_enable,
                gate_url=gate_url,
                server_device_id=server_device_id,
                device_secret=device_secret,
                updated_at=datetime.now(UTC),
            )
        if not has_explicit_lan_enabled:
            store.save_lan_config(
                enabled=True,
                port=existing.lan_port,
                host=existing.lan_host,
                server_device_id=server_device_id,
                updated_at=datetime.now(UTC),
            )

        tunnel = create_remote_access_tunnel(
            app if app is not None else _noop_asgi_app,
            service,
            config=app_config.remote_access,
            loop=loop,
            connect_fn=connect_fn,
        )
    except BaseException:
        release_db()
        raise
    return DesktopRemoteAccessRuntime(
        store=store,
        service=service,
        tunnel=tunnel,
        bridge=bridge,
        lan_listener=lan_listener,
        lan_broker=lan_broker,
        lan_watcher=lan_watcher,
    )
