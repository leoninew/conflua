from dataclasses import replace
from datetime import UTC, datetime, timedelta
from pathlib import Path
from typing import Any
from unittest.mock import Mock

import pytest

from conflua.application.dto.remote_access import (
    SERVER_DEVICE_ID_PATTERN,
    AddGatewayRequest,
    PairingApprovalResult,
    PendingPairing,
    SaveLanConfigRequest,
    SaveRemoteConfigRequest,
    TunnelStatus,
    UpdateGatewayRequest,
)
from conflua.application.errors.remote_access import (
    GatewayAlreadyExistsError,
    GatewayInUseError,
    GatewayNotFoundError,
    GrantNotFoundError,
    InvalidRemoteConfigError,
    PairingAlreadyDecidedError,
    PairingExpiredError,
    PairingNotFoundError,
)
from conflua.application.remote_access.service import (
    MAX_PAIRING_TTL,
    RemoteAccessService,
    generate_server_device_id,
    hash_token,
)
from conflua.infrastructure.remote_access.store import SqliteRemoteAccessStore


class FakeClock:
    def __init__(self, current: datetime) -> None:
        self.current = current

    def __call__(self) -> datetime:
        return self.current

    def advance(self, seconds: float) -> None:
        self.current += timedelta(seconds=seconds)


def _make_tunnel_mock(status: TunnelStatus | None = None) -> Mock:
    tunnel = Mock()
    tunnel.status.return_value = status or TunnelStatus(connection_status="connected")
    return tunnel


@pytest.mark.parametrize(
    "gate_url",
    [
        "https://gate.conflua.example/",
        "http://127.0.0.1:9090",
        "http://localhost:8080/",
        "http://[::1]:8080",
    ],
)
def test_save_config_accepts_https_and_loopback_http(tmp_path: Path, gate_url: str) -> None:
    store = SqliteRemoteAccessStore(tmp_path / "remote_access.db")
    tunnel = _make_tunnel_mock()
    service = RemoteAccessService(store, tunnel=tunnel)
    try:
        snapshot = service.save_config(
            SaveRemoteConfigRequest(
                gate_url=gate_url,
                server_device_id="pc-home-01",
                device_secret="sec_value_1234",
                enabled=True,
            )
        )
        assert snapshot.config.enabled is True
        assert snapshot.config.has_device_secret is True
        assert (
            snapshot.config.pairing_url == f"{gate_url.rstrip('/')}/remote/pair?device=pc-home-01"
        )
        tunnel.apply_config.assert_called_once()
        # Secrets must never appear in repr()
        assert "sec_value_1234" not in repr(snapshot.config)
        assert "sec_value_1234" not in repr(snapshot)

        # Updating gate_url on the same serverDeviceId with blank secret preserves existing secret
        updated = service.save_config(
            SaveRemoteConfigRequest(
                gate_url="https://gate2.example",
                server_device_id="pc-home-01",
                device_secret="",
                enabled=None,
            )
        )
        assert updated.config.has_device_secret is True
        assert updated.config.enabled is True
        assert store.get_config().device_secret == "sec_value_1234"

        # Changing serverDeviceId without providing a new secret rotates to a fresh secret
        rotated = service.save_config(
            SaveRemoteConfigRequest(
                gate_url="https://gate2.example",
                server_device_id="pc-work-02",
                device_secret="",
                enabled=True,
            )
        )
        assert rotated.config.server_device_id == "pc-work-02"
        assert rotated.config.has_device_secret is True
        assert store.get_config().device_secret != "sec_value_1234"
        assert len(store.get_config().device_secret) >= 32

        # Saving with gateUrl alone keeps existing serverDeviceId & secret and auto-enables
        url_only = service.save_config(SaveRemoteConfigRequest(gate_url="http://192.168.1.20:8443"))
        assert url_only.config.enabled is True
        assert url_only.config.gate_url == "http://192.168.1.20:8443"
        assert url_only.config.server_device_id == "pc-work-02"
        assert url_only.config.has_device_secret is True

        # Clearing gate_url disables remote access while keeping identity and gateways
        cleared = service.save_config(SaveRemoteConfigRequest(gate_url=""))
        assert cleared.config.enabled is False
        assert cleared.config.gate_url == ""
        assert cleared.config.server_device_id == "pc-work-02"
        assert cleared.config.has_device_secret is True
        assert [gw.url for gw in cleared.config.gateways] == [
            gate_url.rstrip("/"),
            "https://gate2.example",
            "http://192.168.1.20:8443",
        ]
    finally:
        store.close()


