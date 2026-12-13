from __future__ import annotations

import logging
import os
import sqlite3
import threading
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from dataclasses import replace
from datetime import UTC, datetime
from pathlib import Path
from uuid import uuid4

from conflua.application.dto.preferences import (
    StoredRemoteAccessPreferences,
    StoredRemoteGateway,
)
from conflua.application.dto.remote_access import (
    AccessMode,
    DeviceGrant,
    RemoteGateway,
    RemoteInstanceConfig,
    TrustedDevice,
    default_gateway_label,
    stable_gateway_id,
    validate_gate_url,
)
from conflua.application.dto.remote_peers import (
    CreatePeerRequest,
    PeerError,
    PeerStatus,
    RemotePeerTarget,
    resolve_existing_device_label,
)
from conflua.application.errors.remote_access import InvalidRemoteConfigError
from conflua.infrastructure.preferences.store import FilePreferencesStore
from conflua.infrastructure.remote_access.device_identity import DeviceIdentityStore

_DEFAULT_BUSY_TIMEOUT_MS = 30_000
REMOTE_ACCESS_SCHEMA_VERSION = 2

logger = logging.getLogger(__name__)


def _existing_remote_tables(conn: sqlite3.Connection) -> set[str]:
    rows = conn.execute(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name LIKE 'remote_%'"
    ).fetchall()
    return {str(row[0]) for row in rows}


def _table_columns(conn: sqlite3.Connection, table_name: str) -> set[str]:
    rows = conn.execute(f"PRAGMA table_info({table_name})").fetchall()
    return {str(row["name"]) for row in rows}


def _create_latest_schema(conn: sqlite3.Connection) -> None:
    conn.execute(
        """CREATE TABLE IF NOT EXISTS remote_peer_targets (
            target_id TEXT PRIMARY KEY, label TEXT NOT NULL,
            mode TEXT NOT NULL CHECK(mode IN ('lan', 'gate')), base_url TEXT NOT NULL,
            server_device_id TEXT NOT NULL DEFAULT '', grant_id TEXT, grant_token TEXT,
            status TEXT NOT NULL DEFAULT 'unpaired'
                CHECK(status IN ('unpaired', 'authorized', 'revoked')),
            created_at TEXT NOT NULL, updated_at TEXT NOT NULL, last_used_at TEXT
        )"""
    )
    conn.execute(
        """
        CREATE TABLE IF NOT EXISTS remote_device_grants (
            grant_id TEXT PRIMARY KEY,
            server_device_id TEXT NOT NULL,
            access_mode TEXT NOT NULL DEFAULT 'gate'
                CHECK(access_mode IN ('gate','lan')),
            device_label TEXT NOT NULL,
            fingerprint TEXT NOT NULL,
            token_hash TEXT NOT NULL,
            created_at TEXT NOT NULL,
            first_used_at TEXT,
            last_seen_at TEXT,
            revoked_at TEXT,
            client_device_id TEXT
        )
        """
    )
    conn.execute(
        """
        CREATE UNIQUE INDEX IF NOT EXISTS ix_remote_device_grants_token_hash
        ON remote_device_grants (server_device_id, token_hash)
        """
    )
    conn.execute(
        """
        CREATE INDEX IF NOT EXISTS ix_remote_device_grants_server_device_created
        ON remote_device_grants (server_device_id, created_at DESC)
        """
    )
    conn.execute(
        """
        CREATE INDEX IF NOT EXISTS ix_remote_device_grants_client_device
        ON remote_device_grants (server_device_id, client_device_id)
        """
    )
    conn.execute(
        """
        CREATE TABLE IF NOT EXISTS remote_trusted_devices (
            client_device_id TEXT PRIMARY KEY,
            server_device_id TEXT NOT NULL,
            device_label TEXT NOT NULL,
            key_algorithm TEXT NOT NULL DEFAULT 'ecdsa-p256',
            public_key TEXT NOT NULL,
            fingerprint TEXT NOT NULL,
            created_at TEXT NOT NULL,
            last_seen_at TEXT,
            revoked_at TEXT
        )
        """
    )
    conn.execute(
        """
        CREATE INDEX IF NOT EXISTS ix_remote_trusted_devices_server_device
        ON remote_trusted_devices (server_device_id, revoked_at)
        """
    )


