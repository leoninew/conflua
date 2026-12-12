import json
from datetime import UTC, datetime, timedelta
from pathlib import Path
from unittest.mock import Mock

from fastapi import FastAPI
from pytest import MonkeyPatch

from conflua.application.dto.remote_access import SERVER_DEVICE_ID_PATTERN, PendingPairing
from conflua.bootstrap.config import load_settings
from conflua.bootstrap.desktop import (
    DesktopExitBridge,
    DesktopPathBridge,
    DesktopWindowBridge,
)
from conflua.bootstrap.preferences import create_preferences_service
from conflua.bootstrap.remote_access import DesktopRemoteAccessBridge, create_desktop_remote_access
from conflua.bootstrap.settings import Settings
from conflua.infrastructure.remote_access.lan_network import LanInterface


def test_remote_access_settings_map_to_app_config(monkeypatch: MonkeyPatch) -> None:
    monkeypatch.delenv("CONFLUA_PROFILE", raising=False)
    monkeypatch.delenv("CONFLUA_REMOTE_ACCESS__VISIBLE", raising=False)
    monkeypatch.delenv("CONFLUA_REMOTE_ACCESS__ENABLED", raising=False)
    monkeypatch.delenv("CONFLUA_REMOTE_ACCESS__GATE_URL", raising=False)
    load_settings.cache_clear()
    default_settings = load_settings()
    assert default_settings.remote_access.visible is False
    assert default_settings.remote_access.enabled is True
    assert default_settings.remote_access.gate_url == "https://conflua.preflite.cn"
    default_app_config = default_settings.to_app_config()
    assert default_app_config.remote_access.visible is False
    assert default_app_config.remote_access.enabled is True
    assert default_app_config.remote_access.gate_url == "https://conflua.preflite.cn"

    monkeypatch.setenv("CONFLUA_REMOTE_ACCESS__VISIBLE", "true")
    monkeypatch.setenv("CONFLUA_REMOTE_ACCESS__ENABLED", "true")
    monkeypatch.setenv("CONFLUA_REMOTE_ACCESS__GATE_URL", "https://gate.example/")
    monkeypatch.setenv("CONFLUA_REMOTE_ACCESS__SERVER_DEVICE_ID", "pc-home-01")
    monkeypatch.setenv("CONFLUA_REMOTE_ACCESS__DEVICE_SECRET", "sec_env_secret")
    monkeypatch.setenv("CONFLUA_REMOTE_ACCESS__HEARTBEAT_INTERVAL_SECONDS", "15")
    load_settings.cache_clear()

    settings = load_settings()
    config = settings.to_app_config()

    assert settings.remote_access.visible is True
    assert settings.remote_access.enabled is True
    assert settings.remote_access.gate_url == "https://gate.example"
    assert settings.remote_access.server_device_id == "pc-home-01"
    assert config.remote_access.visible is True
    assert config.remote_access.enabled is True
    assert config.remote_access.gate_url == "https://gate.example"
    assert config.remote_access.server_device_id == "pc-home-01"
    assert config.remote_access.heartbeat_interval_seconds == 15
    assert "sec_env_secret" not in repr(settings.remote_access)
    assert "sec_env_secret" not in repr(config)