def test_multi_gateway_crud_selection_and_active_protection(tmp_path: Path) -> None:
    store = SqliteRemoteAccessStore(tmp_path / "remote_access.db")
    tunnel = _make_tunnel_mock()
    service = RemoteAccessService(store, tunnel=tunnel)
    try:
        added_default = service.add_gateway(
            AddGatewayRequest(url="https://conflua.preflite.cn/", label="  ", activate=False)
        )
        assert len(added_default.config.gateways) == 1
        first = added_default.config.gateways[0]
        assert first.url == "https://conflua.preflite.cn"
        assert first.label == "conflua.preflite.cn"
        assert added_default.config.enabled is False
        assert added_default.config.gate_url == ""
        tunnel.apply_config.assert_not_called()

        with pytest.raises(GatewayAlreadyExistsError):
            service.add_gateway(AddGatewayRequest(url="https://conflua.preflite.cn"))

        added_second = service.add_gateway(
            AddGatewayRequest(url="https://gate.work.example:8443", label="Work", activate=True)
        )
        second = added_second.config.gateways[1]
        assert second.label == "Work"
        assert added_second.config.enabled is True
        assert added_second.config.gate_url == "https://gate.work.example:8443"
        assert SERVER_DEVICE_ID_PATTERN.fullmatch(added_second.config.server_device_id)
        assert added_second.config.has_device_secret is True
        assert tunnel.apply_config.call_count == 1

        # Active gateway cannot be deleted
        with pytest.raises(GatewayInUseError):
            service.delete_gateway(second.id)

        # Updating active gateway URL reconnects tunnel and updates gateUrl
        updated = service.update_gateway(
            UpdateGatewayRequest(
                gateway_id=second.id,
                label="Work Updated",
                url="https://gate2.work.example/",
            )
        )
        assert updated.config.gateways[1].label == "Work Updated"
        assert updated.config.gateways[1].url == "https://gate2.work.example"
        assert updated.config.gate_url == "https://gate2.work.example"
        assert tunnel.apply_config.call_count == 2

        # Validation guards
        with pytest.raises(InvalidRemoteConfigError):
            service.update_gateway(UpdateGatewayRequest(gateway_id=first.id))
        with pytest.raises(InvalidRemoteConfigError):
            service.update_gateway(UpdateGatewayRequest(gateway_id=first.id, label="   "))
        with pytest.raises(GatewayAlreadyExistsError):
            service.update_gateway(
                UpdateGatewayRequest(gateway_id=first.id, url="https://gate2.work.example")
            )
        with pytest.raises(GatewayNotFoundError):
            service.select_gateway("gw_missing")

        # Selecting first gateway enables it concurrently without disabling second gateway
        selected = service.select_gateway(first.id)
        assert selected.config.enabled is True
        assert selected.config.gate_url == first.url
        assert [gw.enabled for gw in selected.config.gateways] == [True, True]
        tunnel.reconnect_gateway.assert_not_called()

        # Selecting an already-enabled gateway forces reconnect on that gateway only
        service.select_gateway(first.id)
        tunnel.reconnect_gateway.assert_called_once_with(first.id)

        # Second gateway is still enabled so deleting it must still fail with GatewayInUseError
        with pytest.raises(GatewayInUseError):
            service.delete_gateway(second.id)

        # Disabling second gateway independently allows deleting it while first stays enabled
        disabled_second = service.update_gateway(
            UpdateGatewayRequest(gateway_id=second.id, enabled=False)
        )
        assert disabled_second.config.enabled is True
        assert [gw.enabled for gw in disabled_second.config.gateways] == [True, False]
        after_delete = service.delete_gateway(second.id)
        assert [gw.id for gw in after_delete.config.gateways] == [first.id]
        assert after_delete.config.enabled is True

        # Disabling active gateway allows deleting it and clears gateUrl
        service.set_enabled(False)
        empty_after_delete = service.delete_gateway(first.id)
        assert empty_after_delete.config.gateways == ()
        assert empty_after_delete.config.gate_url == ""
        assert empty_after_delete.config.enabled is False
    finally:
        store.close()


@pytest.mark.parametrize(
    ("gate_url", "server_device_id"),
    [
        ("not-a-url", "pc-home-01"),
        ("ftp://gate.example.com", "pc-home-01"),
        ("https://user:pass@gate.example.com", "pc-home-01"),
        ("https://gate.example.com?foo=1", "pc-home-01"),
        ("https://gate.example.com", "bad"),
        ("https://gate.example.com", "bad/id"),
    ],
)
def test_save_config_rejects_invalid_gate_url_or_server_device_id(
    tmp_path: Path, gate_url: str, server_device_id: str
) -> None:
    store = SqliteRemoteAccessStore(tmp_path / "remote_access.db")
    service = RemoteAccessService(store)
    try:
        with pytest.raises(InvalidRemoteConfigError):
            service.save_config(
                SaveRemoteConfigRequest(
                    gate_url=gate_url,
                    server_device_id=server_device_id,
                    device_secret="sec_value",
                    enabled=True,
                )
            )
    finally:
        store.close()


