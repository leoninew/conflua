from __future__ import annotations

import sqlite3
from collections.abc import Callable
from contextlib import AbstractContextManager
from datetime import datetime
from pathlib import Path

from conflua.application.dto.remote_access import (
    AccessMode,
    DeviceGrant,
    RemoteGateway,
    RemoteInstanceConfig,
    TrustedDevice,
)
from conflua.application.dto.remote_peers import (
    CreatePeerRequest,
    PeerStatus,
    RemotePeerTarget,
)
from conflua.infrastructure.preferences.store import FilePreferencesStore
from conflua.infrastructure.remote_access.config_store import RemoteConfigStore as RemoteConfigStore
from conflua.infrastructure.remote_access.device_identity import DeviceIdentityStore
from conflua.infrastructure.remote_access.grant_store import SqliteGrantStore as SqliteGrantStore
from conflua.infrastructure.remote_access.peer_store import SqlitePeerStore as SqlitePeerStore
from conflua.infrastructure.remote_access.sqlite_db import (
    _DEFAULT_BUSY_TIMEOUT_MS,
)
from conflua.infrastructure.remote_access.sqlite_db import (
    REMOTE_ACCESS_SCHEMA_VERSION as REMOTE_ACCESS_SCHEMA_VERSION,
)
from conflua.infrastructure.remote_access.sqlite_db import (
    RemoteAccessDatabase as RemoteAccessDatabase,
)


