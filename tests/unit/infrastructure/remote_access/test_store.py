import json
import logging
import os
import sqlite3
from datetime import UTC, datetime, timedelta
from pathlib import Path

import pytest
from pytest import LogCaptureFixture, MonkeyPatch

from conflua.application.dto.remote_peers import CreatePeerRequest
from conflua.application.remote_access.ports import PeerConflictError, PeerNotFoundError
from conflua.application.remote_access.service import hash_token
from conflua.infrastructure.remote_access import sqlite_db as sqlite_db_module
from conflua.infrastructure.remote_access.device_identity import DeviceIdentityStore
from conflua.infrastructure.remote_access.store import (
    REMOTE_ACCESS_SCHEMA_VERSION,
    SqliteRemoteAccessStore,
)


def test_store_reads_identity_from_device_json_and_isolates_access_modes(tmp_path: Path) -> None:
    db_path = tmp_path / "remote_access.db"
    DeviceIdentityStore(tmp_path / "device.json").ensure_identity(
        device_id="home", device_secret="sec_home_value_123456"
    )
    (tmp_path / "preferences.json").write_text(
        '{"remoteAccess":{"gateUrl":"https://gate.example/"}}'
    )
    for idx in range(2):
        store = SqliteRemoteAccessStore(db_path)
        try:
            if idx == 0:
                store.create_grant(
                    grant_id="grant_gate",
                    server_device_id="home",
                    device_label="phone",
                    fingerprint="fp",
                    token_hash="digest",
                    created_at=datetime(2026, 1, 1, tzinfo=UTC),
                )
            config = store.get_config()
            assert (config.lan_enabled, config.lan_port, config.lan_host) == (False, 9082, "")
            assert config.server_device_id == "home"
            assert config.device_secret == "sec_home_value_123456"
            assert config.gate_url == "https://gate.example/"
            assert len(config.gateways) == 1
            assert config.gateways[0].url == "https://gate.example"
            assert config.gateways[0].label == "gate.example"
            assert config.gateways[0].id == store.get_config().gateways[0].id
            assert store.list_grants()[0].access_mode == "gate"
            assert store.verify_grant_token(
                server_device_id="home",
                token_hash="digest",
                access_mode="gate",
                now=datetime.now(UTC),
                last_seen_throttle_seconds=60,
            )
            assert (
                store.verify_grant_token(
                    server_device_id="home",
                    token_hash="digest",
                    access_mode="lan",
                    now=datetime.now(UTC),
                    last_seen_throttle_seconds=60,
                )
                is None
            )
        finally:
            store.close()