def test_pairing_approval_prevents_duplicates_rejects_expired_and_keeps_token_out_of_db(
    tmp_path: Path,
) -> None:
    clock = FakeClock(datetime(2026, 12, 5, 10, 0, tzinfo=UTC))
    store = SqliteRemoteAccessStore(tmp_path / "remote_access.db")
    tunnel = _make_tunnel_mock()
    service = RemoteAccessService(store, tunnel=tunnel, now_fn=clock)
    try:
        service.save_config(
            SaveRemoteConfigRequest(
                gate_url="https://gate.example",
                server_device_id="pc-home-01",
                device_secret="sec_value",
                enabled=True,
            )
        )
        pending_ok = PendingPairing(
            request_id="pair_ok",
            server_device_id="pc-home-01",
            device_label="iPhone Safari",
            fingerprint="fp-1",
            confirm_code="482917",
            received_at=clock(),
            expires_at=clock() + timedelta(seconds=120),
        )
        pending_exp = PendingPairing(
            request_id="pair_exp",
            server_device_id="pc-home-01",
            device_label="Android Chrome",
            fingerprint="fp-2",
            confirm_code="112233",
            received_at=clock(),
            expires_at=clock() + timedelta(seconds=30),
        )
        assert service.register_pair_request(pending_ok) is True
        assert service.register_pair_request(pending_exp) is True
        assert len(service.get_snapshot().pending_pairings) == 2

        approved = service.approve_pairing("pair_ok")
        with pytest.raises(PairingAlreadyDecidedError):
            service.approve_pairing("pair_ok")
        assert isinstance(approved, PairingApprovalResult)
        assert approved.approved is True
        assert approved.grant is not None
        assert approved.device_token is not None
        assert len(approved.device_token) >= 40
        assert approved.device_token not in repr(approved)
        assert store.verify_grant_token(
            server_device_id="pc-home-01",
            token_hash=hash_token(approved.device_token),
            now=clock(),
            last_seen_throttle_seconds=60.0,
        )
        tunnel.send_pair_decision.assert_called_once_with(approved)

        # Unknown request raises PairingNotFoundError
        with pytest.raises(PairingNotFoundError):
            service.approve_pairing("pair_unknown")

        # Expired request raises PairingExpiredError without creating a grant
        clock.advance(40)
        with pytest.raises(PairingExpiredError):
            service.approve_pairing("pair_exp")
        assert len(store.list_grants("pc-home-01")) == 1
    finally:
        store.close()


def test_online_and_offline_grant_revocation(tmp_path: Path) -> None:
    clock = FakeClock(datetime(2026, 12, 5, 10, 0, tzinfo=UTC))
    store = SqliteRemoteAccessStore(tmp_path / "remote_access.db")
    tunnel = _make_tunnel_mock(TunnelStatus(connection_status="disconnected"))
    service = RemoteAccessService(store, tunnel=tunnel, now_fn=clock)
    try:
        service.save_config(
            SaveRemoteConfigRequest(
                gate_url="https://gate.example",
                server_device_id="pc-home-01",
                device_secret="sec_value",
                enabled=True,
            )
        )
        service.register_pair_request(
            PendingPairing(
                request_id="pair_1",
                server_device_id="pc-home-01",
                device_label="iPhone",
                fingerprint="fp-1",
                confirm_code="123456",
                received_at=clock(),
                expires_at=clock() + timedelta(seconds=120),
            )
        )
        approved = service.approve_pairing("pair_1")
        assert approved.grant is not None and approved.device_token is not None

        # Offline revocation persists to SQLite and still notifies tunnel handler safely
        revoked = service.revoke_grant(approved.grant.grant_id)
        assert revoked.status == "revoked"
        tunnel.revoke_grant_streams.assert_called_once_with(approved.grant.grant_id)
        assert service.verify_grant_token("pc-home-01", approved.device_token) is None

        with pytest.raises(GrantNotFoundError):
            service.revoke_grant("grant_missing")
    finally:
        store.close()


def test_lan_only_identity_mode_isolation_and_revoke_hook(tmp_path: Path) -> None:
    store = SqliteRemoteAccessStore(tmp_path / "remote_access.db")
    tunnel = _make_tunnel_mock()
    service = RemoteAccessService(store, tunnel=tunnel)
    now = datetime.now(UTC)
    decisions = Mock()
    lan_runtime = Mock()
    lan_runtime.send_pair_decision = decisions
    service.set_lan_runtime(lan_runtime)
    try:
        config = service.save_lan_config(SaveLanConfigRequest(enabled=True)).config
        assert config.lan_enabled and not config.enabled and not config.gate_url
        assert SERVER_DEVICE_ID_PATTERN.fullmatch(config.server_device_id)
        assert store.get_config().server_device_id == config.server_device_id
        lan = PendingPairing(
            "lan:1",
            config.server_device_id,
            "phone",
            "fp",
            "123456",
            now,
            now + timedelta(minutes=5),
            "lan",
        )
        assert service.register_pair_request(lan)
        assert not service.register_pair_request(
            replace(lan, request_id="gate:1", access_mode="gate")
        )
        service.set_enabled(False)
        approved = service.approve_pairing(lan.request_id)
        decisions.assert_called_once_with(approved)
        tunnel.send_pair_decision.assert_not_called()
        assert approved.grant and approved.device_token and approved.grant.access_mode == "lan"
        token = approved.device_token
        assert service.verify_grant_token(config.server_device_id, token, access_mode="lan")
        service.save_config(SaveRemoteConfigRequest(gate_url="https://gate.example"))
        assert (
            service.verify_grant_token(config.server_device_id, token, access_mode="gate") is None
        )
        assert service.register_pair_request(replace(lan, request_id="gate:2", access_mode="gate"))
        service.save_lan_config(SaveLanConfigRequest(enabled=False))
        assert service.verify_grant_token(config.server_device_id, token, access_mode="lan") is None
        gate = service.approve_pairing("gate:2")
        assert gate.device_token and gate.grant and gate.grant.access_mode == "gate"
        service.save_lan_config(SaveLanConfigRequest(enabled=True))
        assert (
            service.verify_grant_token(
                config.server_device_id, gate.device_token, access_mode="lan"
            )
            is None
        )
        observed = []
        lan_runtime.revoke_grant = lambda grant: observed.append(
            next((g for g in store.list_grants() if g.grant_id == grant.grant_id), None)
        )
        revoked = service.revoke_grant(approved.grant.grant_id)
        assert observed == [revoked] and revoked.status == "revoked"
        assert service.verify_grant_token(config.server_device_id, token, access_mode="lan") is None
        assert service.verify_grant_token(
            config.server_device_id, gate.device_token, access_mode="gate"
        )
        tunnel.revoke_grant_streams.assert_not_called()
    finally:
        store.close()


