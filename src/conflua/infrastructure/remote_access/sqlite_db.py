from __future__ import annotations

import logging
import os
import sqlite3
import threading
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from datetime import datetime
from pathlib import Path

from conflua.application.remote_access.device_crypto import format_iso_utc, parse_iso_utc

_DEFAULT_BUSY_TIMEOUT_MS = 30_000
REMOTE_ACCESS_SCHEMA_VERSION = 2

logger = logging.getLogger(__name__)


def _is_posix() -> bool:
    return os.name != "nt"


def encode_dt(value: datetime | None) -> str | None:
    if value is None:
        return None
    return format_iso_utc(value)


def decode_dt(raw: str | None) -> datetime | None:
    if not raw:
        return None
    return parse_iso_utc(raw)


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


class RemoteAccessDatabase:
    def __init__(
        self,
        db_path: Path,
        *,
        busy_timeout_ms: int = _DEFAULT_BUSY_TIMEOUT_MS,
    ) -> None:
        self._db_path = Path(db_path).expanduser().resolve()
        self._db_path.parent.mkdir(parents=True, exist_ok=True)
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
        with self.write() as conn:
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
    def read(self) -> Iterator[sqlite3.Connection]:
        with self._lock:
            yield self._conn

    @contextmanager
    def write(self) -> Iterator[sqlite3.Connection]:
        with self._lock:
            self._conn.execute("BEGIN IMMEDIATE")
            try:
                yield self._conn
            except BaseException:
                self._conn.execute("ROLLBACK")
                raise
            else:
                self._conn.execute("COMMIT")

    def close(self) -> None:
        with self._lock:
            self._conn.close()
