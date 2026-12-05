from __future__ import annotations

import os
import sqlite3
import threading
from collections.abc import Iterator
from contextlib import contextmanager, suppress
from datetime import UTC, datetime
from pathlib import Path

from conflua.application.dto.remote_access import DeviceGrant, RemoteInstanceConfig

_DEFAULT_BUSY_TIMEOUT_MS = 30_000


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
    return DeviceGrant(
        grant_id=str(row["grant_id"]),
        instance_id=str(row["instance_id"]),
        device_label=str(row["device_label"]),
        fingerprint=str(row["fingerprint"]),
        created_at=created_at,
        first_used_at=_decode_dt(row["first_used_at"]),
        last_seen_at=_decode_dt(row["last_seen_at"]),
        revoked_at=_decode_dt(row["revoked_at"]),
    )


def _is_posix() -> bool:
    return os.name != "nt"


class SqliteRemoteAccessStore:
    def __init__(self, db_path: Path, *, busy_timeout_ms: int = _DEFAULT_BUSY_TIMEOUT_MS) -> None:
        self._db_path = Path(db_path).expanduser().resolve()
        self._db_path.parent.mkdir(parents=True, exist_ok=True)
        self._lock = threading.RLock()
        self._conn = sqlite3.connect(
            str(self._db_path),
            timeout=max(1.0, busy_timeout_ms / 1000.0),
            isolation_level=None,
            check_same_thread=False,
        )
        self._conn.row_factory = sqlite3.Row
        self._enforce_permissions()
        self._configure_pragmas(busy_timeout_ms)
        self._init_schema()

    @property
    def db_path(self) -> Path:
        return self._db_path

    def _enforce_permissions(self) -> None:
        if _is_posix():
            with suppress(OSError):
                os.chmod(self._db_path, 0o600)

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
            conn.execute(
                """
                CREATE TABLE IF NOT EXISTS remote_instance_config (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    enabled INTEGER NOT NULL DEFAULT 0,
                    gate_url TEXT NOT NULL DEFAULT '',
                    instance_id TEXT NOT NULL DEFAULT '',
                    instance_secret TEXT NOT NULL DEFAULT '',
                    updated_at TEXT
                )
                """
            )
            conn.execute("INSERT OR IGNORE INTO remote_instance_config (id) VALUES (1)")
            conn.execute(
                """
                CREATE TABLE IF NOT EXISTS remote_device_grants (
                    grant_id TEXT PRIMARY KEY,
                    instance_id TEXT NOT NULL,
                    device_label TEXT NOT NULL,
                    fingerprint TEXT NOT NULL,
                    token_hash TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    first_used_at TEXT,
                    last_seen_at TEXT,
                    revoked_at TEXT
                )
                """
            )
            conn.execute(
                """
                CREATE UNIQUE INDEX IF NOT EXISTS ix_remote_device_grants_token_hash
                ON remote_device_grants (instance_id, token_hash)
                """
            )
            conn.execute(
                """
                CREATE INDEX IF NOT EXISTS ix_remote_device_grants_instance_created
                ON remote_device_grants (instance_id, created_at DESC)
                """
            )
        self._enforce_permissions()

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

    def get_config(self) -> RemoteInstanceConfig:
        with self._read() as conn:
            row = conn.execute(
                """
                SELECT enabled, gate_url, instance_id, instance_secret, updated_at
                FROM remote_instance_config
                WHERE id = 1
                """
            ).fetchone()
            if row is None:
                return RemoteInstanceConfig()
            return RemoteInstanceConfig(
                enabled=bool(row["enabled"]),
                gate_url=str(row["gate_url"] or ""),
                instance_id=str(row["instance_id"] or ""),
                instance_secret=str(row["instance_secret"] or ""),
                updated_at=_decode_dt(row["updated_at"]),
            )

    def save_config(
        self,
        *,
        enabled: bool,
        gate_url: str,
        instance_id: str,
        instance_secret: str,
        updated_at: datetime,
    ) -> RemoteInstanceConfig:
        encoded_updated = _encode_dt(updated_at)
        with self._write() as conn:
            conn.execute(
                """
                INSERT INTO remote_instance_config (
                    id, enabled, gate_url, instance_id, instance_secret, updated_at
                )
                VALUES (1, ?, ?, ?, ?, ?)
                ON CONFLICT(id) DO UPDATE SET
                    enabled = excluded.enabled,
                    gate_url = excluded.gate_url,
                    instance_id = excluded.instance_id,
                    instance_secret = excluded.instance_secret,
                    updated_at = excluded.updated_at
                """,
                (1 if enabled else 0, gate_url, instance_id, instance_secret, encoded_updated),
            )
        return RemoteInstanceConfig(
            enabled=enabled,
            gate_url=gate_url,
            instance_id=instance_id,
            instance_secret=instance_secret,
            updated_at=_decode_dt(encoded_updated),
        )

    def set_enabled(self, enabled: bool, *, updated_at: datetime) -> RemoteInstanceConfig:
        encoded_updated = _encode_dt(updated_at)
        with self._write() as conn:
            conn.execute(
                """
                UPDATE remote_instance_config
                SET enabled = ?, updated_at = ?
                WHERE id = 1
                """,
                (1 if enabled else 0, encoded_updated),
            )
            row = conn.execute(
                """
                SELECT enabled, gate_url, instance_id, instance_secret, updated_at
                FROM remote_instance_config
                WHERE id = 1
                """
            ).fetchone()
        assert row is not None
        return RemoteInstanceConfig(
            enabled=bool(row["enabled"]),
            gate_url=str(row["gate_url"] or ""),
            instance_id=str(row["instance_id"] or ""),
            instance_secret=str(row["instance_secret"] or ""),
            updated_at=_decode_dt(row["updated_at"]),
        )

    def create_grant(
        self,
        *,
        grant_id: str,
        instance_id: str,
        device_label: str,
        fingerprint: str,
        token_hash: str,
        created_at: datetime,
    ) -> DeviceGrant:
        encoded_created = _encode_dt(created_at)
        assert encoded_created is not None
        with self._write() as conn:
            conn.execute(
                """
                INSERT INTO remote_device_grants (
                    grant_id, instance_id, device_label, fingerprint, token_hash, created_at
                )
                VALUES (?, ?, ?, ?, ?, ?)
                """,
                (grant_id, instance_id, device_label, fingerprint, token_hash, encoded_created),
            )
        return DeviceGrant(
            grant_id=grant_id,
            instance_id=instance_id,
            device_label=device_label,
            fingerprint=fingerprint,
            created_at=_decode_dt(encoded_created) or created_at,
        )

    def list_grants(self, instance_id: str | None = None) -> list[DeviceGrant]:
        with self._read() as conn:
            if instance_id is not None:
                rows = conn.execute(
                    """
                    SELECT grant_id, instance_id, device_label, fingerprint,
                           created_at, first_used_at, last_seen_at, revoked_at
                    FROM remote_device_grants
                    WHERE instance_id = ?
                    ORDER BY created_at DESC, grant_id DESC
                    """,
                    (instance_id,),
                ).fetchall()
            else:
                rows = conn.execute(
                    """
                    SELECT grant_id, instance_id, device_label, fingerprint,
                           created_at, first_used_at, last_seen_at, revoked_at
                    FROM remote_device_grants
                    ORDER BY created_at DESC, grant_id DESC
                    """
                ).fetchall()
        return [_row_to_grant(row) for row in rows]

    def get_grant(self, grant_id: str) -> DeviceGrant | None:
        with self._read() as conn:
            row = conn.execute(
                """
                SELECT grant_id, instance_id, device_label, fingerprint,
                       created_at, first_used_at, last_seen_at, revoked_at
                FROM remote_device_grants
                WHERE grant_id = ?
                """,
                (grant_id,),
            ).fetchone()
        return _row_to_grant(row) if row is not None else None

    def verify_grant_token(
        self,
        *,
        instance_id: str,
        token_hash: str,
        now: datetime,
        last_seen_throttle_seconds: float,
    ) -> DeviceGrant | None:
        with self._lock:
            row = self._conn.execute(
                """
                SELECT grant_id, instance_id, device_label, fingerprint,
                       created_at, first_used_at, last_seen_at, revoked_at
                FROM remote_device_grants
                WHERE instance_id = ? AND token_hash = ? AND revoked_at IS NULL
                """,
                (instance_id, token_hash),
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
                    SELECT grant_id, instance_id, device_label, fingerprint,
                           created_at, first_used_at, last_seen_at, revoked_at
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
                SELECT grant_id, instance_id, device_label, fingerprint,
                       created_at, first_used_at, last_seen_at, revoked_at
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
                    SELECT grant_id, instance_id, device_label, fingerprint,
                           created_at, first_used_at, last_seen_at, revoked_at
                    FROM remote_device_grants
                    WHERE grant_id = ?
                    """,
                    (grant_id,),
                ).fetchone()
                assert row is not None
        return _row_to_grant(row)

    def close(self) -> None:
        with self._lock:
            self._conn.close()