def test_start_restores_lan_only_listener_and_persists_missing_identity(tmp_path: Path) -> None:
    (tmp_path / "preferences.json").write_text(
        '{"remoteAccess":{"lanEnabled":true,"lanPort":9876}}'
    )
    store = SqliteRemoteAccessStore(tmp_path / "remote_access.db")
    service = RemoteAccessService(store)
    listener = Mock()
    service.attach_lan_listener(listener)
    try:
        service.start()
        config = store.get_config()
        assert SERVER_DEVICE_ID_PATTERN.fullmatch(config.server_device_id)
        assert config.lan_port == 9876 and config.lan_enabled and not config.enabled
        applied = listener.apply_config.call_args.args[0]
        assert applied.server_device_id == config.server_device_id
        service.start()
        assert store.get_config() == config
    finally:
        store.close()


@pytest.mark.parametrize(
    ("hostname", "expected_prefix"),
    [
        ("Leon-MacBook.local", "leon-macbook"),
        ("My Work PC!", "my-work-pc"),
        ("workstation_01.corp.internal", "workstation_01"),
        ("a-very-very-very-long1-workstation-hostname", "a-very-very-very-long1"),
        ("办公室电脑", "pc"),
        ("", "pc"),
        (".local", "pc"),
    ],
)
def test_generate_server_device_id_uses_sanitized_hostname_with_random_suffix(
    hostname: str, expected_prefix: str
) -> None:
    first = generate_server_device_id(hostname)
    second = generate_server_device_id(hostname)

    assert SERVER_DEVICE_ID_PATTERN.fullmatch(first) is not None
    assert SERVER_DEVICE_ID_PATTERN.fullmatch(second) is not None
    assert len(first) <= 32
    assert first.startswith(f"{expected_prefix}-")
    suffix = first.removeprefix(f"{expected_prefix}-")
    assert len(suffix) == 8
    assert first != second


def test_session_revoked_grants_stay_visible_until_restart_and_clearing_host_disables_lan(
    tmp_path: Path,
) -> None:
    store = SqliteRemoteAccessStore(tmp_path / "remote_access.db")
    tick = datetime(2026, 12, 7, 1, 0, tzinfo=UTC)

    def next_now() -> datetime:
        nonlocal tick
        tick += timedelta(seconds=1)
        return tick

    service = RemoteAccessService(store, now_fn=next_now)
    try:
        config = service.save_lan_config(
            SaveLanConfigRequest(host="192.168.1.10", enabled=True)
        ).config
        assert config.lan_enabled and config.lan_host == "192.168.1.10"

        cleared = service.save_lan_config(SaveLanConfigRequest(host="")).config
        assert not cleared.lan_enabled and cleared.lan_host == ""

        service.save_config(
            SaveRemoteConfigRequest(
                gate_url="https://gate.example",
                server_device_id="pc-home-01",
                device_secret="sec_value",
                enabled=True,
            )
        )
        for idx in (1, 2):
            service.register_pair_request(
                PendingPairing(
                    request_id=f"pair_{idx}",
                    server_device_id="pc-home-01",
                    device_label=f"Device {idx}",
                    fingerprint=f"fp-{idx}",
                    confirm_code=f"12345{idx}",
                    received_at=tick,
                    expires_at=tick + timedelta(seconds=120),
                )
            )
        approved_1 = service.approve_pairing("pair_1")
        approved_2 = service.approve_pairing("pair_2")
        assert approved_1.grant and approved_2.grant

        service.revoke_grant(approved_1.grant.grant_id)
        session_grants = service.get_snapshot().grants
        assert [g.grant_id for g in session_grants] == [
            approved_2.grant.grant_id,
            approved_1.grant.grant_id,
        ]
        assert session_grants[1].status == "revoked"

        # New service instance (restart) does not pull historical revoked grants into UI snapshot
        restarted = RemoteAccessService(store)
        assert [g.grant_id for g in restarted.get_snapshot().grants] == [approved_2.grant.grant_id]
        assert len(store.list_grants("pc-home-01")) == 2
        assert len(store.list_grants("pc-home-01", include_revoked=False)) == 1
    finally:
        store.close()


