from __future__ import annotations

import sqlite3
from datetime import UTC, datetime
from uuid import uuid4

from conflua.application.dto.remote_peers import (
    CreatePeerRequest,
    PeerStatus,
    RemotePeerTarget,
    lan_ipv4_subnet_key,
    resolve_existing_device_label,
)
from conflua.application.remote_access.device_crypto import format_iso_utc
from conflua.application.remote_access.ports import PeerConflictError, PeerNotFoundError
from conflua.infrastructure.remote_access.sqlite_db import RemoteAccessDatabase


class SqlitePeerStore:
    def __init__(self, database: RemoteAccessDatabase) -> None:
        self._db = database

    def list_peers(self) -> list[RemotePeerTarget]:
        with self._db.read() as conn:
            return [
                RemotePeerTarget(**row)
                for row in conn.execute(
                    "SELECT * FROM remote_peer_targets ORDER BY created_at, target_id"
                )
            ]

    def get_peer(self, target_id: str) -> RemotePeerTarget:
        with self._db.read() as conn:
            row = conn.execute(
                "SELECT * FROM remote_peer_targets WHERE target_id = ?", (target_id,)
            ).fetchone()
        if row is None:
            raise PeerNotFoundError(target_id)
        return RemotePeerTarget(**row)

    @staticmethod
    def _select_peers_by_server_device(
        conn: sqlite3.Connection, server_device_id: str
    ) -> list[RemotePeerTarget]:
        if not server_device_id:
            return []
        return [
            RemotePeerTarget(**row)
            for row in conn.execute(
                "SELECT * FROM remote_peer_targets WHERE server_device_id=? "
                "ORDER BY created_at, target_id",
                (server_device_id,),
            )
        ]

    @staticmethod
    def _propagate_device_label(
        conn: sqlite3.Connection,
        *,
        target_id: str,
        server_device_id: str,
        label: str,
        updated_at: str,
    ) -> RemotePeerTarget:
        conn.execute(
            "UPDATE remote_peer_targets SET label=?, updated_at=? WHERE server_device_id=?",
            (label, updated_at, server_device_id),
        )
        refreshed = conn.execute(
            "SELECT * FROM remote_peer_targets WHERE target_id=?", (target_id,)
        ).fetchone()
        assert refreshed is not None
        return RemotePeerTarget(**refreshed)

    def list_peers_by_server_device(self, server_device_id: str) -> list[RemotePeerTarget]:
        if not server_device_id:
            return []
        with self._db.read() as conn:
            return self._select_peers_by_server_device(conn, server_device_id)

    def upsert_peer(
        self,
        request: CreatePeerRequest,
        *,
        probed_server_device_id: str = "",
        remote_label: str | None = None,
    ) -> RemotePeerTarget:
        effective_server_device_id = request.server_device_id or probed_server_device_id
        now = format_iso_utc(datetime.now(UTC))
        with self._db.write() as conn:
            if request.mode == "lan":
                existing_row = None
                if effective_server_device_id:
                    existing_row = conn.execute(
                        "SELECT * FROM remote_peer_targets "
                        "WHERE mode='lan' AND base_url=? AND server_device_id=? "
                        "ORDER BY created_at, target_id LIMIT 1",
                        (request.base_url, effective_server_device_id),
                    ).fetchone()
                    if existing_row is None:
                        subnet_key = lan_ipv4_subnet_key(request.base_url)
                        if subnet_key is not None:
                            lan_rows = conn.execute(
                                "SELECT * FROM remote_peer_targets "
                                "WHERE mode='lan' AND server_device_id=? "
                                "ORDER BY created_at, target_id",
                                (effective_server_device_id,),
                            ).fetchall()
                            for candidate_row in lan_rows:
                                candidate_key = lan_ipv4_subnet_key(str(candidate_row["base_url"]))
                                if candidate_key == subnet_key:
                                    existing_row = candidate_row
                                    break
                if existing_row is None:
                    fallback_sql = (
                        "SELECT * FROM remote_peer_targets "
                        "WHERE mode='lan' AND base_url=? AND server_device_id='' "
                        "ORDER BY created_at, target_id LIMIT 1"
                        if effective_server_device_id
                        else "SELECT * FROM remote_peer_targets "
                        "WHERE mode='lan' AND base_url=? "
                        "ORDER BY created_at, target_id LIMIT 1"
                    )
                    existing_row = conn.execute(fallback_sql, (request.base_url,)).fetchone()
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
                siblings = self._select_peers_by_server_device(conn, next_server_device_id)
                inherited_label = resolve_existing_device_label(
                    siblings, exclude_target_id=target_id
                )
                next_label: str | None = None
                if request.has_explicit_label:
                    next_label = request.label
                elif existing.label == existing.base_url:
                    candidate = (
                        inherited_label
                        or remote_label
                        or (request.base_url if request.base_url != existing.base_url else None)
                    )
                    if candidate and candidate != existing.label:
                        next_label = candidate
                if (
                    request.base_url != existing.base_url
                    or next_server_device_id != existing.server_device_id
                    or next_label is not None
                ):
                    updated_row = conn.execute(
                        "UPDATE remote_peer_targets "
                        "SET base_url=?, label=COALESCE(?, label), "
                        "server_device_id=?, updated_at=? "
                        "WHERE target_id=? RETURNING *",
                        (
                            request.base_url,
                            next_label,
                            next_server_device_id,
                            now,
                            target_id,
                        ),
                    ).fetchone()
                    existing = RemotePeerTarget(**updated_row)
                if request.has_explicit_label and next_server_device_id and siblings:
                    return self._propagate_device_label(
                        conn,
                        target_id=target_id,
                        server_device_id=next_server_device_id,
                        label=request.label,
                        updated_at=now,
                    )
                return existing

            siblings = self._select_peers_by_server_device(conn, effective_server_device_id)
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
                return self._propagate_device_label(
                    conn,
                    target_id=created.target_id,
                    server_device_id=effective_server_device_id,
                    label=request.label,
                    updated_at=now,
                )
            return created

    def rename_peer(self, target_id: str, label: str) -> RemotePeerTarget:
        now = format_iso_utc(datetime.now(UTC))
        with self._db.write() as conn:
            row = conn.execute(
                "UPDATE remote_peer_targets SET label=?, updated_at=? "
                "WHERE target_id=? RETURNING *",
                (label, now, target_id),
            ).fetchone()
            if row is None:
                raise PeerNotFoundError(target_id)
            target = RemotePeerTarget(**row)
            if target.server_device_id:
                conn.execute(
                    "UPDATE remote_peer_targets SET label=?, updated_at=? WHERE server_device_id=?",
                    (label, now, target.server_device_id),
                )
        return target

    def delete_peer_scope(self, target_id: str, scope: str = "endpoint") -> list[str]:
        with self._db.write() as conn:
            if scope == "device":
                target_row = conn.execute(
                    "SELECT server_device_id FROM remote_peer_targets WHERE target_id=?",
                    (target_id,),
                ).fetchone()
                if target_row is None:
                    raise PeerNotFoundError(target_id)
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
                raise PeerNotFoundError(target_id)
            return [target_id]

    def reclaim_stale_lan_base_url(
        self, base_url: str, *, owner_server_device_id: str
    ) -> list[str]:
        """Remove stale LAN endpoints at `base_url` whose device still has another endpoint."""
        if not owner_server_device_id:
            return []
        removed_ids: list[str] = []
        with self._db.write() as conn:
            stale_rows = conn.execute(
                "SELECT target_id, server_device_id FROM remote_peer_targets "
                "WHERE mode='lan' AND base_url=? AND server_device_id != '' "
                "AND server_device_id != ? "
                "ORDER BY created_at, target_id",
                (base_url, owner_server_device_id),
            ).fetchall()
            for row in stale_rows:
                stale_target_id = str(row["target_id"])
                stale_server_device_id = str(row["server_device_id"])
                has_other_endpoint = conn.execute(
                    "SELECT 1 FROM remote_peer_targets "
                    "WHERE server_device_id=? AND target_id != ? LIMIT 1",
                    (stale_server_device_id, stale_target_id),
                ).fetchone()
                if has_other_endpoint is None:
                    continue
                conn.execute(
                    "DELETE FROM remote_peer_targets WHERE target_id=?",
                    (stale_target_id,),
                )
                removed_ids.append(stale_target_id)
        return removed_ids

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
        now = format_iso_utc(datetime.now(UTC))
        with self._db.write() as conn:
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
                raise PeerConflictError(previous.target_id)
        return RemotePeerTarget(**row)
