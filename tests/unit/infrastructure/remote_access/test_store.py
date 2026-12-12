import os
import sqlite3
from datetime import UTC, datetime, timedelta
from pathlib import Path

from pytest import MonkeyPatch

from conflua.application.remote_access.service import hash_token
from conflua.infrastructure.remote_access import store as store_module
from conflua.infrastructure.remote_access.device_identity import DeviceIdentityStore
from conflua.infrastructure.remote_access.store import SqliteRemoteAccessStore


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
    monkeypatch.setattr(store_module, "_is_posix", lambda: True)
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