def test_pairing_request_clamps_ttl_to_three_minutes_and_purges_expired_from_snapshot(
    tmp_path: Path,
) -> None:
    assert int(MAX_PAIRING_TTL.total_seconds()) == 180
    clock = FakeClock(datetime(2026, 12, 10, 8, 0, tzinfo=UTC))
    store = SqliteRemoteAccessStore(tmp_path / "remote_access.db")
    tunnel = _make_tunnel_mock()
    state_changes: list[int] = []
    service = RemoteAccessService(
        store,
        tunnel=tunnel,
        now_fn=clock,
        on_state_changed=lambda: state_changes.append(1),
    )
    try:
        service.save_config(
            SaveRemoteConfigRequest(
                gate_url="https://gate.example",
                server_device_id="pc-home-01",
                device_secret="sec_value",
                enabled=True,
            )
        )
        state_changes.clear()

        # Already expired request is rejected immediately without notifying
        already_expired = PendingPairing(
            request_id="pair_old",
            server_device_id="pc-home-01",
            device_label="Old Phone",
            fingerprint="fp-old",
            confirm_code="000000",
            received_at=clock() - timedelta(minutes=5),
            expires_at=clock(),
        )
        assert service.register_pair_request(already_expired) is False
        assert service.get_snapshot().pending_pairings == ()
        assert state_changes == []

        # Request exceeding 3 minutes is clamped to now + 180s
        over_ttl = PendingPairing(
            request_id="pair_long",
            server_device_id="pc-home-01",
            device_label="Long TTL Phone",
            fingerprint="fp-long",
            confirm_code="111111",
            received_at=clock(),
            expires_at=clock() + timedelta(minutes=10),
        )
        assert service.register_pair_request(over_ttl) is True
        assert len(state_changes) == 1

        snapshot = service.get_snapshot()
        assert len(snapshot.pending_pairings) == 1
        assert snapshot.pending_pairings[0].expires_at == clock() + timedelta(seconds=180)

        # Still pending at 179s
        clock.advance(179)
        assert len(service.get_snapshot().pending_pairings) == 1

        # At 180s it is expired, cannot be approved, and is purged from snapshot
        clock.advance(1)
        with pytest.raises(PairingExpiredError):
            service.approve_pairing("pair_long")
        assert service.get_snapshot().pending_pairings == ()

        # Registering two requests and letting one expire purges it on snapshot & approve/reject
        assert service.register_pair_request(
            PendingPairing(
                request_id="pair_short",
                server_device_id="pc-home-01",
                device_label="Short",
                fingerprint="fp-s",
                confirm_code="222222",
                received_at=clock(),
                expires_at=clock() + timedelta(seconds=30),
            )
        )
        assert service.register_pair_request(
            PendingPairing(
                request_id="pair_valid",
                server_device_id="pc-home-01",
                device_label="Valid",
                fingerprint="fp-v",
                confirm_code="333333",
                received_at=clock(),
                expires_at=clock() + timedelta(seconds=120),
            )
        )
        clock.advance(30)
        snap_after = service.get_snapshot()
        assert [p.request_id for p in snap_after.pending_pairings] == ["pair_valid"]

        with pytest.raises(PairingNotFoundError):
            service.approve_pairing("pair_short")

        # Also test reject_pairing on expired request purges remaining expired entries
        assert service.register_pair_request(
            PendingPairing(
                request_id="pair_exp_a",
                server_device_id="pc-home-01",
                device_label="Exp A",
                fingerprint="fp-a",
                confirm_code="444444",
                received_at=clock(),
                expires_at=clock() + timedelta(seconds=10),
            )
        )
        assert service.register_pair_request(
            PendingPairing(
                request_id="pair_exp_b",
                server_device_id="pc-home-01",
                device_label="Exp B",
                fingerprint="fp-b",
                confirm_code="555555",
                received_at=clock(),
                expires_at=clock() + timedelta(seconds=10),
            )
        )
        clock.advance(10)
        tunnel.send_pair_decision.reset_mock()
        rejected = service.reject_pairing("pair_exp_a")
        assert rejected.approved is False
        tunnel.send_pair_decision.assert_not_called()
        assert [p.request_id for p in service.get_snapshot().pending_pairings] == ["pair_valid"]
        with pytest.raises(PairingNotFoundError):
            service.approve_pairing("pair_exp_b")
    finally:
        store.close()


