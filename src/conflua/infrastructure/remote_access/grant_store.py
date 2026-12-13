from __future__ import annotations

import sqlite3
from datetime import datetime

from conflua.application.dto.remote_access import AccessMode, DeviceGrant, TrustedDevice
from conflua.infrastructure.remote_access.sqlite_db import (
    RemoteAccessDatabase,
    decode_dt,
    encode_dt,
)

_GRANT_SELECT_COLUMNS = (
    "grant_id, server_device_id, access_mode, device_label, fingerprint, "
    "created_at, first_used_at, last_seen_at, revoked_at, client_device_id"
)


def _row_to_grant(row: sqlite3.Row) -> DeviceGrant:
    created_at = decode_dt(row["created_at"])
    assert created_at is not None
    raw_client_id = row["client_device_id"]
    return DeviceGrant(
        grant_id=str(row["grant_id"]),
        server_device_id=str(row["server_device_id"]),
        access_mode=row["access_mode"],
        device_label=str(row["device_label"]),
        fingerprint=str(row["fingerprint"]),
        created_at=created_at,
        first_used_at=decode_dt(row["first_used_at"]),
        last_seen_at=decode_dt(row["last_seen_at"]),
        revoked_at=decode_dt(row["revoked_at"]),
        client_device_id=str(raw_client_id) if raw_client_id is not None else None,
    )


def _row_to_trusted_device(row: sqlite3.Row) -> TrustedDevice:
    created_at = decode_dt(row["created_at"])
    assert created_at is not None
    return TrustedDevice(
        client_device_id=str(row["client_device_id"]),
        server_device_id=str(row["server_device_id"]),
        device_label=str(row["device_label"]),
        key_algorithm=str(row["key_algorithm"]),
        public_key=str(row["public_key"]),
        fingerprint=str(row["fingerprint"]),
        created_at=created_at,
        last_seen_at=decode_dt(row["last_seen_at"]),
        revoked_at=decode_dt(row["revoked_at"]),
    )