def _migrate_to_v2(conn: sqlite3.Connection) -> None:
    tables = _existing_remote_tables(conn)
    if "remote_peer_targets" in tables:
        peer_columns = _table_columns(conn, "remote_peer_targets")
        if "instance_id" in peer_columns and "server_device_id" not in peer_columns:
            conn.execute(
                "ALTER TABLE remote_peer_targets RENAME COLUMN instance_id TO server_device_id"
            )
    if "remote_device_grants" in tables:
        conn.execute("DROP INDEX IF EXISTS ix_remote_device_grants_instance_created")
        conn.execute("DROP INDEX IF EXISTS ix_remote_device_grants_token_hash")
        grant_columns = _table_columns(conn, "remote_device_grants")
        if "access_mode" not in grant_columns:
            conn.execute(
                "ALTER TABLE remote_device_grants ADD COLUMN access_mode TEXT NOT NULL "
                "DEFAULT 'gate' CHECK(access_mode IN ('gate','lan'))"
            )
        if "client_device_id" not in grant_columns:
            conn.execute("ALTER TABLE remote_device_grants ADD COLUMN client_device_id TEXT")
        if "instance_id" in grant_columns and "server_device_id" not in grant_columns:
            conn.execute(
                "ALTER TABLE remote_device_grants RENAME COLUMN instance_id TO server_device_id"
            )
    _create_latest_schema(conn)


_MIGRATIONS: tuple[tuple[int, Callable[[sqlite3.Connection], None]], ...] = ((2, _migrate_to_v2),)


def _encode_dt(value: datetime | None) -> str | None:
    if value is None:
        return None
    normalized = value.astimezone(UTC) if value.tzinfo is not None else value.replace(tzinfo=UTC)
    return normalized.isoformat()


def _decode_dt(raw: str | None) -> datetime | None:
    if not raw:
        return None
    parsed = datetime.fromisoformat(raw)
    if parsed.tzinfo is None:
        return parsed.replace(tzinfo=UTC)
    return parsed.astimezone(UTC)


def _row_to_grant(row: sqlite3.Row) -> DeviceGrant:
    created_at = _decode_dt(row["created_at"])
    assert created_at is not None
    raw_client_id = row["client_device_id"]
    return DeviceGrant(
        grant_id=str(row["grant_id"]),
        server_device_id=str(row["server_device_id"]),
        access_mode=row["access_mode"],
        device_label=str(row["device_label"]),
        fingerprint=str(row["fingerprint"]),
        created_at=created_at,
        first_used_at=_decode_dt(row["first_used_at"]),
        last_seen_at=_decode_dt(row["last_seen_at"]),
        revoked_at=_decode_dt(row["revoked_at"]),
        client_device_id=str(raw_client_id) if raw_client_id is not None else None,
    )


def _row_to_trusted_device(row: sqlite3.Row) -> TrustedDevice:
    created_at = _decode_dt(row["created_at"])
    assert created_at is not None
    return TrustedDevice(
        client_device_id=str(row["client_device_id"]),
        server_device_id=str(row["server_device_id"]),
        device_label=str(row["device_label"]),
        key_algorithm=str(row["key_algorithm"]),
        public_key=str(row["public_key"]),
        fingerprint=str(row["fingerprint"]),
        created_at=created_at,
        last_seen_at=_decode_dt(row["last_seen_at"]),
        revoked_at=_decode_dt(row["revoked_at"]),
    )