def test_approve_pairing_transient_store_failure_allows_retry_and_lock_discipline(
    tmp_path: Path,
) -> None:
    clock = FakeClock(datetime(2026, 12, 12, 10, 0, tzinfo=UTC))
    store = SqliteRemoteAccessStore(tmp_path / "remote_access.db")
    tunnel = _make_tunnel_mock()
    lock_free_observations: list[bool] = []

    service: RemoteAccessService

    def on_state_changed() -> None:
        acquired = service._config_lock.acquire(blocking=False)
        if acquired:
            service._config_lock.release()
        lock_free_observations.append(acquired)

    service = RemoteAccessService(
        store, tunnel=tunnel, now_fn=clock, on_state_changed=on_state_changed
    )
    try:
        service.save_config(
            SaveRemoteConfigRequest(
                gate_url="https://gate.example",
                server_device_id="pc-home-01",
                device_secret="sec_value",
                enabled=True,
            )
        )
        service.set_enabled(False)
        service.set_enabled(True)
        assert lock_free_observations and all(lock_free_observations)

        pending = PendingPairing(
            request_id="pair_retry",
            server_device_id="pc-home-01",
            device_label="iPhone",
            fingerprint="fp-retry",
            confirm_code="123456",
            received_at=clock(),
            expires_at=clock() + timedelta(seconds=120),
        )
        assert service.register_pair_request(pending) is True

        original_approve = store.approve_device_grant
        failed_once = False

        def flaky_approve(**kwargs: Any) -> Any:
            nonlocal failed_once
            if not failed_once:
                failed_once = True
                raise RuntimeError("transient sqlite busy")
            return original_approve(**kwargs)

        store.approve_device_grant = flaky_approve  # type: ignore[method-assign]

        with pytest.raises(RuntimeError, match="transient sqlite busy"):
            service.approve_pairing("pair_retry")

        # Must not be stuck in _decided or lost from _pending; retry succeeds cleanly.
        assert [p.request_id for p in service.get_snapshot().pending_pairings] == ["pair_retry"]
        approved = service.approve_pairing("pair_retry")
        assert approved.approved is True
        assert approved.grant is not None
        assert len(store.list_grants("pc-home-01")) == 1
    finally:
        store.close()


def test_save_config_clears_auth_challenges_when_server_device_id_changes(tmp_path: Path) -> None:
    from conflua.application.errors.remote_access import DeviceAuthError
    from conflua.application.remote_access.device_crypto import (
        KEY_ALGORITHM,
        generate_ecdsa_p256_keypair,
        public_key_fingerprint,
    )

    clock = FakeClock(datetime(2026, 12, 12, 10, 0, tzinfo=UTC))
    store = SqliteRemoteAccessStore(tmp_path / "remote_access.db")
    service = RemoteAccessService(store, now_fn=clock)
    pub, _priv = generate_ecdsa_p256_keypair()
    client_id = "and-aaaabbbbccccdddd"
    try:
        service.save_config(
            SaveRemoteConfigRequest(
                gate_url="https://gate.example",
                server_device_id="pc-home-01",
                device_secret="sec_value",
                enabled=True,
            )
        )
        store.upsert_trusted_device(
            client_device_id=client_id,
            server_device_id="pc-home-01",
            device_label="Phone",
            key_algorithm=KEY_ALGORITHM,
            public_key=pub,
            fingerprint=public_key_fingerprint(pub),
            now=clock(),
        )
        challenge = service.issue_device_auth_challenge(
            client_device_id=client_id, access_mode="gate"
        )
        assert challenge.challenge_id in service._device_auth._auth_challenges

        service.save_config(
            SaveRemoteConfigRequest(
                gate_url="https://gate.example",
                server_device_id="pc-work-02",
                device_secret="",
                enabled=True,
            )
        )
        assert service._device_auth._auth_challenges == {}
        with pytest.raises(DeviceAuthError) as exc:
            service.exchange_device_auth(
                challenge_id=challenge.challenge_id,
                client_device_id=client_id,
                signature="dummy",
                access_mode="gate",
            )
        assert exc.value.code == "auth_challenge_expired"
    finally:
        store.close()