def test_store_uses_wal_busy_timeout_and_posix_0600_permissions(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    chmod_calls: list[tuple[Path, int]] = []
    monkeypatch.setattr(sqlite_db_module, "_is_posix", lambda: True)
    monkeypatch.setattr(os, "chmod", lambda path, mode: chmod_calls.append((Path(path), mode)))

    db_path = tmp_path / "nested" / "remote_access.db"
    store = SqliteRemoteAccessStore(db_path, busy_timeout_ms=12_000)
    try:
        with store._read() as conn:
            mode = conn.execute("PRAGMA journal_mode").fetchone()
            busy = conn.execute("PRAGMA busy_timeout").fetchone()
            assert mode is not None and str(mode[0]).lower() == "wal"
            assert busy is not None and int(busy[0]) == 12_000
        assert (db_path.resolve(), 0o600) in chmod_calls
    finally:
        store.close()


def test_store_never_persists_plaintext_device_token_and_handles_throttled_verify(
    tmp_path: Path,
) -> None:
    db_path = tmp_path / "remote_access.db"
    store = SqliteRemoteAccessStore(db_path)
    raw_token = "tok_super_secret_plaintext_device_token"
    token_digest = hash_token(raw_token)
    t0 = datetime(2026, 12, 5, 10, 0, tzinfo=UTC)
    try:
        store.save_config(
            enabled=True,
            gate_url="https://gate.example",
            server_device_id="pc-home-01",
            device_secret="sec_secret_value",
            updated_at=t0,
        )
        created = store.create_grant(
            grant_id="grant_1",
            server_device_id="pc-home-01",
            device_label="iPhone Safari",
            fingerprint="fp-1",
            token_hash=token_digest,
            created_at=t0,
        )
        assert created.first_used_at is None
        assert created.last_seen_at is None

        # Raw token must never appear anywhere in SQLite rows or file
        raw_conn = sqlite3.connect(str(db_path))
        try:
            row = raw_conn.execute(
                "SELECT token_hash FROM remote_device_grants WHERE grant_id = 'grant_1'"
            ).fetchone()
            assert row == (token_digest,)
        finally:
            raw_conn.close()
        assert raw_token.encode("utf-8") not in db_path.read_bytes()

        # Wrong token returns None
        assert (
            store.verify_grant_token(
                server_device_id="pc-home-01",
                token_hash=hash_token("wrong"),
                now=t0,
                last_seen_throttle_seconds=60.0,
            )
            is None
        )

        # First valid verify populates first_used_at and last_seen_at
        t1 = t0 + timedelta(seconds=5)
        verified_1 = store.verify_grant_token(
            server_device_id="pc-home-01",
            token_hash=token_digest,
            now=t1,
            last_seen_throttle_seconds=60.0,
        )
        assert verified_1 is not None
        assert verified_1.first_used_at == t1
        assert verified_1.last_seen_at == t1

        # Within throttle window: last_seen_at stays at t1 without extra write
        t2 = t1 + timedelta(seconds=10)
        verified_2 = store.verify_grant_token(
            server_device_id="pc-home-01",
            token_hash=token_digest,
            now=t2,
            last_seen_throttle_seconds=60.0,
        )
        assert verified_2 is not None
        assert verified_2.first_used_at == t1
        assert verified_2.last_seen_at == t1

        # After throttle window: last_seen_at advances, first_used_at stays at t1
        t3 = t1 + timedelta(seconds=65)
        verified_3 = store.verify_grant_token(
            server_device_id="pc-home-01",
            token_hash=token_digest,
            now=t3,
            last_seen_throttle_seconds=60.0,
        )
        assert verified_3 is not None
        assert verified_3.first_used_at == t1
        assert verified_3.last_seen_at == t3

        # Revocation blocks subsequent verification and excludes grant when include_revoked=False
        revoked = store.revoke_grant("grant_1", revoked_at=t3 + timedelta(seconds=1))
        assert revoked is not None and revoked.status == "revoked"
        assert len(store.list_grants("pc-home-01")) == 1
        assert store.list_grants("pc-home-01", include_revoked=False) == []
        assert (
            store.verify_grant_token(
                server_device_id="pc-home-01",
                token_hash=token_digest,
                now=t3 + timedelta(seconds=2),
                last_seen_throttle_seconds=0.0,
            )
            is None
        )
    finally:
        store.close()


def _read_schema_state(db_path: Path) -> tuple[int, set[str], set[str]]:
    conn = sqlite3.connect(str(db_path))
    try:
        version = int(conn.execute("PRAGMA user_version").fetchone()[0])
        tables = {
            str(row[0])
            for row in conn.execute(
                "SELECT name FROM sqlite_master WHERE type = 'table'"
            ).fetchall()
        }
        indexes = {
            str(row[0])
            for row in conn.execute(
                "SELECT name FROM sqlite_master WHERE type = 'index' AND name LIKE 'ix_%'"
            ).fetchall()
        }
        return version, tables, indexes
    finally:
        conn.close()


def test_fresh_db_initializes_latest_schema_version_and_reopens_idempotently(
    tmp_path: Path,
) -> None:
    db_path = tmp_path / "remote_access.db"
    for _ in range(2):
        store = SqliteRemoteAccessStore(db_path)
        store.close()

    version, tables, indexes = _read_schema_state(db_path)
    assert version == REMOTE_ACCESS_SCHEMA_VERSION
    assert {"remote_peer_targets", "remote_device_grants", "remote_trusted_devices"} <= tables
    assert indexes == {
        "ix_remote_device_grants_token_hash",
        "ix_remote_device_grants_server_device_created",
        "ix_remote_device_grants_client_device",
        "ix_remote_trusted_devices_server_device",
    }


def test_migrates_earliest_legacy_db_missing_access_mode_and_tables(
    tmp_path: Path, caplog: LogCaptureFixture
) -> None:
    db_path = tmp_path / "remote_access.db"
    raw = sqlite3.connect(str(db_path))
    try:
        raw.execute(
            """
            CREATE TABLE remote_device_grants (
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
        raw.execute(
            """
            CREATE UNIQUE INDEX ix_remote_device_grants_token_hash
            ON remote_device_grants (instance_id, token_hash)
            """
        )
        raw.execute(
            """
            CREATE INDEX ix_remote_device_grants_instance_created
            ON remote_device_grants (instance_id, created_at DESC)
            """
        )
        raw.execute(
            """
            INSERT INTO remote_device_grants
            (grant_id, instance_id, device_label, fingerprint, token_hash, created_at)
            VALUES (?, ?, ?, ?, ?, ?)
            """,
            (
                "grant_legacy_1",
                "pc-old-01",
                "Old iPhone",
                "fp-old",
                "hash-old-1",
                "2026-12-01T10:00:00+00:00",
            ),
        )
        raw.commit()
    finally:
        raw.close()

    with caplog.at_level(logging.INFO, logger=sqlite_db_module.__name__):
        store = SqliteRemoteAccessStore(db_path)
    try:
        grants = store.list_grants("pc-old-01")
        assert len(grants) == 1
        assert grants[0].grant_id == "grant_legacy_1"
        assert grants[0].server_device_id == "pc-old-01"
        assert grants[0].access_mode == "gate"
        assert grants[0].client_device_id is None
        assert store.list_peers() == []
        with store._read() as conn:
            assert conn.execute("SELECT COUNT(*) FROM remote_trusted_devices").fetchone()[0] == 0
    finally:
        store.close()

    version, tables, indexes = _read_schema_state(db_path)
    assert version == REMOTE_ACCESS_SCHEMA_VERSION
    assert {"remote_peer_targets", "remote_device_grants", "remote_trusted_devices"} <= tables
    assert "ix_remote_device_grants_instance_created" not in indexes
    assert "ix_remote_device_grants_server_device_created" in indexes
    assert any("Migrating remote_access.db schema from v0 to v2" in m for m in caplog.messages)


def test_migrates_v0163_legacy_instance_id_schema_and_indexes_losslessly(tmp_path: Path) -> None:
    db_path = tmp_path / "remote_access.db"
    raw = sqlite3.connect(str(db_path))
    try:
        raw.execute(
            """
            CREATE TABLE remote_peer_targets (
                target_id TEXT PRIMARY KEY, label TEXT NOT NULL,
                mode TEXT NOT NULL CHECK(mode IN ('lan', 'gate')), base_url TEXT NOT NULL,
                instance_id TEXT NOT NULL DEFAULT '', grant_id TEXT, grant_token TEXT,
                status TEXT NOT NULL DEFAULT 'unpaired'
                    CHECK(status IN ('unpaired', 'authorized', 'revoked')),
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL, last_used_at TEXT
            )
            """
        )
        raw.execute(
            """
            CREATE TABLE remote_device_grants (
                grant_id TEXT PRIMARY KEY,
                instance_id TEXT NOT NULL,
                access_mode TEXT NOT NULL DEFAULT 'gate'
                    CHECK(access_mode IN ('gate','lan')),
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
        raw.execute(
            """
            CREATE UNIQUE INDEX ix_remote_device_grants_token_hash
            ON remote_device_grants (instance_id, token_hash)
            """
        )
        raw.execute(
            """
            CREATE INDEX ix_remote_device_grants_instance_created
            ON remote_device_grants (instance_id, created_at DESC)
            """
        )
        raw.execute(
            """
            INSERT INTO remote_peer_targets
            (target_id, label, mode, base_url, instance_id, grant_id, grant_token, status,
             created_at, updated_at, last_used_at)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            """,
            (
                "peer_legacy_1",
                "Workstation",
                "lan",
                "http://192.168.1.20:9082",
                "workstation-01",
                "grant_peer_1",
                "tok_peer_1",
                "authorized",
                "2026-12-08T10:00:00+00:00",
                "2026-12-09T10:00:00+00:00",
                "2026-12-09T10:00:00+00:00",
            ),
        )
        raw.execute(
            """
            INSERT INTO remote_device_grants
            (grant_id, instance_id, access_mode, device_label, fingerprint, token_hash, created_at)
            VALUES (?, ?, ?, ?, ?, ?, ?)
            """,
            (
                "grant_lan_1",
                "pc-local-01",
                "lan",
                "Android Phone",
                "fp-and",
                "hash-lan-1",
                "2026-12-09T11:00:00+00:00",
            ),
        )
        raw.commit()
    finally:
        raw.close()

    store = SqliteRemoteAccessStore(db_path)
    try:
        peers = store.list_peers()
        assert len(peers) == 1
        assert peers[0].target_id == "peer_legacy_1"
        assert peers[0].server_device_id == "workstation-01"
        assert peers[0].status == "authorized"

        created_peer = store.upsert_peer(
            CreatePeerRequest(
                label="Gate Host",
                mode="gate",
                base_url="https://gate.example",
                server_device_id="gate-host-02",
            )
        )
        assert created_peer.server_device_id == "gate-host-02"

        verified = store.verify_grant_token(
            server_device_id="pc-local-01",
            token_hash="hash-lan-1",
            access_mode="lan",
            now=datetime(2026, 12, 13, 12, 0, tzinfo=UTC),
            last_seen_throttle_seconds=60.0,
        )
        assert verified is not None
        assert verified.grant_id == "grant_lan_1"
        assert verified.client_device_id is None
    finally:
        store.close()

    version, _, indexes = _read_schema_state(db_path)
    assert version == REMOTE_ACCESS_SCHEMA_VERSION
    assert indexes == {
        "ix_remote_device_grants_token_hash",
        "ix_remote_device_grants_server_device_created",
        "ix_remote_device_grants_client_device",
        "ix_remote_trusted_devices_server_device",
    }


def test_rejects_future_schema_version_and_closes_connection(tmp_path: Path) -> None:
    db_path = tmp_path / "remote_access.db"
    raw = sqlite3.connect(str(db_path))
    try:
        raw.execute("PRAGMA user_version = 99")
        raw.commit()
    finally:
        raw.close()

    with pytest.raises(RuntimeError, match="Unsupported remote_access.db schema version 99"):
        SqliteRemoteAccessStore(db_path)

    version, _, _ = _read_schema_state(db_path)
    assert version == 99
    # Verify the failed store closed its handle so the file can be removed cleanly on Windows
    db_path.unlink()
    assert not db_path.exists()


def test_migration_failure_rolls_back_atomically(tmp_path: Path, monkeypatch: MonkeyPatch) -> None:
    db_path = tmp_path / "remote_access.db"
    raw = sqlite3.connect(str(db_path))
    try:
        raw.execute(
            """
            CREATE TABLE remote_peer_targets (
                target_id TEXT PRIMARY KEY, label TEXT NOT NULL,
                mode TEXT NOT NULL, base_url TEXT NOT NULL,
                instance_id TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL
            )
            """
        )
        raw.commit()
    finally:
        raw.close()

    def failing_migration(conn: sqlite3.Connection) -> None:
        conn.execute(
            "ALTER TABLE remote_peer_targets RENAME COLUMN instance_id TO server_device_id"
        )
        raise RuntimeError("simulated migration crash")

    monkeypatch.setattr(sqlite_db_module, "_MIGRATIONS", ((2, failing_migration),))

    with pytest.raises(RuntimeError, match="simulated migration crash"):
        SqliteRemoteAccessStore(db_path)

    version, _, _ = _read_schema_state(db_path)
    assert version == 0
    check = sqlite3.connect(str(db_path))
    try:
        cols = {str(row[1]) for row in check.execute("PRAGMA table_info(remote_peer_targets)")}
        assert "instance_id" in cols
        assert "server_device_id" not in cols
    finally:
        check.close()


def test_approve_device_grant_and_revoke_grant_and_device_are_atomic(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    db_path = tmp_path / "remote_access.db"
    store = SqliteRemoteAccessStore(db_path)
    t0 = datetime(2026, 12, 12, 10, 0, tzinfo=UTC)
    try:
        # 1. Seed a grant with token_hash='dup-hash' so a colliding approve_device_grant fails
        store.create_grant(
            grant_id="g_existing",
            server_device_id="pc-1",
            device_label="Existing",
            fingerprint="fp-0",
            token_hash="dup-hash",
            created_at=t0,
        )
        with pytest.raises(sqlite3.IntegrityError):
            store.approve_device_grant(
                grant_id="g_conflict",
                server_device_id="pc-1",
                device_label="Phone",
                fingerprint="fp-phone",
                token_hash="dup-hash",
                created_at=t0,
                access_mode="gate",
                client_device_id="and-1111222233334444",
                client_key_algorithm="ecdsa-p256",
                client_public_key="pub-key",
            )
        # Trusted device insert must have been rolled back atomically!
        assert store.get_trusted_device("and-1111222233334444") is None
        assert not any(g.grant_id == "g_conflict" for g in store.list_grants())

        # 2. Successful atomic approval persists both trusted device and grant
        g1 = store.approve_device_grant(
            grant_id="g_1",
            server_device_id="pc-1",
            device_label="Phone",
            fingerprint="fp-phone",
            token_hash="hash-1",
            created_at=t0,
            access_mode="gate",
            client_device_id="and-1111222233334444",
            client_key_algorithm="ecdsa-p256",
            client_public_key="pub-key",
        )
        g2 = store.create_grant(
            grant_id="g_2",
            server_device_id="pc-1",
            device_label="Phone",
            fingerprint="fp-phone",
            token_hash="hash-2",
            created_at=t0 + timedelta(seconds=1),
            access_mode="lan",
            client_device_id="and-1111222233334444",
        )
        assert store.get_trusted_device("and-1111222233334444") is not None

        # 3. Simulated failure during device revocation rolls back grant revocation too
        def boom(*_args: object, **_kwargs: object) -> object:
            raise RuntimeError("simulated mid-revoke failure")

        monkeypatch.setattr(store.grant_store, "_revoke_trusted_device_in_tx", boom)
        with pytest.raises(RuntimeError, match="simulated mid-revoke failure"):
            store.revoke_grant_and_device(g1.grant_id, revoked_at=t0 + timedelta(seconds=5))

        grants_by_id = {g.grant_id: g for g in store.list_grants()}
        still_active_g1 = grants_by_id.get(g1.grant_id)
        still_active_g2 = grants_by_id.get(g2.grant_id)
        still_trusted = store.get_trusted_device("and-1111222233334444")
        assert still_active_g1 is not None and still_active_g1.revoked_at is None
        assert still_active_g2 is not None and still_active_g2.revoked_at is None
        assert still_trusted is not None and still_trusted.revoked_at is None

        # 4. Restore method -> atomic revocation revokes g1, g2, and trusted device together
        monkeypatch.undo()
        revoked, all_revoked = store.revoke_grant_and_device(
            g1.grant_id, revoked_at=t0 + timedelta(seconds=10)
        )
        assert revoked is not None and revoked.grant_id == g1.grant_id
        assert {g.grant_id for g in all_revoked} == {g1.grant_id, g2.grant_id}
        revoked_device = store.get_trusted_device("and-1111222233334444")
        assert revoked_device is not None and revoked_device.status == "revoked"
        refreshed_g2 = next((g for g in store.list_grants() if g.grant_id == g2.grant_id), None)
        assert refreshed_g2 is not None
        assert refreshed_g2.status == "revoked"
    finally:
        store.close()


def test_peer_store_raises_domain_errors_without_http_status(tmp_path: Path) -> None:
    store = SqliteRemoteAccessStore(tmp_path / "remote_access.db")
    try:
        with pytest.raises(PeerNotFoundError):
            store.get_peer("missing-target")
        with pytest.raises(PeerNotFoundError):
            store.rename_peer("missing-target", "Label")
        with pytest.raises(PeerNotFoundError):
            store.delete_peer_scope("missing-target")

        target = store.upsert_peer(CreatePeerRequest("lan", "http://192.168.1.50:9082"))
        first = store.save_peer_access(target, "pc-remote-1", "authorized", "g1", "tok-1")
        store.save_peer_access(first, "pc-remote-1", "authorized", "g2", "tok-2")
        with pytest.raises(PeerConflictError):
            store.save_peer_access(first, "pc-remote-1", "revoked", "g1", None)
    finally:
        store.close()


def test_bootstrap_shares_single_remote_access_database_in_both_orders(tmp_path: Path) -> None:
    from fastapi import FastAPI
    from fastapi.testclient import TestClient

    from conflua.bootstrap.config import load_settings
    from conflua.bootstrap.remote_access import create_desktop_remote_access, mount_remote_peers

    settings = load_settings()

    # Order 1: create_desktop_remote_access before mount_remote_peers lifespan starts
    app1 = FastAPI()
    mount_remote_peers(app1, tmp_path / "order1")
    runtime1 = create_desktop_remote_access(
        app=app1, loop=None, user_root=tmp_path / "order1", settings=settings
    )
    try:
        with TestClient(app1):
            peer_store_db = app1.state.remote_peers._store._db
            assert peer_store_db is runtime1.store.database
        # Lifespan exited -> DB must still remain usable until runtime1 closes
        assert runtime1.store.list_grants() == []
    finally:
        runtime1.close()

    # Order 2: mount_remote_peers lifespan starts before create_desktop_remote_access
    app2 = FastAPI()
    mount_remote_peers(app2, tmp_path / "order2")
    with TestClient(app2):
        runtime2 = create_desktop_remote_access(
            app=app2, loop=None, user_root=tmp_path / "order2", settings=settings
        )
        try:
            peer_store_db = app2.state.remote_peers._store._db
            assert peer_store_db is runtime2.store.database
            runtime2.close()
            # runtime2 closed -> DB must still remain usable for peers until lifespan exits
            assert app2.state.remote_peers.list_targets() == []
        finally:
            runtime2.close()


def test_upsert_peer_merges_same_lan_subnet_keeps_other_subnets_and_reclaims_stale(
    tmp_path: Path,
) -> None:
    store = SqliteRemoteAccessStore(tmp_path / "remote_access.db")
    try:
        # 1. Same device + same IPv4 /24 (first 3 octets match, last octet differs) merges in-place
        lan_a = store.upsert_peer(
            CreatePeerRequest("lan", "http://192.168.1.10:9082", label="Studio A"),
            probed_server_device_id="pc-a",
            remote_label="Host-A",
        )
        lan_a = store.save_peer_access(lan_a, "pc-a", "authorized", "g-a", "tok-a")
        merged_same_subnet = store.upsert_peer(
            CreatePeerRequest("lan", "http://192.168.1.20:9082"),
            probed_server_device_id="pc-a",
            remote_label="Host-A-New",
        )
        assert merged_same_subnet.target_id == lan_a.target_id
        assert merged_same_subnet.base_url == "http://192.168.1.20:9082"
        assert merged_same_subnet.label == "Studio A"
        assert merged_same_subnet.grant_token == "tok-a"

        # Different IPv4 /24 subnets and non-IPv4 hosts for the SAME device coexist as separate rows
        lan_a_other_third = store.upsert_peer(
            CreatePeerRequest("lan", "http://192.168.2.20:9082"),
            probed_server_device_id="pc-a",
        )
        lan_a_ten = store.upsert_peer(
            CreatePeerRequest("lan", "http://10.0.0.20:9082"),
            probed_server_device_id="pc-a",
        )
        lan_a_https = store.upsert_peer(
            CreatePeerRequest("lan", "https://192.168.1.25:8443"),
            probed_server_device_id="pc-a",
        )
        lan_a_local = store.upsert_peer(
            CreatePeerRequest("lan", "http://studio.local:9082"),
            probed_server_device_id="pc-a",
        )
        assert (
            len(
                {
                    lan_a.target_id,
                    lan_a_other_third.target_id,
                    lan_a_ten.target_id,
                    lan_a_https.target_id,
                    lan_a_local.target_id,
                }
            )
            == 5
        )
        assert lan_a_other_third.label == "Studio A"
        assert lan_a_ten.label == "Studio A"
        assert store.get_peer(lan_a.target_id).base_url == "http://192.168.1.20:9082"

        # Subsequent drift on 192.168.1.x updates ONLY lan_a without touching other subnets
        drifted_again = store.upsert_peer(
            CreatePeerRequest("lan", "http://192.168.1.99:9082", label="Studio Main"),
            probed_server_device_id="pc-a",
        )
        assert drifted_again.target_id == lan_a.target_id
        assert drifted_again.base_url == "http://192.168.1.99:9082"
        assert store.get_peer(lan_a_other_third.target_id).base_url == "http://192.168.2.20:9082"
        assert store.get_peer(lan_a_ten.target_id).base_url == "http://10.0.0.20:9082"
        assert all(p.label == "Studio Main" for p in store.list_peers_by_server_device("pc-a"))

        # 2. Pure-LAN peer with fallback base_url label updates label on same-/24 IP drift
        fallback_peer = store.upsert_peer(
            CreatePeerRequest("lan", "http://192.168.3.30:9082"),
            probed_server_device_id="pc-fallback",
        )
        assert fallback_peer.label == "http://192.168.3.30:9082"
        migrated_fallback = store.upsert_peer(
            CreatePeerRequest("lan", "http://192.168.3.31:9082"),
            probed_server_device_id="pc-fallback",
        )
        assert migrated_fallback.target_id == fallback_peer.target_id
        assert migrated_fallback.base_url == "http://192.168.3.31:9082"
        assert migrated_fallback.label == "http://192.168.3.31:9082"

        # Legacy unprobed LAN row (empty server_device_id) binds in-place at the same base_url
        legacy_lan = store.upsert_peer(CreatePeerRequest("lan", "http://192.168.4.30:9082"))
        assert legacy_lan.server_device_id == ""
        bound_legacy = store.upsert_peer(
            CreatePeerRequest("lan", "http://192.168.4.30:9082"),
            probed_server_device_id="pc-legacy",
            remote_label="Legacy Host",
        )
        assert bound_legacy.target_id == legacy_lan.target_id
        assert bound_legacy.server_device_id == "pc-legacy"
        assert bound_legacy.label == "Legacy Host"

        # 3. Reclaim stale LAN endpoints at base_url: multi-endpoint (Gate or multi-LAN) deleted,
        #    pure single-LAN preserved
        gate_b = store.upsert_peer(
            CreatePeerRequest("gate", "https://gate.example", "pc-b", "Box B")
        )
        lan_b = store.upsert_peer(
            CreatePeerRequest("lan", "http://192.168.1.40:9082"),
            probed_server_device_id="pc-b",
        )
        lan_c = store.upsert_peer(
            CreatePeerRequest("lan", "http://192.168.1.40:9082", label="Pure LAN C"),
            probed_server_device_id="pc-c",
        )
        lan_d1 = store.upsert_peer(
            CreatePeerRequest("lan", "http://192.168.1.40:9082", label="Multi-LAN D"),
            probed_server_device_id="pc-d",
        )
        lan_d2 = store.upsert_peer(
            CreatePeerRequest("lan", "http://10.10.10.40:9082"),
            probed_server_device_id="pc-d",
        )
        removed = store.reclaim_stale_lan_base_url(
            "http://192.168.1.40:9082", owner_server_device_id="pc-a"
        )
        assert set(removed) == {lan_b.target_id, lan_d1.target_id}
        remaining_ids = {p.target_id for p in store.list_peers()}
        assert {gate_b.target_id, lan_c.target_id, lan_d2.target_id} <= remaining_ids
        assert lan_b.target_id not in remaining_ids
        assert lan_d1.target_id not in remaining_ids
    finally:
        store.close()


def test_config_store_maps_unset_and_explicit_lan_enabled_safely(tmp_path: Path) -> None:
    for name, raw_remote, expected in (
        ("unset", {"gateUrl": "https://gate.example"}, False),
        ("explicit_false", {"lanEnabled": False, "lanHost": ""}, False),
        ("explicit_true", {"lanEnabled": True, "lanHost": ""}, True),
    ):
        case_dir = tmp_path / name
        case_dir.mkdir()
        (case_dir / "preferences.json").write_text(
            json.dumps({"remoteAccess": raw_remote}),
            encoding="utf-8",
        )
        store = SqliteRemoteAccessStore(case_dir / "remote_access.db")
        try:
            config = store.get_config()
            assert config.lan_enabled is expected
            assert config.lan_interfaces is None
        finally:
            store.close()


def test_config_store_persists_and_preserves_lan_interfaces(tmp_path: Path) -> None:
    store = SqliteRemoteAccessStore(tmp_path / "remote_access.db")
    prefs_path = tmp_path / "preferences.json"
    now = datetime(2026, 12, 18, 9, 0, tzinfo=UTC)
    try:
        # Unset lan_interfaces omits lanInterfaces from preferences.json
        initial = store.save_lan_config(
            enabled=True, port=9082, host="", server_device_id="pc-lan-01", updated_at=now
        )
        assert initial.lan_interfaces is None
        raw = json.loads(prefs_path.read_text(encoding="utf-8"))
        assert "lanInterfaces" not in raw["remoteAccess"]

        # Explicit tuple persists to lanInterfaces
        selected = store.save_lan_config(
            enabled=True,
            port=9083,
            host="",
            interfaces=("Wi-Fi", "Ethernet"),
            server_device_id="pc-lan-01",
            updated_at=now,
        )
        assert selected.lan_interfaces == ("Wi-Fi", "Ethernet")
        raw = json.loads(prefs_path.read_text(encoding="utf-8"))
        assert raw["remoteAccess"]["lanInterfaces"] == ["Wi-Fi", "Ethernet"]

        # Calling save_lan_config without interfaces preserves existing tuple
        preserved = store.save_lan_config(
            enabled=False, port=9083, host="", server_device_id="pc-lan-01", updated_at=now
        )
        assert preserved.lan_interfaces == ("Wi-Fi", "Ethernet")

        # Explicit empty tuple persists [] (all disabled)
        empty = store.save_lan_config(
            enabled=False,
            port=9083,
            host="",
            interfaces=(),
            server_device_id="pc-lan-01",
            updated_at=now,
        )
        assert empty.lan_interfaces == ()
        raw = json.loads(prefs_path.read_text(encoding="utf-8"))
        assert raw["remoteAccess"]["lanInterfaces"] == []
        assert store.get_config().lan_interfaces == ()
    finally:
        store.close()


def test_config_store_migrates_legacy_single_gateway_and_syncs_multi_gateway_writeback(
    tmp_path: Path,
) -> None:
    from conflua.application.dto.remote_access import RemoteGateway

    # 1. Legacy preferences with top-level enabled + gateUrl and gateway items lacking enabled
    legacy_dir = tmp_path / "legacy_multi"
    legacy_dir.mkdir()
    (legacy_dir / "preferences.json").write_text(
        json.dumps(
            {
                "remoteAccess": {
                    "enabled": True,
                    "gateUrl": "https://gate-b.example/",
                    "gateways": [
                        {"id": "gw-a", "label": "Gate A", "url": "https://gate-a.example"},
                        {"id": "gw-b", "label": "Gate B", "url": "https://gate-b.example"},
                    ],
                }
            }
        ),
        encoding="utf-8",
    )
    store = SqliteRemoteAccessStore(legacy_dir / "remote_access.db")
    try:
        migrated = store.get_config()
        assert migrated.enabled is True
        assert migrated.gate_url == "https://gate-b.example/"
        assert [(gw.id, gw.enabled) for gw in migrated.gateways] == [
            ("gw-a", False),
            ("gw-b", True),
        ]

        # Writing back two enabled gateways syncs summary enabled and gateUrl
        now = datetime(2026, 12, 18, 12, 0, tzinfo=UTC)
        saved = store.save_gateways(
            gateways=(
                RemoteGateway(
                    id="gw-a", label="Gate A", url="https://gate-a.example", enabled=True
                ),
                RemoteGateway(
                    id="gw-b", label="Gate B", url="https://gate-b.example", enabled=True
                ),
            ),
            server_device_id="pc-multi-01",
            device_secret="sec_multi_secret_value_1234567890",
            updated_at=now,
        )
        assert saved.enabled is True
        raw = json.loads((legacy_dir / "preferences.json").read_text(encoding="utf-8"))
        assert raw["remoteAccess"]["enabled"] is True
        assert [gw["enabled"] for gw in raw["remoteAccess"]["gateways"]] == [True, True]

        # Disabling gw-b shifts summary gateUrl to remaining enabled gateway gw-a
        only_a = store.save_gateways(
            gateways=(
                RemoteGateway(
                    id="gw-a", label="Gate A", url="https://gate-a.example", enabled=True
                ),
                RemoteGateway(
                    id="gw-b", label="Gate B", url="https://gate-b.example", enabled=False
                ),
            ),
            updated_at=now,
        )
        assert only_a.enabled is True
        assert only_a.gate_url == "https://gate-a.example"

        # Explicit enabled=false on all gateways is authoritative even if legacy enabled=true
        raw = json.loads((legacy_dir / "preferences.json").read_text(encoding="utf-8"))
        raw["remoteAccess"]["enabled"] = True
        for gw in raw["remoteAccess"]["gateways"]:
            gw["enabled"] = False
        (legacy_dir / "preferences.json").write_text(json.dumps(raw), encoding="utf-8")
        reloaded = store.get_config()
        assert reloaded.enabled is False
        assert all(not gw.enabled for gw in reloaded.gateways)
    finally:
        store.close()

    # 2. Legacy preferences with enabled=True and gateUrl only (empty gateways)
    legacy_single_dir = tmp_path / "legacy_single"
    legacy_single_dir.mkdir()
    (legacy_single_dir / "preferences.json").write_text(
        json.dumps({"remoteAccess": {"enabled": True, "gateUrl": "https://only.gate.example"}}),
        encoding="utf-8",
    )
    single_store = SqliteRemoteAccessStore(legacy_single_dir / "remote_access.db")
    try:
        cfg = single_store.get_config()
        assert cfg.enabled is True
        assert len(cfg.gateways) == 1
        assert cfg.gateways[0].url == "https://only.gate.example"
        assert cfg.gateways[0].enabled is True
    finally:
        single_store.close()