class SqliteRemoteAccessStore:
    """Composing facade uniting database, config, grant, and peer stores."""

    def __init__(
        self,
        db_path: Path,
        *,
        busy_timeout_ms: int = _DEFAULT_BUSY_TIMEOUT_MS,
        preferences_store: FilePreferencesStore | None = None,
        device_identity_store: DeviceIdentityStore | None = None,
        database: RemoteAccessDatabase | None = None,
        close_database: Callable[[], None] | None = None,
    ) -> None:
        resolved_path = Path(db_path).expanduser().resolve()
        if database is not None:
            self._db = database
            self._close_database: Callable[[], None] | None = close_database
        else:
            self._db = RemoteAccessDatabase(resolved_path, busy_timeout_ms=busy_timeout_ms)
            self._close_database = self._db.close

        base_dir = self._db.db_path.parent
        resolved_preferences = preferences_store or FilePreferencesStore(
            base_dir / "preferences.json"
        )
        resolved_identity = device_identity_store or DeviceIdentityStore(base_dir / "device.json")

        self._config_store = RemoteConfigStore(
            preferences_store=resolved_preferences,
            device_identity_store=resolved_identity,
        )
        self._grant_store = SqliteGrantStore(self._db)
        self._peer_store = SqlitePeerStore(self._db)

    @property
    def database(self) -> RemoteAccessDatabase:
        return self._db

    @property
    def db_path(self) -> Path:
        return self._db.db_path

    @property
    def config_store(self) -> RemoteConfigStore:
        return self._config_store

    @property
    def grant_store(self) -> SqliteGrantStore:
        return self._grant_store

    @property
    def peer_store(self) -> SqlitePeerStore:
        return self._peer_store

    @property
    def device_identity_store(self) -> DeviceIdentityStore:
        return self._config_store.device_identity_store

    def _read(self) -> AbstractContextManager[sqlite3.Connection]:
        return self._db.read()

    def _write(self) -> AbstractContextManager[sqlite3.Connection]:
        return self._db.write()

    def close(self) -> None:
        if self._close_database is not None:
            self._close_database()

    # --- Host configuration ---

    def get_config(self) -> RemoteInstanceConfig:
        return self._config_store.get_config()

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
        return self._config_store.save_config(
            enabled=enabled,
            gate_url=gate_url,
            server_device_id=server_device_id,
            device_secret=device_secret,
            updated_at=updated_at,
            gateways=gateways,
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
        return self._config_store.save_gateways(
            gateways=gateways,
            gate_url=gate_url,
            enabled=enabled,
            server_device_id=server_device_id,
            device_secret=device_secret,
            updated_at=updated_at,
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
        return self._config_store.save_lan_config(
            enabled=enabled,
            port=port,
            host=host,
            server_device_id=server_device_id,
            updated_at=updated_at,
            interfaces=interfaces,
        )

    def set_enabled(self, enabled: bool, *, updated_at: datetime) -> RemoteInstanceConfig:
        return self._config_store.set_enabled(enabled, updated_at=updated_at)

    # --- Grants & trusted devices ---

    def create_grant(
        self,
        *,
        grant_id: str,
        server_device_id: str,
        device_label: str,
        fingerprint: str,
        token_hash: str,
        created_at: datetime,
        access_mode: AccessMode = "gate",
        client_device_id: str | None = None,
    ) -> DeviceGrant:
        return self._grant_store.create_grant(
            grant_id=grant_id,
            server_device_id=server_device_id,
            device_label=device_label,
            fingerprint=fingerprint,
            token_hash=token_hash,
            created_at=created_at,
            access_mode=access_mode,
            client_device_id=client_device_id,
        )

    def approve_device_grant(
        self,
        *,
        grant_id: str,
        server_device_id: str,
        device_label: str,
        fingerprint: str,
        token_hash: str,
        created_at: datetime,
        access_mode: AccessMode = "gate",
        client_device_id: str | None = None,
        client_key_algorithm: str | None = None,
        client_public_key: str | None = None,
    ) -> DeviceGrant:
        return self._grant_store.approve_device_grant(
            grant_id=grant_id,
            server_device_id=server_device_id,
            device_label=device_label,
            fingerprint=fingerprint,
            token_hash=token_hash,
            created_at=created_at,
            access_mode=access_mode,
            client_device_id=client_device_id,
            client_key_algorithm=client_key_algorithm,
            client_public_key=client_public_key,
        )

    def list_grants(
        self, server_device_id: str | None = None, *, include_revoked: bool = True
    ) -> list[DeviceGrant]:
        return self._grant_store.list_grants(server_device_id, include_revoked=include_revoked)

    def verify_grant_token(
        self,
        *,
        server_device_id: str,
        token_hash: str,
        now: datetime,
        last_seen_throttle_seconds: float,
        access_mode: AccessMode = "gate",
    ) -> DeviceGrant | None:
        return self._grant_store.verify_grant_token(
            server_device_id=server_device_id,
            token_hash=token_hash,
            now=now,
            last_seen_throttle_seconds=last_seen_throttle_seconds,
            access_mode=access_mode,
        )

    def revoke_grant(self, grant_id: str, *, revoked_at: datetime) -> DeviceGrant | None:
        return self._grant_store.revoke_grant(grant_id, revoked_at=revoked_at)

    def revoke_grant_and_device(
        self, grant_id: str, *, revoked_at: datetime
    ) -> tuple[DeviceGrant | None, list[DeviceGrant]]:
        return self._grant_store.revoke_grant_and_device(grant_id, revoked_at=revoked_at)

    def upsert_trusted_device(
        self,
        *,
        client_device_id: str,
        server_device_id: str,
        device_label: str,
        key_algorithm: str,
        public_key: str,
        fingerprint: str,
        now: datetime,
    ) -> TrustedDevice:
        return self._grant_store.upsert_trusted_device(
            client_device_id=client_device_id,
            server_device_id=server_device_id,
            device_label=device_label,
            key_algorithm=key_algorithm,
            public_key=public_key,
            fingerprint=fingerprint,
            now=now,
        )

    def get_trusted_device(self, client_device_id: str) -> TrustedDevice | None:
        return self._grant_store.get_trusted_device(client_device_id)

    def touch_trusted_device(self, client_device_id: str, *, now: datetime) -> None:
        self._grant_store.touch_trusted_device(client_device_id, now=now)

    def revoke_trusted_device(
        self,
        client_device_id: str,
        *,
        server_device_id: str | None = None,
        revoked_at: datetime,
    ) -> tuple[TrustedDevice | None, list[DeviceGrant]]:
        return self._grant_store.revoke_trusted_device(
            client_device_id,
            server_device_id=server_device_id,
            revoked_at=revoked_at,
        )

    # --- Peer targets ---

    def list_peers(self) -> list[RemotePeerTarget]:
        return self._peer_store.list_peers()

    def get_peer(self, target_id: str) -> RemotePeerTarget:
        return self._peer_store.get_peer(target_id)

    def list_peers_by_server_device(self, server_device_id: str) -> list[RemotePeerTarget]:
        return self._peer_store.list_peers_by_server_device(server_device_id)

    def upsert_peer(
        self,
        request: CreatePeerRequest,
        *,
        probed_server_device_id: str = "",
        remote_label: str | None = None,
    ) -> RemotePeerTarget:
        return self._peer_store.upsert_peer(
            request,
            probed_server_device_id=probed_server_device_id,
            remote_label=remote_label,
        )

    def rename_peer(self, target_id: str, label: str) -> RemotePeerTarget:
        return self._peer_store.rename_peer(target_id, label)

    def delete_peer_scope(self, target_id: str, scope: str = "endpoint") -> list[str]:
        return self._peer_store.delete_peer_scope(target_id, scope)

    def reclaim_stale_lan_base_url(
        self, base_url: str, *, owner_server_device_id: str
    ) -> list[str]:
        return self._peer_store.reclaim_stale_lan_base_url(
            base_url, owner_server_device_id=owner_server_device_id
        )

    def save_peer_access(
        self,
        previous: RemotePeerTarget,
        server_device_id: str,
        status: PeerStatus,
        grant_id: str | None,
        token: str | None,
        *,
        label: str | None = None,
    ) -> RemotePeerTarget:
        return self._peer_store.save_peer_access(
            previous,
            server_device_id,
            status,
            grant_id,
            token,
            label=label,
        )