def test_session_revoked_grants_cache_is_bounded(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    from conflua.application.remote_access import device_auth as device_auth_module

    monkeypatch.setattr(device_auth_module, "_MAX_SESSION_REVOKED_GRANTS", 3)
    clock = FakeClock(datetime(2026, 12, 12, 10, 0, tzinfo=UTC))
    store = SqliteRemoteAccessStore(tmp_path / "remote_access.db")
    service = RemoteAccessService(store, now_fn=clock)
    try:
        service.save_config(
            SaveRemoteConfigRequest(
                gate_url="https://gate.example",
                server_device_id="pc-home-01",
                device_secret="sec_value",
                enabled=True,
            )
        )
        grant_ids: list[str] = []
        for idx in range(5):
            clock.advance(1)
            grant = store.create_grant(
                grant_id=f"grant_{idx}",
                server_device_id="pc-home-01",
                device_label=f"Device {idx}",
                fingerprint=f"fp-{idx}",
                token_hash=f"hash-{idx}",
                created_at=clock(),
            )
            service.revoke_grant(grant.grant_id)
            grant_ids.append(grant.grant_id)

        visible_ids = [g.grant_id for g in service.get_snapshot().grants]
        assert visible_ids == list(reversed(grant_ids[-3:]))
    finally:
        store.close()


def test_save_lan_config_validates_and_applies_per_interface_selection(tmp_path: Path) -> None:
    from conflua.application.dto.remote_access import LanInterface, LanListenerStatus

    for invalid in (["  "], ["ok\x00bad"], ["a" * 129], [123]):
        with pytest.raises(InvalidRemoteConfigError):
            SaveLanConfigRequest(interfaces=invalid)  # type: ignore[arg-type]

    normalized = SaveLanConfigRequest(interfaces=(" Wi-Fi ", "wi-fi", "Ethernet"))
    assert normalized.interfaces == ("Wi-Fi", "Ethernet")

    store = SqliteRemoteAccessStore(tmp_path / "remote_access.db")
    service = RemoteAccessService(store)
    listener = Mock()
    listener.status.return_value = LanListenerStatus("listening", listening_hosts=("192.168.1.10",))
    lan_runtime = Mock()
    service.attach_lan_listener(listener)
    service.set_lan_runtime(lan_runtime)
    active = [
        LanInterface("192.168.1.10", "Wi-Fi"),
        LanInterface("10.0.0.1", "VPN", is_virtual=True),
    ]
    try:
        # Non-empty interfaces auto-enables LAN and generates device ID
        enabled = service.save_lan_config(
            SaveLanConfigRequest(interfaces=("Wi-Fi",), port=9123),
            interfaces=active,
        )
        assert enabled.config.lan_enabled is True
        assert enabled.config.lan_port == 9123
        assert enabled.config.lan_interfaces == ("Wi-Fi",)
        assert SERVER_DEVICE_ID_PATTERN.fullmatch(enabled.config.server_device_id)
        applied_cfg = listener.apply_config.call_args.args[0]
        assert applied_cfg.lan_interfaces == ("Wi-Fi",)
        assert applied_cfg.lan_enabled is True
        assert listener.apply_config.call_args.kwargs == {"interfaces": active}

        # Legacy host update while lan_interfaces is active syncs lan_interfaces
        synced = service.save_lan_config(
            SaveLanConfigRequest(host="10.0.0.1"),
            interfaces=active,
        )
        assert synced.config.lan_host == "10.0.0.1"
        assert synced.config.lan_interfaces == ("VPN",)

        # Empty interfaces disables LAN, clears host, and runs on_lan_disabled
        disabled = service.save_lan_config(
            SaveLanConfigRequest(interfaces=()),
            interfaces=active,
        )
        assert disabled.config.lan_enabled is False
        assert disabled.config.lan_interfaces == ()
        assert disabled.config.lan_host == ""
        lan_runtime.on_lan_disabled.assert_called_once_with()

        # Reconcile passes refreshed interfaces and notifies only when status changes
        notified = Mock()
        service.set_on_state_changed(notified)
        listener.status.side_effect = [
            LanListenerStatus("disabled"),
            LanListenerStatus("disabled"),
            LanListenerStatus("disabled"),
        ]
        service.reconcile_lan_listener(active)
        notified.assert_not_called()

        listener.status.side_effect = [
            LanListenerStatus("disabled"),
            LanListenerStatus("listening", listening_hosts=("192.168.1.10",)),
            LanListenerStatus("listening", listening_hosts=("192.168.1.10",)),
        ]
        reconciled = service.reconcile_lan_listener(active)
        assert reconciled.lan_status.listening_hosts == ("192.168.1.10",)
        notified.assert_called_once_with()
    finally:
        store.close()


def test_multi_gateway_pairing_routing_isolation_and_status_aggregation(tmp_path: Path) -> None:
    from conflua.application.remote_access.device_crypto import (
        KEY_ALGORITHM,
        generate_ecdsa_p256_keypair,
        public_key_fingerprint,
    )

    clock = FakeClock(datetime(2026, 12, 18, 12, 0, tzinfo=UTC))
    store = SqliteRemoteAccessStore(tmp_path / "remote_access.db")
    tunnel = Mock()
    per_gw_status: dict[str, TunnelStatus] = {}
    tunnel.status_by_gateway.side_effect = lambda: dict(per_gw_status)
    tunnel.status.return_value = TunnelStatus(connection_status="disabled")
    service = RemoteAccessService(store, tunnel=tunnel, now_fn=clock)

    try:
        s1 = service.add_gateway(
            AddGatewayRequest(url="https://gate-a.example", label="Gate A", activate=True)
        )
        s2 = service.add_gateway(
            AddGatewayRequest(url="https://gate-b.example", label="Gate B", activate=False)
        )
        gw_a = s2.config.gateways[0]
        gw_b = s2.config.gateways[1]
        assert gw_a.enabled is True
        assert gw_b.enabled is False

        # Independently enable Gate B via update_gateway -> both enabled concurrently
        both = service.update_gateway(UpdateGatewayRequest(gateway_id=gw_b.id, enabled=True))
        assert [gw.enabled for gw in both.config.gateways] == [True, True]
        assert both.config.server_device_id == s1.config.server_device_id

        # Status priority: connected > connecting > auth_error > error > disconnected > disabled
        connected_at = clock()
        per_gw_status.update(
            {
                gw_a.id: TunnelStatus(connection_status="connected", connected_at=connected_at),
                gw_b.id: TunnelStatus(connection_status="error", last_error="boom"),
            }
        )
        snap = service.get_snapshot()
        assert snap.connection_status == "connected"
        assert snap.connected_at == connected_at
        assert snap.gateway_status_map()[gw_a.id].connection_status == "connected"
        assert snap.gateway_status_map()[gw_b.id].connection_status == "error"
        assert snap.gateway_status_map()[gw_b.id].last_error == "boom"

        per_gw_status[gw_a.id] = TunnelStatus(connection_status="connecting")
        per_gw_status[gw_b.id] = TunnelStatus(connection_status="auth_error", last_error="bad")
        assert service.get_snapshot().connection_status == "connecting"

        per_gw_status[gw_a.id] = TunnelStatus(connection_status="disconnected", last_error="drop")
        assert service.get_snapshot().connection_status == "auth_error"
        assert service.get_snapshot().last_error == "bad"

        per_gw_status[gw_b.id] = TunnelStatus(connection_status="error", last_error="cfg")
        assert service.get_snapshot().connection_status == "error"

        # Seed a trusted device & gate auth challenge to verify single-gateway disable preserves it
        pub, _priv = generate_ecdsa_p256_keypair()
        client_id = "and-1122334455667788"
        store.upsert_trusted_device(
            client_device_id=client_id,
            server_device_id=both.config.server_device_id,
            device_label="Phone",
            key_algorithm=KEY_ALGORITHM,
            public_key=pub,
            fingerprint=public_key_fingerprint(pub),
            now=clock(),
        )
        challenge = service.issue_device_auth_challenge(
            client_device_id=client_id, access_mode="gate"
        )

        # Register pending pairings from Gate A and Gate B
        p_a1 = PendingPairing(
            request_id="pair_a1",
            server_device_id=both.config.server_device_id,
            device_label="Phone A1",
            fingerprint="fp-a1",
            confirm_code="111111",
            received_at=clock(),
            expires_at=clock() + timedelta(seconds=120),
            gateway_id=gw_a.id,
        )
        p_a2 = PendingPairing(
            request_id="pair_a2",
            server_device_id=both.config.server_device_id,
            device_label="Phone A2",
            fingerprint="fp-a2",
            confirm_code="222222",
            received_at=clock() + timedelta(seconds=1),
            expires_at=clock() + timedelta(seconds=120),
            gateway_id=gw_a.id,
        )
        p_b1 = PendingPairing(
            request_id="pair_b1",
            server_device_id=both.config.server_device_id,
            device_label="Phone B1",
            fingerprint="fp-b1",
            confirm_code="333333",
            received_at=clock() + timedelta(seconds=2),
            expires_at=clock() + timedelta(seconds=120),
            gateway_id=gw_b.id,
        )
        assert service.register_pair_request(p_a1) is True
        assert service.register_pair_request(p_a2) is True
        assert service.register_pair_request(p_b1) is True

        # Approving pair_a1 routes pair decision specifically to gw_a.id
        approved_a1 = service.approve_pairing("pair_a1")
        tunnel.send_pair_decision.assert_called_once_with(approved_a1, gateway_id=gw_a.id)

        # Disabling Gate A clears only Gate A pending pairings, keeping pair_b1 & challenge
        after_disable_a = service.update_gateway(
            UpdateGatewayRequest(gateway_id=gw_a.id, enabled=False)
        )
        assert [p.request_id for p in after_disable_a.pending_pairings] == ["pair_b1"]
        assert challenge.challenge_id in service._device_auth._auth_challenges
        assert after_disable_a.gateway_status_map()[gw_a.id].connection_status == "disabled"

        # New pair request from disabled Gate A is rejected
        assert (
            service.register_pair_request(
                PendingPairing(
                    request_id="pair_a3",
                    server_device_id=both.config.server_device_id,
                    device_label="Phone A3",
                    fingerprint="fp-a3",
                    confirm_code="444444",
                    received_at=clock(),
                    expires_at=clock() + timedelta(seconds=120),
                    gateway_id=gw_a.id,
                )
            )
            is False
        )

        # Disabling the last enabled gateway (Gate B) clears remaining gate pairings and challenges
        after_disable_b = service.update_gateway(
            UpdateGatewayRequest(gateway_id=gw_b.id, enabled=False)
        )
        assert after_disable_b.config.enabled is False
        assert after_disable_b.pending_pairings == ()
        assert service._device_auth._auth_challenges == {}

        # Legacy set_enabled(True) when all disabled re-enables first gateway
        re_enabled = service.set_enabled(True)
        assert re_enabled.config.enabled is True
        assert [gw.enabled for gw in re_enabled.config.gateways] == [True, False]

        # Legacy set_enabled(True) when already enabled keeps all currently enabled gateways
        service.update_gateway(UpdateGatewayRequest(gateway_id=gw_b.id, enabled=True))
        kept = service.set_enabled(True)
        assert [gw.enabled for gw in kept.config.gateways] == [True, True]

        # Legacy set_enabled(False) disables all gateways
        all_off = service.set_enabled(False)
        assert all_off.config.enabled is False
        assert [gw.enabled for gw in all_off.config.gateways] == [False, False]
    finally:
        store.close()