def test_desktop_window_bridge_remote_access_contract_and_notifications(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    monkeypatch.setattr(
        "conflua.bootstrap.remote_access.active_lan_interfaces",
        lambda: [
            LanInterface("192.168.1.10", "Wi-Fi"),
            LanInterface("10.0.0.1", "VPN"),
        ],
    )
    settings: Settings = load_settings()
    runtime = create_desktop_remote_access(
        app=FastAPI(),
        loop=None,
        user_root=tmp_path,
        settings=settings,
    )
    window = Mock()
    runtime.attach_window(window)

    exit_bridge = DesktopExitBridge(None, lambda: "en", lambda _lang: None, None)
    path_bridge = DesktopPathBridge(Mock())
    bridge = DesktopWindowBridge(exit_bridge, path_bridge, runtime.bridge)

    try:
        initial = bridge.remote_access_get_state()
        auto_server_device_id = initial["config"]["serverDeviceId"]
        assert SERVER_DEVICE_ID_PATTERN.fullmatch(auto_server_device_id) is not None
        assert "-" in auto_server_device_id
        assert len(auto_server_device_id.rsplit("-", 1)[1]) == 8
        assert len(initial["gateways"]) == 1
        default_gateway = initial["gateways"][0]
        assert default_gateway["label"] == "conflua.preflite.cn"
        assert default_gateway["url"] == "https://conflua.preflite.cn"
        assert initial == {
            "lan": {
                "enabled": False,
                "port": 9082,
                "status": "disabled",
                "lastError": None,
                "selectedHost": None,
                "pairingUrl": None,
                "addresses": [
                    {
                        "host": "192.168.1.10",
                        "label": "Wi-Fi",
                        "url": "http://192.168.1.10:9082",
                        "preferred": False,
                    },
                    {
                        "host": "10.0.0.1",
                        "label": "VPN",
                        "url": "http://10.0.0.1:9082",
                        "preferred": False,
                    },
                ],
            },
            "config": {
                "enabled": True,
                "gateUrl": "https://conflua.preflite.cn",
                "serverDeviceId": auto_server_device_id,
                "hasDeviceSecret": True,
                "pairingUrl": f"https://conflua.preflite.cn/remote/pair?device={auto_server_device_id}",
            },
            "gateways": [default_gateway],
            "connectionStatus": "disabled",
            "lastError": None,
            "connectedAt": None,
            "pendingPairings": [],
            "grants": [],
        }

        edited = bridge.remote_access_save_lan_config({"host": "10.0.0.1", "port": 9083})
        assert edited["lan"]["selectedHost"] == "10.0.0.1"
        assert edited["lan"]["addresses"][1]["preferred"] is True
        assert edited["lan"]["addresses"][1]["url"] == "http://10.0.0.1:9083"
        cleared_host = bridge.remote_access_save_lan_config({"host": ""})
        assert cleared_host["lan"]["enabled"] is False
        assert cleared_host["lan"]["selectedHost"] is None
        assert bridge.remote_access_set_lan_enabled(False)["lan"]["port"] == 9083

        # Auto-generated identity is saved in device.json (not preferences.json)
        # and hidden from public preferences
        device_file = tmp_path / "device.json"
        raw_device = json.loads(device_file.read_text(encoding="utf-8"))
        assert raw_device["version"] == 1
        assert raw_device["deviceId"] == auto_server_device_id
        assert raw_device["keyAlgorithm"] == "ecdsa-p256"
        auto_secret = raw_device["deviceSecret"]
        assert len(auto_secret) >= 32
        assert auto_secret not in str(initial)
        assert raw_device["privateKey"] not in str(initial)

        prefs_file = tmp_path / "preferences.json"
        raw_prefs = json.loads(prefs_file.read_text(encoding="utf-8"))
        assert "serverDeviceId" not in raw_prefs["remoteAccess"]
        assert "deviceSecret" not in raw_prefs["remoteAccess"]

        prefs_service = create_preferences_service(settings, user_root=tmp_path)
        public_prefs = prefs_service.get().model_dump(by_alias=True)
        assert "remoteAccess" not in public_prefs
        assert auto_secret not in str(public_prefs)

        # Updating regular preferences keeps remoteAccess in preferences.json without identity
        prefs_service.update(theme="dark")
        after_theme = json.loads(prefs_file.read_text(encoding="utf-8"))
        assert after_theme["theme"] == "dark"
        assert "serverDeviceId" not in after_theme["remoteAccess"]
        assert "deviceSecret" not in after_theme["remoteAccess"]

        # Saving only gateUrl automatically enables remote access with the auto-generated identity
        url_only = bridge.remote_access_save_config({"gateUrl": "http://192.168.1.5:8443"})
        assert url_only["config"] == {
            "enabled": True,
            "gateUrl": "http://192.168.1.5:8443",
            "serverDeviceId": auto_server_device_id,
            "hasDeviceSecret": True,
            "pairingUrl": f"http://192.168.1.5:8443/remote/pair?device={auto_server_device_id}",
        }

        # Clearing gateUrl disables remote access while preserving saved gateways
        cleared = bridge.remote_access_save_config({"gateUrl": ""})
        assert cleared["config"]["enabled"] is False
        assert cleared["config"]["gateUrl"] == ""
        assert cleared["config"]["pairingUrl"] is None
        assert [gw["url"] for gw in cleared["gateways"]] == [
            "https://conflua.preflite.cn",
            "http://192.168.1.5:8443",
        ]

        # PyWebView single-argument gateway methods manage saved gateways cleanly
        added_gw = bridge.remote_access_add_gateway(
            {"url": "https://gate-extra.example/", "label": "Extra", "activate": False}
        )
        assert [gw["label"] for gw in added_gw["gateways"]] == [
            "conflua.preflite.cn",
            "192.168.1.5:8443",
            "Extra",
        ]
        gw_id = added_gw["gateways"][2]["id"]
        renamed_gw = bridge.remote_access_update_gateway({"gatewayId": gw_id, "label": "Main Gate"})
        assert renamed_gw["gateways"][2]["label"] == "Main Gate"
        selected_gw = bridge.remote_access_select_gateway(gw_id)
        assert selected_gw["config"]["enabled"] is True
        assert selected_gw["config"]["gateUrl"] == "https://gate-extra.example"
        bridge.remote_access_set_enabled(False)
        deleted_gw = bridge.remote_access_delete_gateway(gw_id)
        assert [gw["url"] for gw in deleted_gw["gateways"]] == [
            "https://conflua.preflite.cn",
            "http://192.168.1.5:8443",
        ]

        saved = bridge.remote_access_save_config(
            {
                "gateUrl": "https://gate.example/",
                "serverDeviceId": "pc-home-01",
                "deviceSecret": "sec_secret_never_exposed",
                "enabled": True,
            }
        )
        assert saved["config"] == {
            "enabled": True,
            "gateUrl": "https://gate.example",
            "serverDeviceId": "pc-home-01",
            "hasDeviceSecret": True,
            "pairingUrl": "https://gate.example/remote/pair?device=pc-home-01",
        }
        assert "sec_secret_never_exposed" not in str(saved)

        # Saving same serverDeviceId with empty secret retains existing secret
        resaved = bridge.remote_access_save_config(
            {
                "gateUrl": "http://127.0.0.1:9090",
                "serverDeviceId": "pc-home-01",
                "deviceSecret": "",
            }
        )
        assert resaved["config"]["hasDeviceSecret"] is True
        assert (
            resaved["config"]["pairingUrl"] == "http://127.0.0.1:9090/remote/pair?device=pc-home-01"
        )

        now = datetime.now(UTC)
        runtime.service.register_pair_request(
            PendingPairing(
                request_id="pair_1",
                server_device_id="pc-home-01",
                device_label="iPhone Safari",
                fingerprint="a1b2c3d4",
                confirm_code="482917",
                received_at=now,
                expires_at=now + timedelta(seconds=120),
            )
        )
        runtime.service.register_pair_request(
            PendingPairing(
                request_id="pair_2",
                server_device_id="pc-home-01",
                device_label="Android Chrome",
                fingerprint="e5f6a7b8",
                confirm_code="998877",
                received_at=now + timedelta(seconds=1),
                expires_at=now + timedelta(seconds=120),
            )
        )

        state_with_pending = bridge.remote_access_get_state()
        assert [item["requestId"] for item in state_with_pending["pendingPairings"]] == [
            "pair_1",
            "pair_2",
        ]
        assert state_with_pending["pendingPairings"][0]["confirmCode"] == "482917"
        assert state_with_pending["pendingPairings"][0]["accessMode"] == "gate"

        after_approve = bridge.remote_access_approve_pairing("pair_1")
        assert [item["requestId"] for item in after_approve["pendingPairings"]] == ["pair_2"]
        assert len(after_approve["grants"]) == 1
        grant_id = after_approve["grants"][0]["grantId"]
        assert after_approve["grants"][0]["status"] == "active"
        assert after_approve["grants"][0]["accessMode"] == "gate"

        after_reject = bridge.remote_access_reject_pairing("pair_2")
        assert after_reject["pendingPairings"] == []

        after_revoke = bridge.remote_access_revoke_grant(grant_id)
        assert after_revoke["grants"][0]["status"] == "revoked"
        assert after_revoke["grants"][0]["revokedAt"] is not None
        assert bridge.remote_access_get_state()["grants"][0]["grantId"] == grant_id

        after_disable = bridge.remote_access_set_enabled(False)
        assert after_disable["config"]["enabled"] is False
        assert after_disable["connectionStatus"] == "disabled"
    finally:
        runtime.close()

    # Restarting does not load historically revoked grants or legacy unselected LAN access
    prefs_path = tmp_path / "preferences.json"
    prefs_payload = json.loads(prefs_path.read_text(encoding="utf-8"))
    prefs_payload["remoteAccess"]["lanEnabled"] = True
    prefs_payload["remoteAccess"]["lanHost"] = ""
    prefs_path.write_text(json.dumps(prefs_payload), encoding="utf-8")

    restarted = create_desktop_remote_access(
        app=FastAPI(),
        loop=None,
        user_root=tmp_path,
        settings=settings,
    )
    try:
        restarted_state = restarted.bridge.remote_access_get_state()
        assert restarted_state["grants"] == []
        assert restarted_state["lan"]["enabled"] is False
        assert restarted_state["lan"]["selectedHost"] is None
    finally:
        restarted.close()


def test_desktop_remote_access_bridge_caches_lan_interfaces_with_ttl_and_refresh(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    calls = 0
    now = 100.0
    current_interfaces = [LanInterface("192.168.1.10", "Wi-Fi")]

    def fake_interfaces() -> list[LanInterface]:
        nonlocal calls
        calls += 1
        return list(current_interfaces)

    monkeypatch.setattr("conflua.bootstrap.remote_access.active_lan_interfaces", fake_interfaces)
    runtime = create_desktop_remote_access(
        app=FastAPI(),
        loop=None,
        user_root=tmp_path,
        settings=load_settings(),
    )
    bridge = DesktopRemoteAccessBridge(
        runtime.service, lan_interfaces_ttl_seconds=15.0, monotonic_fn=lambda: now
    )
    try:
        first = bridge.remote_access_get_state()
        assert calls == 1
        assert [item["host"] for item in first["lan"]["addresses"]] == ["192.168.1.10"]

        current_interfaces = [LanInterface("192.168.1.20", "Ethernet")]
        now += 5.0
        cached = bridge.remote_access_get_state()
        assert calls == 1
        assert [item["host"] for item in cached["lan"]["addresses"]] == ["192.168.1.10"]

        now += 11.0
        expired = bridge.remote_access_get_state()
        assert calls == 2
        assert [item["host"] for item in expired["lan"]["addresses"]] == ["192.168.1.20"]

        current_interfaces = [LanInterface("10.0.0.5", "VPN")]
        window_bridge = DesktopWindowBridge(
            DesktopExitBridge(None, lambda: "en", lambda _lang: None, None),
            DesktopPathBridge(Mock()),
            bridge,
        )
        refreshed = window_bridge.remote_access_refresh_state()
        assert calls == 3
        assert [item["host"] for item in refreshed["lan"]["addresses"]] == ["10.0.0.5"]

        current_interfaces = [LanInterface("192.168.1.30", "Wi-Fi")]
        saved_lan = bridge.remote_access_save_lan_config({"host": "192.168.1.30", "port": 9082})
        assert calls == 4
        assert saved_lan["lan"]["selectedHost"] == "192.168.1.30"
        assert [item["host"] for item in saved_lan["lan"]["addresses"]] == ["192.168.1.30"]
    finally:
        bridge.close()
        runtime.close()


def test_create_desktop_remote_access_preserves_disabled_and_deleted_default_gateway(
    tmp_path: Path,
) -> None:
    settings = load_settings()
    first = create_desktop_remote_access(
        app=FastAPI(),
        loop=None,
        user_root=tmp_path,
        settings=settings,
    )
    try:
        initial = first.bridge.remote_access_get_state()
        assert initial["config"]["enabled"] is True
        assert initial["config"]["gateUrl"] == "https://conflua.preflite.cn"
        default_id = initial["gateways"][0]["id"]

        first.bridge.remote_access_add_gateway(
            {"url": "https://custom.gate.example", "label": "Custom", "activate": False}
        )
        first.bridge.remote_access_set_enabled(False)
        after_delete = first.bridge.remote_access_delete_gateway(default_id)
        assert after_delete["config"]["enabled"] is False
        assert after_delete["config"]["gateUrl"] == ""
        assert [gw["url"] for gw in after_delete["gateways"]] == ["https://custom.gate.example"]
    finally:
        first.close()

    restarted = create_desktop_remote_access(
        app=FastAPI(),
        loop=None,
        user_root=tmp_path,
        settings=settings,
    )
    try:
        state = restarted.bridge.remote_access_get_state()
        assert state["config"]["enabled"] is False
        assert state["config"]["gateUrl"] == ""
        assert [gw["url"] for gw in state["gateways"]] == ["https://custom.gate.example"]
    finally:
        restarted.close()
