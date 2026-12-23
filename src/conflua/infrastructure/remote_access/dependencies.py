from __future__ import annotations

import asyncio
from collections.abc import Callable, Sequence
from pathlib import Path

from conflua.application.config import RemoteAccessConfig
from conflua.application.dto.remote_access import LanListenerStatus
from conflua.application.remote_access.peer_service import RemotePeerService
from conflua.application.remote_access.service import RemoteAccessService
from conflua.infrastructure.preferences.store import FilePreferencesStore
from conflua.infrastructure.remote_access.asgi_dispatch import ASGIApp as ASGIApp
from conflua.infrastructure.remote_access.device_identity import (
    DeviceIdentity as DeviceIdentity,
)
from conflua.infrastructure.remote_access.device_identity import (
    DeviceIdentityStore as DeviceIdentityStore,
)
from conflua.infrastructure.remote_access.lan_gate import (
    LanAccessAsgiGate,
    LanAccessRuntime,
    LanConnectionRegistry,
)
from conflua.infrastructure.remote_access.lan_gate import (
    LanPairingBroker as LanPairingBroker,
)
from conflua.infrastructure.remote_access.lan_listener import (
    LanAccessListener as LanAccessListener,
)
from conflua.infrastructure.remote_access.lan_network import (
    LanInterface as LanInterface,
)
from conflua.infrastructure.remote_access.lan_network import (
    active_lan_interfaces as active_lan_interfaces,
)
from conflua.infrastructure.remote_access.lan_watcher import (
    DEFAULT_LAN_WATCH_INTERVAL_SECONDS as DEFAULT_LAN_WATCH_INTERVAL_SECONDS,
)
from conflua.infrastructure.remote_access.lan_watcher import (
    LanInterfaceWatcher as LanInterfaceWatcher,
)
from conflua.infrastructure.remote_access.peer_client import RemotePeerClient as RemotePeerClient
from conflua.infrastructure.remote_access.peer_proxy import RemotePeerProxy as RemotePeerProxy
from conflua.infrastructure.remote_access.store import (
    RemoteAccessDatabase as RemoteAccessDatabase,
)
from conflua.infrastructure.remote_access.store import (
    RemoteConfigStore as RemoteConfigStore,
)
from conflua.infrastructure.remote_access.store import (
    SqliteGrantStore as SqliteGrantStore,
)
from conflua.infrastructure.remote_access.store import (
    SqlitePeerStore as SqlitePeerStore,
)
from conflua.infrastructure.remote_access.store import (
    SqliteRemoteAccessStore as SqliteRemoteAccessStore,
)
from conflua.infrastructure.remote_access.tunnel import (
    ConnectFn as ConnectFn,
)
from conflua.infrastructure.remote_access.tunnel import (
    RemoteAccessTunnelClient as RemoteAccessTunnelClient,
)
from conflua.infrastructure.remote_access.tunnel_pool import (
    RemoteAccessTunnelPool as RemoteAccessTunnelPool,
)

__all__ = [
    "ASGIApp",
    "ConnectFn",
    "DEFAULT_LAN_WATCH_INTERVAL_SECONDS",
    "DeviceIdentity",
    "DeviceIdentityStore",
    "LanAccessListener",
    "LanInterface",
    "LanInterfaceWatcher",
    "LanPairingBroker",
    "RemoteAccessDatabase",
    "RemoteAccessTunnelClient",
    "RemoteAccessTunnelPool",
    "RemoteConfigStore",
    "RemotePeerClient",
    "RemotePeerProxy",
    "SqliteGrantStore",
    "SqlitePeerStore",
    "SqliteRemoteAccessStore",
    "active_lan_interfaces",
    "create_device_identity_store",
    "create_lan_access_runtime",
    "create_lan_interface_watcher",
    "create_peer_store",
    "create_remote_access_database",
    "create_remote_access_service",
    "create_remote_access_store",
    "create_remote_access_tunnel",
    "create_remote_peer_client",
    "create_remote_peer_proxy",
]


def create_device_identity_store(path: Path) -> DeviceIdentityStore:
    return DeviceIdentityStore(path)


