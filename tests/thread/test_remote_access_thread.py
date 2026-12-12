import threading
from datetime import UTC, datetime, timedelta
from pathlib import Path
from unittest.mock import Mock

import pytest

from conflua.application.dto.remote_access import (
    PairingApprovalResult,
    PendingPairing,
    SaveRemoteConfigRequest,
    TunnelStatus,
)
from conflua.application.errors.remote_access import PairingAlreadyDecidedError
from conflua.application.remote_access.service import RemoteAccessService, hash_token
from conflua.infrastructure.remote_access.store import SqliteRemoteAccessStore

pytestmark = pytest.mark.thread


def test_store_concurrent_reads_and_writes_are_thread_safe(tmp_path: Path) -> None:
    store = SqliteRemoteAccessStore(tmp_path / "remote_access.db")
    errors: list[BaseException] = []
    barrier = threading.Barrier(8)
    now = datetime(2026, 12, 5, 10, 0, tzinfo=UTC)

    def worker(idx: int) -> None:
        try:
            barrier.wait(timeout=5)
            for step in range(10):
                grant_id = f"grant_{idx}_{step}"
                token_digest = hash_token(f"tok_{idx}_{step}")
                store.create_grant(
                    grant_id=grant_id,
                    server_device_id="pc-home-01",
                    device_label=f"Device {idx}",
                    fingerprint=f"fp-{idx}",
                    token_hash=token_digest,
                    created_at=now + timedelta(seconds=step),
                )
                verified = store.verify_grant_token(
                    server_device_id="pc-home-01",
                    token_hash=token_digest,
                    now=now + timedelta(seconds=step + 1),
                    last_seen_throttle_seconds=0.0,
                )
                assert verified is not None
                if step % 2 == 0:
                    store.revoke_grant(grant_id, revoked_at=now + timedelta(seconds=step + 2))
        except BaseException as exc:  # pragma: no cover
            errors.append(exc)

    threads = [threading.Thread(target=worker, args=(i,)) for i in range(8)]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join(timeout=15)

    try:
        assert errors == []
        grants = store.list_grants("pc-home-01")
        assert len(grants) == 80
        assert sum(1 for item in grants if item.status == "revoked") == 40
        assert sum(1 for item in grants if item.status == "active") == 40
    finally:
        store.close()


def test_pairing_approval_race_allows_single_winner(tmp_path: Path) -> None:
    current = datetime(2026, 12, 5, 12, 0, tzinfo=UTC)
    store = SqliteRemoteAccessStore(tmp_path / "remote.db")
    tunnel = Mock()
    tunnel.status.return_value = TunnelStatus(connection_status="connected")
    service = RemoteAccessService(store, tunnel=tunnel, now_fn=lambda: current)
    try:
        service.save_config(
            SaveRemoteConfigRequest(
                gate_url="https://conflua.example.com",
                server_device_id="pc-home-01",
                enabled=True,
            )
        )
        pending = PendingPairing(
            request_id="pair_ok",
            server_device_id="pc-home-01",
            device_label="iPhone Safari",
            fingerprint="fp-1",
            confirm_code="654321",
            received_at=current,
            expires_at=current + timedelta(seconds=120),
        )
        assert service.register_pair_request(pending) is True

        results: list[object] = []
        barrier = threading.Barrier(4)

        def try_approve() -> None:
            barrier.wait(timeout=5)
            try:
                results.append(service.approve_pairing("pair_ok"))
            except PairingAlreadyDecidedError as exc:
                results.append(exc)

        workers = [threading.Thread(target=try_approve) for _ in range(4)]
        for worker in workers:
            worker.start()
        for worker in workers:
            worker.join(timeout=5)

        successes = [item for item in results if not isinstance(item, Exception)]
        already = [item for item in results if isinstance(item, PairingAlreadyDecidedError)]
        assert len(successes) == 1
        assert len(already) == 3

        approved = successes[0]
        assert isinstance(approved, PairingApprovalResult)
        assert approved.approved is True
        assert approved.grant is not None
        assert approved.device_token is not None
        assert store.verify_grant_token(
            server_device_id="pc-home-01",
            token_hash=hash_token(approved.device_token),
            now=current,
            last_seen_throttle_seconds=60.0,
        )
        tunnel.send_pair_decision.assert_called_once_with(approved)
    finally:
        store.close()
