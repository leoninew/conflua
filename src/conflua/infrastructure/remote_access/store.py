from __future__ import annotations

import os
import sqlite3
import threading
from collections.abc import Iterator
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
    default_gateway_label,
    stable_gateway_id,
    validate_gate_url,
)
from conflua.application.dto.remote_peers import (
    CreatePeerRequest,
    PeerError,
    PeerStatus,
    RemotePeerTarget,
)
from conflua.application.errors.remote_access import InvalidRemoteConfigError
from conflua.infrastructure.preferences.store import FilePreferencesStore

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
        access_mode=row["access_mode"],
        device_label=str(row["device_label"]),
        fingerprint=str(row["fingerprint"]),
        created_at=created_at,
        first_used_at=_decode_dt(row["first_used_at"]),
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
    ) -> None:
        self._db_path = Path(db_path).expanduser().resolve()
        self._db_path.parent.mkdir(parents=True, exist_ok=True)
        self._preferences_store = preferences_store or FilePreferencesStore(
            self._db_path.parent / "preferences.json"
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
        self._configure_pragmas(busy_timeout_ms)
        self._init_schema()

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
            conn.execute(
                """CREATE TABLE IF NOT EXISTS remote_peer_targets (
                    target_id TEXT PRIMARY KEY, label TEXT NOT NULL,
                    mode TEXT NOT NULL CHECK(mode IN ('lan', 'gate')), base_url TEXT NOT NULL,
                    instance_id TEXT NOT NULL DEFAULT '', grant_id TEXT, grant_token TEXT,
                    status TEXT NOT NULL DEFAULT 'unpaired'
                        CHECK(status IN ('unpaired', 'authorized', 'revoked')),
                    created_at TEXT NOT NULL, updated_at TEXT NOT NULL, last_used_at TEXT
                )"""
            )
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
            columns = {
                row["name"] for row in conn.execute("PRAGMA table_info(remote_device_grants)")
            }
            if "access_mode" not in columns:
                conn.execute(
                    "ALTER TABLE remote_device_grants ADD COLUMN access_mode TEXT NOT NULL "
                    "DEFAULT 'gate' CHECK(access_mode IN ('gate','lan'))"
                )
            conn.execute(
                """
                CREATE INDEX IF NOT EXISTS ix_remote_device_grants_instance_created
                ON remote_device_grants (instance_id, created_at DESC)
                """
            )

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
        stored = self._preferences_store.get_remote_access()
        if stored is None:
            return RemoteInstanceConfig()
        gate_url = str(stored.gate_url or "")
        return RemoteInstanceConfig(
            enabled=bool(stored.enabled),
            gate_url=gate_url,
            instance_id=str(stored.instance_id or ""),
            instance_secret=str(stored.instance_secret or ""),
            lan_enabled=stored.lan_enabled,
            lan_port=stored.lan_port,
            lan_host=stored.lan_host,
            gateways=_decode_gateways(stored, gate_url=gate_url),
        )

    def save_config(
        self,
        *,
        enabled: bool,
        gate_url: str,
        instance_id: str,
        instance_secret: str,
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
                    instance_id=instance_id,
                    instance_secret=instance_secret,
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
        instance_id: str | None = None,
        instance_secret: str | None = None,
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
                    instance_id=current.instance_id if instance_id is None else instance_id,
                    instance_secret=(
                        current.instance_secret if instance_secret is None else instance_secret
                    ),
                    updated_at=updated_at,
                )
            )

    def save_lan_config(
        self, *, enabled: bool, port: int, host: str, instance_id: str, updated_at: datetime
    ) -> RemoteInstanceConfig:
        with self._lock:
            return self._persist_config(
                replace(
                    self.get_config(),
                    lan_enabled=enabled,
                    lan_port=port,
                    lan_host=host,
                    instance_id=instance_id,
                    updated_at=updated_at,
                )
            )

    def _persist_config(self, config: RemoteInstanceConfig) -> RemoteInstanceConfig:
        self._preferences_store.update_remote_access(
            StoredRemoteAccessPreferences(
                enabled=config.enabled,
                gateUrl=config.gate_url,
                instanceId=config.instance_id,
                instanceSecret=config.instance_secret,
                lanEnabled=config.lan_enabled,
                lanPort=config.lan_port,
                lanHost=config.lan_host,
                gateways=[
                    StoredRemoteGateway(id=gw.id, label=gw.label, url=gw.url)
                    for gw in config.gateways
                ],
            )
        )
        return config

    def set_enabled(self, enabled: bool, *, updated_at: datetime) -> RemoteInstanceConfig:
        with self._lock:
            return self._persist_config(
                replace(self.get_config(), enabled=enabled, updated_at=updated_at)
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
        access_mode: AccessMode = "gate",
    ) -> DeviceGrant:
        encoded_created = _encode_dt(created_at)
        assert encoded_created is not None
        with self._write() as conn:
            conn.execute(
                """
                INSERT INTO remote_device_grants (
                    grant_id, instance_id, device_label, fingerprint,
                    token_hash, created_at, access_mode
                )
                VALUES (?, ?, ?, ?, ?, ?, ?)
                """,
                (
                    grant_id,
                    instance_id,
                    device_label,
                    fingerprint,
                    token_hash,
                    encoded_created,
                    access_mode,
                ),
            )
        return DeviceGrant(
            grant_id=grant_id,
            access_mode=access_mode,
            instance_id=instance_id,
            device_label=device_label,
            fingerprint=fingerprint,
            created_at=_decode_dt(encoded_created) or created_at,
        )

    def list_grants(
        self, instance_id: str | None = None, *, include_revoked: bool = True
    ) -> list[DeviceGrant]:
        clauses: list[str] = []
        params: list[str] = []
        if instance_id is not None:
            clauses.append("instance_id = ?")
            params.append(instance_id)
        if not include_revoked:
            clauses.append("revoked_at IS NULL")
        where_sql = f"WHERE {' AND '.join(clauses)}" if clauses else ""
        with self._read() as conn:
            rows = conn.execute(
                f"""
                SELECT grant_id, instance_id, access_mode, device_label, fingerprint,
                       created_at, first_used_at, last_seen_at, revoked_at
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
                SELECT grant_id, instance_id, access_mode, device_label, fingerprint,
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
        access_mode: AccessMode = "gate",
    ) -> DeviceGrant | None:
        with self._lock:
            row = self._conn.execute(
                """
                SELECT grant_id, instance_id, access_mode, device_label, fingerprint,
                       created_at, first_used_at, last_seen_at, revoked_at
                FROM remote_device_grants
                WHERE instance_id = ? AND token_hash = ? AND access_mode = ? AND revoked_at IS NULL
                """,
                (instance_id, token_hash, access_mode),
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
                    SELECT grant_id, instance_id, access_mode, device_label, fingerprint,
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
                SELECT grant_id, instance_id, access_mode, device_label, fingerprint,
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
                    SELECT grant_id, instance_id, access_mode, device_label, fingerprint,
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

    def create_peer(self, request: CreatePeerRequest) -> RemotePeerTarget:
        now = datetime.now(UTC).isoformat()
        with self._write() as conn:
            row = conn.execute(
                """INSERT INTO remote_peer_targets
                   (target_id, label, mode, base_url, instance_id, created_at, updated_at)
                   VALUES (?, ?, ?, ?, ?, ?, ?) RETURNING *""",
                (
                    uuid4().hex,
                    request.label,
                    request.mode,
                    request.base_url,
                    request.instance_id,
                    now,
                    now,
                ),
            ).fetchone()
        return RemotePeerTarget(**row)

    def rename_peer(self, target_id: str, label: str) -> RemotePeerTarget:
        with self._write() as conn:
            row = conn.execute(
                "UPDATE remote_peer_targets SET label=?, updated_at=? "
                "WHERE target_id=? RETURNING *",
                (label, datetime.now(UTC).isoformat(), target_id),
            ).fetchone()
        if row is None:
            raise PeerError(404, "peer_not_found")
        return RemotePeerTarget(**row)

    def delete_peer(self, target_id: str) -> None:
        with self._write() as conn:
            cursor = conn.execute("DELETE FROM remote_peer_targets WHERE target_id=?", (target_id,))
            if not cursor.rowcount:
                raise PeerError(404, "peer_not_found")

    def save_peer_access(
        self,
        previous: RemotePeerTarget,
        instance_id: str,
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
                   SET label=COALESCE(?,label), instance_id=?, status=?, grant_id=?,
                       grant_token=?, updated_at=?, last_used_at=COALESCE(?,last_used_at)
                   WHERE target_id=? AND grant_token IS ? AND grant_id IS ? AND status=?
                       AND instance_id IN ('',?)
                   RETURNING *""",
                (
                    label,
                    instance_id,
                    status,
                    grant_id,
                    token,
                    now,
                    now if status == "authorized" else None,
                    previous.target_id,
                    previous.grant_token,
                    previous.grant_id,
                    previous.status,
                    instance_id,
                ),
            ).fetchone()
            if row is None:
                self.get_peer(previous.target_id)
                raise PeerError(409, "peer_credentials_changed")
        return RemotePeerTarget(**row)