class SqliteGrantStore:
    def __init__(self, database: RemoteAccessDatabase) -> None:
        self._db = database

    def _insert_grant_in_tx(
        self,
        conn: sqlite3.Connection,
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
        encoded_created = encode_dt(created_at)
        assert encoded_created is not None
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
            created_at=decode_dt(encoded_created) or created_at,
            client_device_id=client_device_id,
        )

    def _upsert_trusted_device_in_tx(
        self,
        conn: sqlite3.Connection,
        *,
        client_device_id: str,
        server_device_id: str,
        device_label: str,
        key_algorithm: str,
        public_key: str,
        fingerprint: str,
        now: datetime,
    ) -> TrustedDevice:
        encoded_now = encode_dt(now)
        assert encoded_now is not None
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
        with self._db.write() as conn:
            return self._insert_grant_in_tx(
                conn,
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
        with self._db.write() as conn:
            if client_device_id and client_key_algorithm and client_public_key:
                self._upsert_trusted_device_in_tx(
                    conn,
                    client_device_id=client_device_id,
                    server_device_id=server_device_id,
                    device_label=device_label,
                    key_algorithm=client_key_algorithm,
                    public_key=client_public_key,
                    fingerprint=fingerprint,
                    now=created_at,
                )
            return self._insert_grant_in_tx(
                conn,
                grant_id=grant_id,
                server_device_id=server_device_id,
                device_label=device_label,
                fingerprint=fingerprint,
                token_hash=token_hash,
                created_at=created_at,
                access_mode=access_mode,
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
        with self._db.read() as conn:
            rows = conn.execute(
                f"""
                SELECT {_GRANT_SELECT_COLUMNS}
                FROM remote_device_grants
                {where_sql}
                ORDER BY created_at DESC, grant_id DESC
                """,
                params,
            ).fetchall()
        return [_row_to_grant(row) for row in rows]

    def verify_grant_token(
        self,
        *,
        server_device_id: str,
        token_hash: str,
        now: datetime,
        last_seen_throttle_seconds: float,
        access_mode: AccessMode = "gate",
    ) -> DeviceGrant | None:
        with self._db.read() as read_conn:
            row = read_conn.execute(
                f"""
                SELECT {_GRANT_SELECT_COLUMNS}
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

            encoded_now = encode_dt(now)
            assert encoded_now is not None
            with self._db.write() as conn:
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
                    f"SELECT {_GRANT_SELECT_COLUMNS} FROM remote_device_grants WHERE grant_id = ?",
                    (grant.grant_id,),
                ).fetchone()
            return _row_to_grant(updated_row) if updated_row is not None else None

    def _revoke_grant_in_tx(
        self, conn: sqlite3.Connection, grant_id: str, *, revoked_at: datetime
    ) -> DeviceGrant | None:
        encoded_revoked = encode_dt(revoked_at)
        assert encoded_revoked is not None
        row = conn.execute(
            f"SELECT {_GRANT_SELECT_COLUMNS} FROM remote_device_grants WHERE grant_id = ?",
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
                f"SELECT {_GRANT_SELECT_COLUMNS} FROM remote_device_grants WHERE grant_id = ?",
                (grant_id,),
            ).fetchone()
            assert row is not None
        return _row_to_grant(row)

    def _revoke_trusted_device_in_tx(
        self,
        conn: sqlite3.Connection,
        client_device_id: str,
        *,
        server_device_id: str | None = None,
        revoked_at: datetime,
    ) -> tuple[TrustedDevice | None, list[DeviceGrant]]:
        encoded_revoked = encode_dt(revoked_at)
        assert encoded_revoked is not None
        where_sql = "client_device_id = ?"
        params: list[str] = [client_device_id]
        if server_device_id is not None:
            where_sql += " AND server_device_id = ?"
            params.append(server_device_id)
        conn.execute(
            f"""
            UPDATE remote_trusted_devices
            SET revoked_at = COALESCE(revoked_at, ?)
            WHERE {where_sql}
            """,
            [encoded_revoked, *params],
        )
        trusted_row = conn.execute(
            f"SELECT * FROM remote_trusted_devices WHERE {where_sql}",
            params,
        ).fetchone()
        target_rows = conn.execute(
            f"""
            SELECT grant_id
            FROM remote_device_grants
            WHERE {where_sql} AND revoked_at IS NULL
            """,
            params,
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
                SELECT {_GRANT_SELECT_COLUMNS}
                FROM remote_device_grants
                WHERE grant_id IN ({placeholders})
                ORDER BY created_at DESC, grant_id DESC
                """,
                grant_ids,
            ).fetchall()
            revoked_grants = [_row_to_grant(row) for row in updated_rows]
        trusted = _row_to_trusted_device(trusted_row) if trusted_row is not None else None
        return trusted, revoked_grants

    def revoke_grant(self, grant_id: str, *, revoked_at: datetime) -> DeviceGrant | None:
        with self._db.write() as conn:
            return self._revoke_grant_in_tx(conn, grant_id, revoked_at=revoked_at)

    def revoke_grant_and_device(
        self, grant_id: str, *, revoked_at: datetime
    ) -> tuple[DeviceGrant | None, list[DeviceGrant]]:
        with self._db.write() as conn:
            revoked = self._revoke_grant_in_tx(conn, grant_id, revoked_at=revoked_at)
            if revoked is None:
                return None, []
            revoked_grants = [revoked]
            if revoked.client_device_id:
                _, extra_revoked = self._revoke_trusted_device_in_tx(
                    conn,
                    revoked.client_device_id,
                    server_device_id=revoked.server_device_id,
                    revoked_at=revoked_at,
                )
                revoked_grants.extend(
                    grant for grant in extra_revoked if grant.grant_id != revoked.grant_id
                )
            return revoked, revoked_grants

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
        with self._db.write() as conn:
            return self._upsert_trusted_device_in_tx(
                conn,
                client_device_id=client_device_id,
                server_device_id=server_device_id,
                device_label=device_label,
                key_algorithm=key_algorithm,
                public_key=public_key,
                fingerprint=fingerprint,
                now=now,
            )

    def get_trusted_device(self, client_device_id: str) -> TrustedDevice | None:
        with self._db.read() as conn:
            row = conn.execute(
                "SELECT * FROM remote_trusted_devices WHERE client_device_id = ?",
                (client_device_id,),
            ).fetchone()
        return _row_to_trusted_device(row) if row is not None else None

    def touch_trusted_device(self, client_device_id: str, *, now: datetime) -> None:
        encoded_now = encode_dt(now)
        assert encoded_now is not None
        with self._db.write() as conn:
            conn.execute(
                """
                UPDATE remote_trusted_devices
                SET last_seen_at = ?
                WHERE client_device_id = ? AND revoked_at IS NULL
                """,
                (encoded_now, client_device_id),
            )

    def revoke_trusted_device(
        self,
        client_device_id: str,
        *,
        server_device_id: str | None = None,
        revoked_at: datetime,
    ) -> tuple[TrustedDevice | None, list[DeviceGrant]]:
        with self._db.write() as conn:
            return self._revoke_trusted_device_in_tx(
                conn,
                client_device_id,
                server_device_id=server_device_id,
                revoked_at=revoked_at,
            )