def create_remote_access_database(db_path: Path) -> RemoteAccessDatabase:
    return RemoteAccessDatabase(db_path)


def create_peer_store(database: RemoteAccessDatabase) -> SqlitePeerStore:
    return SqlitePeerStore(database)


def create_remote_access_store(
    db_path: Path,
    *,
    preferences_store: FilePreferencesStore | None = None,
    device_identity_store: DeviceIdentityStore | None = None,
    database: RemoteAccessDatabase | None = None,
    close_database: Callable[[], None] | None = None,
) -> SqliteRemoteAccessStore:
    return SqliteRemoteAccessStore(
        db_path,
        preferences_store=preferences_store,
        device_identity_store=device_identity_store,
        database=database,
        close_database=close_database,
    )


def create_remote_access_service(
    store: SqliteRemoteAccessStore,
    *,
    last_seen_throttle_seconds: float = 60.0,
    on_state_changed: Callable[[], None] | None = None,
) -> RemoteAccessService:
    return RemoteAccessService(
        store,
        last_seen_throttle_seconds=last_seen_throttle_seconds,
        on_state_changed=on_state_changed,
    )


def create_lan_access_runtime(
    app: ASGIApp,
    service: RemoteAccessService,
    *,
    interfaces_fn: Callable[[], list[LanInterface]] = active_lan_interfaces,
) -> tuple[LanAccessListener, LanPairingBroker]:
    lan_broker = LanPairingBroker(service)
    lan_registry = LanConnectionRegistry()
    lan_gate = LanAccessAsgiGate(app, service, lan_broker, lan_registry)
    service.set_lan_runtime(LanAccessRuntime(lan_broker, lan_gate, lan_registry))
    lan_listener = LanAccessListener(lan_gate, interfaces_fn=interfaces_fn)
    service.attach_lan_listener(lan_listener)
    return lan_listener, lan_broker


def create_lan_interface_watcher(
    *,
    is_enabled_fn: Callable[[], bool],
    reconcile_fn: Callable[[Sequence[LanInterface]], LanListenerStatus],
    get_status_fn: Callable[[], LanListenerStatus] | None = None,
    interfaces_fn: Callable[[], list[LanInterface]] = active_lan_interfaces,
    interval_seconds: float = DEFAULT_LAN_WATCH_INTERVAL_SECONDS,
) -> LanInterfaceWatcher:
    return LanInterfaceWatcher(
        is_enabled_fn=is_enabled_fn,
        reconcile_fn=reconcile_fn,
        get_status_fn=get_status_fn,
        interfaces_fn=interfaces_fn,
        interval_seconds=interval_seconds,
    )


def create_remote_access_tunnel(
    app: ASGIApp,
    service: RemoteAccessService,
    *,
    config: RemoteAccessConfig | None = None,
    loop: asyncio.AbstractEventLoop | None = None,
    connect_fn: ConnectFn | None = None,
) -> RemoteAccessTunnelPool:
    resolved_config = config or RemoteAccessConfig()
    kwargs: dict[str, ConnectFn] = {"connect_fn": connect_fn} if connect_fn is not None else {}
    tunnel = RemoteAccessTunnelPool(
        app,
        service,
        loop=loop,
        heartbeat_interval_seconds=resolved_config.heartbeat_interval_seconds,
        heartbeat_timeout_seconds=resolved_config.heartbeat_timeout_seconds,
        reconnect_base_seconds=resolved_config.reconnect_base_seconds,
        reconnect_max_seconds=resolved_config.reconnect_max_seconds,
        max_concurrent_streams=resolved_config.max_concurrent_streams,
        stream_window_bytes=resolved_config.stream_window_bytes,
        max_chunk_bytes=resolved_config.max_chunk_bytes,
        **kwargs,
    )
    service.attach_tunnel(tunnel)
    return tunnel


def create_remote_peer_client() -> RemotePeerClient:
    return RemotePeerClient()


def create_remote_peer_proxy(peers: RemotePeerService) -> RemotePeerProxy:
    return RemotePeerProxy(peers)