def _is_posix() -> bool:
    return os.name != "nt"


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
        cleaned_label = "".join(ch for ch in item.label if ch.isprintable()).strip()[:128]
        label = cleaned_label or default_gateway_label(normalized_url)
        seen_urls.add(normalized_url)
        seen_ids.add(gateway_id)
        gateways.append(RemoteGateway(id=gateway_id, label=label, url=normalized_url))
    if gate_url:
        try:
            normalized_gate_url = validate_gate_url(gate_url)
        except InvalidRemoteConfigError:
            normalized_gate_url = ""
        if normalized_gate_url and normalized_gate_url not in seen_urls:
            gateways.append(
                RemoteGateway(
                    id=stable_gateway_id(normalized_gate_url),
                    label=default_gateway_label(normalized_gate_url),
                    url=normalized_gate_url,
                )
            )
    return tuple(gateways)


class SqliteRemoteAccessStore:
    def __init__(
        self,
        db_path: Path,
        *,
        busy_timeout_ms: int = _DEFAULT_BUSY_TIMEOUT_MS,
        preferences_store: FilePreferencesStore | None = None,
        device_identity_store: DeviceIdentityStore | None = None,
    ) -> None:
        self._db_path = Path(db_path).expanduser().resolve()
        self._db_path.parent.mkdir(parents=True, exist_ok=True)
        self._preferences_store = preferences_store or FilePreferencesStore(
            self._db_path.parent / "preferences.json"
        )
        self._device_identity_store = device_identity_store or DeviceIdentityStore(
            self._db_path.parent / "device.json"
        )
        self._lock = threading.RLock()
        if _is_posix():
            os.close(os.open(self._db_path, os.O_CREAT | os.O_RDWR, 0o600))
            os.chmod(self._db_path, 0o600)
        self._conn = sqlite3.connect(
            str(self._db_path),
            timeout=max(1.0, busy_timeout_ms / 1000.0),
            isolation_level=None,
            check_same_thread=False,
        )
        self._conn.row_factory = sqlite3.Row
        try:
            self._configure_pragmas(busy_timeout_ms)
            self._init_schema()
        except BaseException:
            self._conn.close()
            raise

    @property
    def db_path(self) -> Path:
        return self._db_path

    def _configure_pragmas(self, busy_timeout_ms: int) -> None:
        with self._lock:
            self._conn.execute("PRAGMA foreign_keys = ON")
            self._conn.execute(f"PRAGMA busy_timeout = {int(busy_timeout_ms)}")
            row = self._conn.execute("PRAGMA journal_mode = WAL").fetchone()
            mode = str(row[0]).lower() if row is not None else ""
            if mode == "wal":
                self._conn.execute("PRAGMA synchronous = NORMAL")

    def _init_schema(self) -> None:
        with self._write() as conn:
            row = conn.execute("PRAGMA user_version").fetchone()
            current_version = int(row[0]) if row is not None else 0
            if current_version > REMOTE_ACCESS_SCHEMA_VERSION:
                raise RuntimeError(
                    f"Unsupported remote_access.db schema version {current_version} "
                    f"(max supported: {REMOTE_ACCESS_SCHEMA_VERSION})"
                )
            if current_version == REMOTE_ACCESS_SCHEMA_VERSION:
                return
            if current_version == 0 and not _existing_remote_tables(conn):
                _create_latest_schema(conn)
                conn.execute(f"PRAGMA user_version = {REMOTE_ACCESS_SCHEMA_VERSION}")
                return
            for target_version, migrate_fn in _MIGRATIONS:
                if target_version <= current_version:
                    continue
                logger.info(
                    "Migrating remote_access.db schema from v%d to v%d (%s)",
                    current_version,
                    target_version,
                    self._db_path,
                )
                migrate_fn(conn)
                conn.execute(f"PRAGMA user_version = {target_version}")
                current_version = target_version

    @contextmanager
    def _read(self) -> Iterator[sqlite3.Connection]:
        with self._lock:
            yield self._conn

    @contextmanager
    def _write(self) -> Iterator[sqlite3.Connection]:
        with self._lock:
            self._conn.execute("BEGIN IMMEDIATE")
            try:
                yield self._conn
            except BaseException:
                self._conn.execute("ROLLBACK")
                raise
            else:
                self._conn.execute("COMMIT")

    @property
    def device_identity_store(self) -> DeviceIdentityStore:
        return self._device_identity_store

    def get_config(self) -> RemoteInstanceConfig:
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
            lan_enabled=stored.lan_enabled if stored is not None else False,
            lan_port=stored.lan_port if stored is not None else 9082,
            lan_host=stored.lan_host if stored is not None else "",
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
            next_gateways = current.gateways if gateways is None else gateways
            if (
                gateways is None
                and gate_url
                and not any(gw.url == gate_url for gw in next_gateways)
            ):
                next_gateways = (
                    *next_gateways,
                    RemoteGateway(
                        id=stable_gateway_id(gate_url),
                        label=default_gateway_label(gate_url),
                        url=gate_url,
                    ),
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
        self, *, enabled: bool, port: int, host: str, server_device_id: str, updated_at: datetime
    ) -> RemoteInstanceConfig:
        with self._lock:
            return self._persist_config(
                replace(
                    self.get_config(),
                    lan_enabled=enabled,
                    lan_port=port,
                    lan_host=host,
                    server_device_id=server_device_id,
                    updated_at=updated_at,
                )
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

    def set_enabled(self, enabled: bool, *, updated_at: datetime) -> RemoteInstanceConfig:
        with self._lock:
            return self._persist_config(
                replace(self.get_config(), enabled=enabled, updated_at=updated_at)
            )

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
        encoded_created = _encode_dt(created_at)
        assert encoded_created is not None
        with self._write() as conn:
            conn.execute(
                """
                INSERT INTO remote_device_grants (
                    grant_id, server_device_id, device_label, fingerprint,
                    token_hash, created_at, access_mode, client_device_id
                )
                VALUES (?, ?, ?, ?, ?, ?, ?, ?)
                """,
                (
                    grant_id,
                    server_device_id,
                    device_label,
                    fingerprint,
                    token_hash,
                    encoded_created,
                    access_mode,
                    client_device_id,
                ),
            )
        return DeviceGrant(
            grant_id=grant_id,
            access_mode=access_mode,
            server_device_id=server_device_id,
            device_label=device_label,
            fingerprint=fingerprint,
            created_at=_decode_dt(encoded_created) or created_at,
            client_device_id=client_device_id,
        )

    def list_grants(
        self, server_device_id: str | None = None, *, include_revoked: bool = True
    ) -> list[DeviceGrant]:
        clauses: list[str] = []
        params: list[str] = []
        if server_device_id is not None:
            clauses.append("server_device_id = ?")
            params.append(server_device_id)
        if not include_revoked:
            clauses.append("revoked_at IS NULL")
        where_sql = f"WHERE {' AND '.join(clauses)}" if clauses else ""
        with self._read() as conn:
            rows = conn.execute(
                f"""
                SELECT grant_id, server_device_id, access_mode, device_label, fingerprint,
                       created_at, first_used_at, last_seen_at, revoked_at, client_device_id
                FROM remote_device_grants
                {where_sql}
                ORDER BY created_at DESC, grant_id DESC
                """,
                params,
            ).fetchall()
        return [_row_to_grant(row) for row in rows]

    def get_grant(self, grant_id: str) -> DeviceGrant | None:
        with self._read() as conn:
            row = conn.execute(
                """
                SELECT grant_id, server_device_id, access_mode, device_label, fingerprint,
                       created_at, first_used_at, last_seen_at, revoked_at, client_device_id
                FROM remote_device_grants
                WHERE grant_id = ?
                """,
                (grant_id,),
            ).fetchone()
        return _row_to_grant(row) if row is not None else None

    def verify_grant_token(
        self,
        *,
        server_device_id: str,
        token_hash: str,
        now: datetime,
        last_seen_throttle_seconds: float,
        access_mode: AccessMode = "gate",
    ) -> DeviceGrant | None:
        with self._lock:
            row = self._conn.execute(
                """
                SELECT grant_id, server_device_id, access_mode, device_label, fingerprint,
                       created_at, first_used_at, last_seen_at, revoked_at, client_device_id
                FROM remote_device_grants
                WHERE server_device_id = ? AND token_hash = ?
                  AND access_mode = ? AND revoked_at IS NULL
                """,
                (server_device_id, token_hash, access_mode),
            ).fetchone()
            if row is None:
                return None

            grant = _row_to_grant(row)
            needs_update = (
                grant.first_used_at is None
                or grant.last_seen_at is None
                or (now - grant.last_seen_at).total_seconds() >= last_seen_throttle_seconds
            )
            if not needs_update:
                return grant

            encoded_now = _encode_dt(now)
            assert encoded_now is not None
            with self._write() as conn:
                cursor = conn.execute(
                    """
                    UPDATE remote_device_grants
                    SET first_used_at = COALESCE(first_used_at, ?),
                        last_seen_at = ?
                    WHERE grant_id = ? AND revoked_at IS NULL
                    """,
                    (encoded_now, encoded_now, grant.grant_id),
                )
                if cursor.rowcount == 0:
                    return None
                updated_row = conn.execute(
                    """
                    SELECT grant_id, server_device_id, access_mode, device_label, fingerprint,
                           created_at, first_used_at, last_seen_at, revoked_at, client_device_id
                    FROM remote_device_grants
                    WHERE grant_id = ?
                    """,
                    (grant.grant_id,),
                ).fetchone()
            return _row_to_grant(updated_row) if updated_row is not None else None

    def revoke_grant(self, grant_id: str, *, revoked_at: datetime) -> DeviceGrant | None:
        encoded_revoked = _encode_dt(revoked_at)
        assert encoded_revoked is not None
        with self._write() as conn:
            row = conn.execute(
                """
                SELECT grant_id, server_device_id, access_mode, device_label, fingerprint,
                       created_at, first_used_at, last_seen_at, revoked_at, client_device_id
                FROM remote_device_grants
                WHERE grant_id = ?
                """,
                (grant_id,),
            ).fetchone()
            if row is None:
                return None
            if row["revoked_at"] is None:
                conn.execute(
                    """
                    UPDATE remote_device_grants
                    SET revoked_at = ?
                    WHERE grant_id = ? AND revoked_at IS NULL
                    """,
                    (encoded_revoked, grant_id),
                )
                row = conn.execute(
                    """
                    SELECT grant_id, server_device_id, access_mode, device_label, fingerprint,
                           created_at, first_used_at, last_seen_at, revoked_at, client_device_id
                    FROM remote_device_grants
                    WHERE grant_id = ?
                    """,
                    (grant_id,),
                ).fetchone()
                assert row is not None
        return _row_to_grant(row)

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
        encoded_now = _encode_dt(now)
        assert encoded_now is not None
        with self._write() as conn:
            row = conn.execute(
                """
                INSERT INTO remote_trusted_devices (
                    client_device_id, server_device_id, device_label, key_algorithm,
                    public_key, fingerprint, created_at, last_seen_at, revoked_at
                )
                VALUES (?, ?, ?, ?, ?, ?, ?, ?, NULL)
                ON CONFLICT(client_device_id) DO UPDATE SET
                    server_device_id = excluded.server_device_id,
                    device_label = excluded.device_label,
                    key_algorithm = excluded.key_algorithm,
                    public_key = excluded.public_key,
                    fingerprint = excluded.fingerprint,
                    last_seen_at = excluded.last_seen_at,
                    revoked_at = NULL
                RETURNING *
                """,
                (
                    client_device_id,
                    server_device_id,
                    device_label,
                    key_algorithm,
                    public_key,
                    fingerprint,
                    encoded_now,
                    encoded_now,
                ),
            ).fetchone()
            assert row is not None
        return _row_to_trusted_device(row)

    def get_trusted_device(self, client_device_id: str) -> TrustedDevice | None:
        with self._read() as conn:
            row = conn.execute(
                "SELECT * FROM remote_trusted_devices WHERE client_device_id = ?",
                (client_device_id,),
            ).fetchone()
        return _row_to_trusted_device(row) if row is not None else None

    def touch_trusted_device(self, client_device_id: str, *, now: datetime) -> None:
        encoded_now = _encode_dt(now)
        assert encoded_now is not None
        with self._write() as conn:
            conn.execute(
                """
                UPDATE remote_trusted_devices
                SET last_seen_at = ?
                WHERE client_device_id = ? AND revoked_at IS NULL
                """,
                (encoded_now, client_device_id),
            )

    def list_trusted_devices(
        self, server_device_id: str | None = None, *, include_revoked: bool = True
    ) -> list[TrustedDevice]:
        clauses: list[str] = []
        params: list[str] = []
        if server_device_id is not None:
            clauses.append("server_device_id = ?")
            params.append(server_device_id)
        if not include_revoked:
            clauses.append("revoked_at IS NULL")
        where_sql = f"WHERE {' AND '.join(clauses)}" if clauses else ""
        with self._read() as conn:
            rows = conn.execute(
                f"""
                SELECT * FROM remote_trusted_devices
                {where_sql}
                ORDER BY created_at DESC, client_device_id DESC
                """,
                params,
            ).fetchall()
        return [_row_to_trusted_device(row) for row in rows]

    def revoke_trusted_device(
        self,
        client_device_id: str,
        *,
        server_device_id: str | None = None,
        revoked_at: datetime,
    ) -> tuple[TrustedDevice | None, list[DeviceGrant]]:
        encoded_revoked = _encode_dt(revoked_at)
        assert encoded_revoked is not None
        with self._write() as conn:
            if server_device_id is not None:
                conn.execute(
                    """
                    UPDATE remote_trusted_devices
                    SET revoked_at = COALESCE(revoked_at, ?)
                    WHERE client_device_id = ? AND server_device_id = ?
                    """,
                    (encoded_revoked, client_device_id, server_device_id),
                )
                trusted_row = conn.execute(
                    "SELECT * FROM remote_trusted_devices "
                    "WHERE client_device_id = ? AND server_device_id = ?",
                    (client_device_id, server_device_id),
                ).fetchone()
                target_rows = conn.execute(
                    """
                    SELECT grant_id
                    FROM remote_device_grants
                    WHERE client_device_id = ? AND server_device_id = ? AND revoked_at IS NULL
                    """,
                    (client_device_id, server_device_id),
                ).fetchall()
            else:
                conn.execute(
                    """
                    UPDATE remote_trusted_devices
                    SET revoked_at = COALESCE(revoked_at, ?)
                    WHERE client_device_id = ?
                    """,
                    (encoded_revoked, client_device_id),
                )
                trusted_row = conn.execute(
                    "SELECT * FROM remote_trusted_devices WHERE client_device_id = ?",
                    (client_device_id,),
                ).fetchone()
                target_rows = conn.execute(
                    """
                    SELECT grant_id
                    FROM remote_device_grants
                    WHERE client_device_id = ? AND revoked_at IS NULL
                    """,
                    (client_device_id,),
                ).fetchall()

            grant_ids = [str(row["grant_id"]) for row in target_rows]
            revoked_grants: list[DeviceGrant] = []
            if grant_ids:
                placeholders = ", ".join("?" for _ in grant_ids)
                conn.execute(
                    f"""
                    UPDATE remote_device_grants
                    SET revoked_at = ?
                    WHERE grant_id IN ({placeholders}) AND revoked_at IS NULL
                    """,
                    [encoded_revoked, *grant_ids],
                )
                updated_rows = conn.execute(
                    f"""
                    SELECT grant_id, server_device_id, access_mode, device_label, fingerprint,
                           created_at, first_used_at, last_seen_at, revoked_at, client_device_id
                    FROM remote_device_grants
                    WHERE grant_id IN ({placeholders})
                    ORDER BY created_at DESC, grant_id DESC
                    """,
                    grant_ids,
                ).fetchall()
                revoked_grants = [_row_to_grant(row) for row in updated_rows]
        trusted = _row_to_trusted_device(trusted_row) if trusted_row is not None else None
        return trusted, revoked_grants

    def close(self) -> None:
        with self._lock:
            self._conn.close()

    def list_peers(self) -> list[RemotePeerTarget]:
        with self._read() as conn:
            return [
                RemotePeerTarget(**row)
                for row in conn.execute(
                    "SELECT * FROM remote_peer_targets ORDER BY created_at, target_id"
                )
            ]

    def get_peer(self, target_id: str) -> RemotePeerTarget:
        with self._read() as conn:
            row = conn.execute(
                "SELECT * FROM remote_peer_targets WHERE target_id = ?", (target_id,)
            ).fetchone()
        if row is None:
            raise PeerError(404, "peer_not_found")
        return RemotePeerTarget(**row)

    def list_peers_by_server_device(self, server_device_id: str) -> list[RemotePeerTarget]:
        if not server_device_id:
            return []
        with self._read() as conn:
            return [
                RemotePeerTarget(**row)
                for row in conn.execute(
                    "SELECT * FROM remote_peer_targets WHERE server_device_id=? "
                    "ORDER BY created_at, target_id",
                    (server_device_id,),
                )
            ]

    def create_peer(self, request: CreatePeerRequest) -> RemotePeerTarget:
        return self.upsert_peer(request)

    def upsert_peer(
        self,
        request: CreatePeerRequest,
        *,
        probed_server_device_id: str = "",
        remote_label: str | None = None,
    ) -> RemotePeerTarget:
        effective_server_device_id = request.server_device_id or probed_server_device_id
        now = datetime.now(UTC).isoformat()
        with self._write() as conn:
            if request.mode == "lan":
                existing_row = conn.execute(
                    "SELECT * FROM remote_peer_targets WHERE mode='lan' AND base_url=? "
                    "ORDER BY created_at, target_id LIMIT 1",
                    (request.base_url,),
                ).fetchone()
            else:
                existing_row = conn.execute(
                    "SELECT * FROM remote_peer_targets "
                    "WHERE mode='gate' AND base_url=? AND server_device_id=? "
                    "ORDER BY created_at, target_id LIMIT 1",
                    (request.base_url, effective_server_device_id),
                ).fetchone()

            if existing_row is not None:
                existing = RemotePeerTarget(**existing_row)
                target_id = existing.target_id
                next_server_device_id = existing.server_device_id or effective_server_device_id
                siblings = (
                    [
                        RemotePeerTarget(**row)
                        for row in conn.execute(
                            "SELECT * FROM remote_peer_targets WHERE server_device_id=? "
                            "ORDER BY created_at, target_id",
                            (next_server_device_id,),
                        )
                    ]
                    if next_server_device_id
                    else []
                )
                inherited_label = resolve_existing_device_label(
                    siblings, exclude_target_id=target_id
                )
                next_label: str | None = None
                if request.has_explicit_label:
                    next_label = request.label
                elif existing.label == existing.base_url:
                    candidate = inherited_label or remote_label
                    if candidate and candidate != existing.label:
                        next_label = candidate
                if next_server_device_id != existing.server_device_id or next_label is not None:
                    updated_row = conn.execute(
                        "UPDATE remote_peer_targets "
                        "SET label=COALESCE(?, label), server_device_id=?, updated_at=? "
                        "WHERE target_id=? RETURNING *",
                        (next_label, next_server_device_id, now, target_id),
                    ).fetchone()
                    existing = RemotePeerTarget(**updated_row)
                if request.has_explicit_label and next_server_device_id and siblings:
                    conn.execute(
                        "UPDATE remote_peer_targets SET label=?, updated_at=? "
                        "WHERE server_device_id=?",
                        (request.label, now, next_server_device_id),
                    )
                    refreshed = conn.execute(
                        "SELECT * FROM remote_peer_targets WHERE target_id=?", (target_id,)
                    ).fetchone()
                    return RemotePeerTarget(**refreshed)
                return existing

            siblings = (
                [
                    RemotePeerTarget(**row)
                    for row in conn.execute(
                        "SELECT * FROM remote_peer_targets WHERE server_device_id=? "
                        "ORDER BY created_at, target_id",
                        (effective_server_device_id,),
                    )
                ]
                if effective_server_device_id
                else []
            )
            inherited_label = resolve_existing_device_label(siblings)
            if request.has_explicit_label:
                initial_label = request.label
            elif inherited_label:
                initial_label = inherited_label
            elif request.mode == "lan" and remote_label:
                initial_label = remote_label
            else:
                initial_label = request.label
            created_row = conn.execute(
                """INSERT INTO remote_peer_targets
                   (target_id, label, mode, base_url, server_device_id, created_at, updated_at)
                   VALUES (?, ?, ?, ?, ?, ?, ?) RETURNING *""",
                (
                    uuid4().hex,
                    initial_label,
                    request.mode,
                    request.base_url,
                    effective_server_device_id,
                    now,
                    now,
                ),
            ).fetchone()
            created = RemotePeerTarget(**created_row)
            if request.has_explicit_label and effective_server_device_id and siblings:
                conn.execute(
                    "UPDATE remote_peer_targets SET label=?, updated_at=? WHERE server_device_id=?",
                    (request.label, now, effective_server_device_id),
                )
                refreshed = conn.execute(
                    "SELECT * FROM remote_peer_targets WHERE target_id=?", (created.target_id,)
                ).fetchone()
                return RemotePeerTarget(**refreshed)
            return created

    def rename_peer(self, target_id: str, label: str) -> RemotePeerTarget:
        now = datetime.now(UTC).isoformat()
        with self._write() as conn:
            row = conn.execute(
                "UPDATE remote_peer_targets SET label=?, updated_at=? "
                "WHERE target_id=? RETURNING *",
                (label, now, target_id),
            ).fetchone()
            if row is None:
                raise PeerError(404, "peer_not_found")
            target = RemotePeerTarget(**row)
            if target.server_device_id:
                conn.execute(
                    "UPDATE remote_peer_targets SET label=?, updated_at=? WHERE server_device_id=?",
                    (label, now, target.server_device_id),
                )
        return target

    def delete_peer_scope(self, target_id: str, scope: str = "endpoint") -> list[str]:
        with self._write() as conn:
            if scope == "device":
                target_row = conn.execute(
                    "SELECT server_device_id FROM remote_peer_targets WHERE target_id=?",
                    (target_id,),
                ).fetchone()
                if target_row is None:
                    raise PeerError(404, "peer_not_found")
                server_device_id = str(target_row["server_device_id"] or "")
                if server_device_id:
                    rows = conn.execute(
                        "DELETE FROM remote_peer_targets WHERE server_device_id=? "
                        "RETURNING target_id",
                        (server_device_id,),
                    ).fetchall()
                    return [str(row["target_id"]) for row in rows]
            cursor = conn.execute("DELETE FROM remote_peer_targets WHERE target_id=?", (target_id,))
            if not cursor.rowcount:
                raise PeerError(404, "peer_not_found")
            return [target_id]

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
        now = datetime.now(UTC).isoformat()
        with self._write() as conn:
            row = conn.execute(
                """UPDATE remote_peer_targets
                   SET label=COALESCE(?,label), server_device_id=?, status=?, grant_id=?,
                       grant_token=?, updated_at=?, last_used_at=COALESCE(?,last_used_at)
                   WHERE target_id=? AND grant_token IS ? AND grant_id IS ? AND status=?
                       AND server_device_id IN ('',?)
                   RETURNING *""",
                (
                    label,
                    server_device_id,
                    status,
                    grant_id,
                    token,
                    now,
                    now if status == "authorized" else None,
                    previous.target_id,
                    previous.grant_token,
                    previous.grant_id,
                    previous.status,
                    server_device_id,
                ),
            ).fetchone()
            if row is None:
                self.get_peer(previous.target_id)
                raise PeerError(409, "peer_credentials_changed")
        return RemotePeerTarget(**row)
