from __future__ import annotations

import asyncio
from collections.abc import Callable
from pathlib import Path

from conflua.application.config import RemoteAccessConfig
from conflua.application.remote_access.service import RemoteAccessService
from conflua.infrastructure.preferences.store import FilePreferencesStore
from conflua.infrastructure.remote_access.asgi_dispatch import ASGIApp
from conflua.infrastructure.remote_access.store import SqliteRemoteAccessStore
from conflua.infrastructure.remote_access.tunnel import ConnectFn, RemoteAccessTunnelClient


def create_remote_access_store(
    db_path: Path,
    *,
    preferences_store: FilePreferencesStore | None = None,
) -> SqliteRemoteAccessStore:
    return SqliteRemoteAccessStore(db_path, preferences_store=preferences_store)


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


def create_remote_access_tunnel(
    app: ASGIApp,
    service: RemoteAccessService,
    *,
    config: RemoteAccessConfig | None = None,
    loop: asyncio.AbstractEventLoop | None = None,
    connect_fn: ConnectFn | None = None,
) -> RemoteAccessTunnelClient:
    resolved_config = config or RemoteAccessConfig()
    kwargs: dict[str, ConnectFn] = {"connect_fn": connect_fn} if connect_fn is not None else {}
    tunnel = RemoteAccessTunnelClient(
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
