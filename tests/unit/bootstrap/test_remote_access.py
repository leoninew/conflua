import json
import socket
from collections.abc import Callable, Sequence
from datetime import UTC, datetime, timedelta
from pathlib import Path
from unittest.mock import Mock

import pytest
from fastapi import FastAPI
from pytest import MonkeyPatch

from conflua.application.dto.remote_access import (
    SERVER_DEVICE_ID_PATTERN,
    LanListenerStatus,
    PendingPairing,
    RemoteInstanceConfig,
)
from conflua.bootstrap.config import load_settings
from conflua.bootstrap.desktop.pywebview.app import DesktopExitBridge
from conflua.bootstrap.desktop.pywebview.bridge import (
    DesktopPathBridge,
    DesktopWindowBridge,
)
from conflua.bootstrap.preferences import create_preferences_service
from conflua.bootstrap.remote_access import DesktopRemoteAccessBridge, create_desktop_remote_access
from conflua.bootstrap.settings import Settings
from conflua.infrastructure.remote_access.lan_listener import _resolve_target_hosts
from conflua.infrastructure.remote_access.lan_network import LanInterface


def _free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
        sock.bind(("127.0.0.1", 0))
        return int(sock.getsockname()[1])


class _StubLanListener:
    def __init__(
        self,
        *,
        interfaces_fn: Callable[[], list[LanInterface]] | None = None,
        failing_hosts: dict[str, str] | None = None,
    ) -> None:
        self.applied: list[RemoteInstanceConfig] = []
        self._interfaces_fn = interfaces_fn
        self._failing_hosts = failing_hosts or {}
        self._status = LanListenerStatus()

    def status(self) -> LanListenerStatus:
        return self._status

    def apply_config(
        self,
        config: RemoteInstanceConfig,
        *,
        interfaces: Sequence[LanInterface] | None = None,
    ) -> None:
        self.applied.append(config)
        if not config.lan_enabled:
            self._status = LanListenerStatus()
            return
        resolved = (
            list(interfaces)
            if interfaces is not None
            else (self._interfaces_fn() if self._interfaces_fn is not None else [])
        )
        targets = _resolve_target_hosts(config, resolved) if resolved else ()
        if not resolved and not targets:
            self._status = LanListenerStatus("listening")
            return
        if not targets:
            self._status = LanListenerStatus("disabled")
            return
        bound = tuple(host for host in targets if host not in self._failing_hosts)
        errors = tuple(
            (host, self._failing_hosts[host]) for host in targets if host in self._failing_hosts
        )
        if bound:
            self._status = LanListenerStatus(
                "listening",
                errors[0][1] if errors else None,
                listening_hosts=bound,
                host_errors=errors,
            )
        else:
            self._status = LanListenerStatus(
                "error",
                errors[0][1] if errors else "bind failed",
                listening_hosts=(),
                host_errors=errors,
            )

    def close(self) -> None:
        self._status = LanListenerStatus()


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
    fake_interfaces = [
        LanInterface("192.168.1.10", "Wi-Fi"),
        LanInterface("10.0.0.1", "VPN", is_virtual=True),
    ]
    monkeypatch.setattr(
        "conflua.bootstrap.remote_access.active_lan_interfaces",
        lambda: list(fake_interfaces),
    )
    settings: Settings = load_settings()
    runtime = create_desktop_remote_access(
        app=FastAPI(),
        loop=None,
        user_root=tmp_path,
        settings=settings,
    )
    runtime.service.attach_lan_listener(
        _StubLanListener(interfaces_fn=lambda: list(fake_interfaces))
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
                "enabled": True,
                "port": 9082,
                "status": "disabled",
                "lastError": None,
                "selectedHost": "192.168.1.10",
                "enabledInterfaces": ["Wi-Fi"],
                "pairingUrl": None,
                "addresses": [
                    {
                        "host": "192.168.1.10",
                        "label": "Wi-Fi",
                        "url": "http://192.168.1.10:9082",
                        "preferred": True,
                        "enabled": True,
                        "listening": False,
                        "isVirtual": False,
                        "error": None,
                    },
                    {
                        "host": "10.0.0.1",
                        "label": "VPN",
                        "url": "http://10.0.0.1:9082",
                        "preferred": False,
                        "enabled": False,
                        "listening": False,
                        "isVirtual": True,
                        "error": None,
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

        lan_port = _free_port()
        edited = bridge.remote_access_save_lan_config({"host": "10.0.0.1", "port": lan_port})
        assert edited["lan"]["enabled"] is True
        assert edited["lan"]["status"] == "listening"
        assert edited["lan"]["selectedHost"] == "10.0.0.1"
        assert edited["lan"]["pairingUrl"] == f"http://10.0.0.1:{lan_port}"
        assert edited["lan"]["addresses"][0]["preferred"] is False
        assert edited["lan"]["addresses"][1]["preferred"] is True
        assert edited["lan"]["addresses"][1]["url"] == f"http://10.0.0.1:{lan_port}"
        cleared_host = bridge.remote_access_save_lan_config({"host": ""})
        assert cleared_host["lan"]["enabled"] is False
        assert cleared_host["lan"]["selectedHost"] is None
        assert cleared_host["lan"]["pairingUrl"] is None
        assert bridge.remote_access_set_lan_enabled(False)["lan"]["port"] == lan_port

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

    # Restarting does not load historically revoked grants and keeps auto-selected LAN access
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
        assert restarted_state["lan"]["enabled"] is True
        assert restarted_state["lan"]["selectedHost"] == "192.168.1.10"
        assert restarted_state["lan"]["addresses"][0]["preferred"] is True
        assert restarted_state["lan"]["addresses"][1]["preferred"] is False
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
        saved_lan = bridge.remote_access_save_lan_config(
            {"host": "192.168.1.30", "port": _free_port()}
        )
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


def test_create_desktop_remote_access_enables_lan_by_default_and_listens_on_start(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    monkeypatch.setattr(
        "conflua.bootstrap.remote_access.active_lan_interfaces",
        lambda: [
            LanInterface("192.168.1.10", "Wi-Fi"),
            LanInterface("10.0.0.1", "VPN"),
        ],
    )
    settings = load_settings()

    # 1. Fresh state without preferences.json defaults to LAN enabled on default port 9082
    fresh_root = tmp_path / "fresh"
    fresh_root.mkdir()
    runtime = create_desktop_remote_access(
        app=FastAPI(),
        loop=None,
        user_root=fresh_root,
        settings=settings,
    )
    stub_listener = _StubLanListener()
    runtime.service.attach_lan_listener(stub_listener)
    try:
        runtime.start()
        assert len(stub_listener.applied) == 1
        assert stub_listener.applied[0].lan_enabled is True
        assert stub_listener.applied[0].lan_port == 9082
        assert stub_listener.applied[0].lan_host == ""

        state = runtime.bridge.remote_access_get_state()
        assert state["lan"]["enabled"] is True
        assert state["lan"]["status"] == "listening"
        assert state["lan"]["selectedHost"] == "192.168.1.10"
        assert state["lan"]["pairingUrl"] == "http://192.168.1.10:9082"
        assert state["lan"]["addresses"][0]["preferred"] is True
        assert state["lan"]["addresses"][1]["preferred"] is False

        persisted = json.loads((fresh_root / "preferences.json").read_text(encoding="utf-8"))
        assert persisted["remoteAccess"]["lanEnabled"] is True
        assert persisted["remoteAccess"]["lanHost"] == ""
        assert persisted["remoteAccess"]["lanPort"] == 9082
    finally:
        runtime.close()

    # 2. Real LanAccessListener starts listening on the active interface when lanEnabled is unset
    monkeypatch.setattr(
        "conflua.bootstrap.remote_access.active_lan_interfaces",
        lambda: [
            LanInterface("127.0.0.1", "Wi-Fi"),
            LanInterface("10.0.0.1", "VPN", is_virtual=True),
        ],
    )
    live_root = tmp_path / "live"
    live_root.mkdir()
    live_port = _free_port()
    (live_root / "preferences.json").write_text(
        json.dumps({"remoteAccess": {"lanPort": live_port}}),
        encoding="utf-8",
    )
    live_runtime = create_desktop_remote_access(
        app=FastAPI(),
        loop=None,
        user_root=live_root,
        settings=settings,
    )
    try:
        live_runtime.start()
        live_state = live_runtime.bridge.remote_access_get_state()
        assert live_state["lan"]["enabled"] is True
        assert live_state["lan"]["status"] == "listening"
        assert live_state["lan"]["selectedHost"] == "127.0.0.1"
        assert live_state["lan"]["enabledInterfaces"] == ["Wi-Fi"]
        assert live_state["lan"]["pairingUrl"] == f"http://127.0.0.1:{live_port}"
        assert live_state["lan"]["addresses"][0]["preferred"] is True
        assert live_state["lan"]["addresses"][0]["listening"] is True
        assert live_state["lan"]["addresses"][1]["preferred"] is False
        assert live_state["lan"]["addresses"][1]["listening"] is False
    finally:
        live_runtime.close()


def test_create_desktop_remote_access_enables_lan_when_gate_config_lacks_lan_enabled(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    monkeypatch.setattr(
        "conflua.bootstrap.remote_access.active_lan_interfaces",
        lambda: [
            LanInterface("192.168.1.10", "Wi-Fi"),
            LanInterface("10.0.0.1", "VPN"),
        ],
    )
    prefs_path = tmp_path / "preferences.json"
    prefs_path.write_text(
        json.dumps(
            {
                "remoteAccess": {
                    "enabled": False,
                    "gateUrl": "https://gate.example",
                    "gateways": [
                        {"id": "gw-1", "label": "Gate", "url": "https://gate.example"},
                    ],
                }
            }
        ),
        encoding="utf-8",
    )
    runtime = create_desktop_remote_access(
        app=FastAPI(),
        loop=None,
        user_root=tmp_path,
        settings=load_settings(),
    )
    try:
        state = runtime.bridge.remote_access_get_state()
        assert state["lan"]["enabled"] is True
        assert state["lan"]["selectedHost"] == "192.168.1.10"
        assert state["lan"]["addresses"][0]["preferred"] is True
        assert state["config"]["enabled"] is False
        assert state["config"]["gateUrl"] == "https://gate.example"

        persisted = json.loads(prefs_path.read_text(encoding="utf-8"))
        assert persisted["remoteAccess"]["lanEnabled"] is True
        assert persisted["remoteAccess"]["lanHost"] == ""
    finally:
        runtime.close()


def test_lan_remembers_selected_adapter_falls_back_when_offline_and_recovers(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    current_interfaces = [
        LanInterface("192.168.1.10", "Wi-Fi"),
        LanInterface("10.0.0.1", "VPN"),
    ]
    monkeypatch.setattr(
        "conflua.bootstrap.remote_access.active_lan_interfaces",
        lambda: list(current_interfaces),
    )
    settings = load_settings()
    lan_port = _free_port()

    first = create_desktop_remote_access(
        app=FastAPI(),
        loop=None,
        user_root=tmp_path,
        settings=settings,
    )
    first.service.attach_lan_listener(
        _StubLanListener(interfaces_fn=lambda: list(current_interfaces))
    )
    try:
        saved = first.bridge.remote_access_save_lan_config(
            {"host": "10.0.0.1", "port": lan_port, "enabled": True}
        )
        assert saved["lan"]["enabled"] is True
        assert saved["lan"]["status"] == "listening"
        assert saved["lan"]["selectedHost"] == "10.0.0.1"
        assert saved["lan"]["addresses"][1]["preferred"] is True
        assert saved["lan"]["pairingUrl"] == f"http://10.0.0.1:{lan_port}"
    finally:
        first.close()

    prefs_path = tmp_path / "preferences.json"
    assert json.loads(prefs_path.read_text(encoding="utf-8"))["remoteAccess"]["lanHost"] == (
        "10.0.0.1"
    )

    restarted = create_desktop_remote_access(
        app=FastAPI(),
        loop=None,
        user_root=tmp_path,
        settings=settings,
    )
    restarted.service.attach_lan_listener(
        _StubLanListener(interfaces_fn=lambda: list(current_interfaces))
    )
    try:
        restarted.start()
        restored = restarted.bridge.remote_access_get_state()
        assert restored["lan"]["enabled"] is True
        assert restored["lan"]["status"] == "listening"
        assert restored["lan"]["selectedHost"] == "10.0.0.1"
        assert restored["lan"]["addresses"][1]["preferred"] is True
        assert restored["lan"]["pairingUrl"] == f"http://10.0.0.1:{lan_port}"

        # Remembered adapter goes offline -> falls back to top priority without overwriting lanHost
        current_interfaces = [
            LanInterface("192.168.1.10", "Wi-Fi"),
            LanInterface("172.16.0.5", "Ethernet"),
        ]
        fallback = restarted.bridge.remote_access_refresh_state()
        assert fallback["lan"]["enabled"] is True
        assert fallback["lan"]["selectedHost"] == "192.168.1.10"
        assert fallback["lan"]["addresses"][0]["preferred"] is True
        assert fallback["lan"]["addresses"][1]["preferred"] is False
        assert fallback["lan"]["pairingUrl"] == f"http://192.168.1.10:{lan_port}"
        assert json.loads(prefs_path.read_text(encoding="utf-8"))["remoteAccess"]["lanHost"] == (
            "10.0.0.1"
        )

        # No active adapters at all -> selectedHost and pairingUrl are None while staying enabled
        current_interfaces = []
        empty_state = restarted.bridge.remote_access_refresh_state()
        assert empty_state["lan"]["enabled"] is True
        assert empty_state["lan"]["selectedHost"] is None
        assert empty_state["lan"]["pairingUrl"] is None
        assert json.loads(prefs_path.read_text(encoding="utf-8"))["remoteAccess"]["lanHost"] == (
            "10.0.0.1"
        )

        # Remembered adapter comes back online -> automatically re-selected
        current_interfaces = [
            LanInterface("192.168.1.10", "Wi-Fi"),
            LanInterface("10.0.0.1", "VPN"),
        ]
        recovered = restarted.bridge.remote_access_refresh_state()
        assert recovered["lan"]["enabled"] is True
        assert recovered["lan"]["selectedHost"] == "10.0.0.1"
        assert recovered["lan"]["addresses"][0]["preferred"] is False
        assert recovered["lan"]["addresses"][1]["preferred"] is True
        assert recovered["lan"]["pairingUrl"] == f"http://10.0.0.1:{lan_port}"
    finally:
        restarted.close()


def test_lan_respects_explicit_disable_and_legacy_disabled_config_across_restarts(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    monkeypatch.setattr(
        "conflua.bootstrap.remote_access.active_lan_interfaces",
        lambda: [
            LanInterface("192.168.1.10", "Wi-Fi"),
            LanInterface("10.0.0.1", "VPN"),
        ],
    )
    settings = load_settings()

    # 1. Legacy preferences.json with explicit lanEnabled=false remains disabled on restart
    legacy_root = tmp_path / "legacy"
    legacy_root.mkdir()
    legacy_prefs = legacy_root / "preferences.json"
    legacy_prefs.write_text(
        json.dumps({"remoteAccess": {"lanEnabled": False, "lanHost": ""}}),
        encoding="utf-8",
    )
    legacy_runtime = create_desktop_remote_access(
        app=FastAPI(),
        loop=None,
        user_root=legacy_root,
        settings=settings,
    )
    try:
        legacy_runtime.start()
        legacy_state = legacy_runtime.bridge.remote_access_get_state()
        assert legacy_state["lan"]["enabled"] is False
        assert legacy_state["lan"]["status"] == "disabled"
        assert legacy_state["lan"]["selectedHost"] is None
        assert legacy_state["lan"]["pairingUrl"] is None
        assert all(item["preferred"] is False for item in legacy_state["lan"]["addresses"])
        assert (
            json.loads(legacy_prefs.read_text(encoding="utf-8"))["remoteAccess"]["lanEnabled"]
            is False
        )
    finally:
        legacy_runtime.close()

    # 2. Disabling via host="" persists disabled state across restarts
    cleared_root = tmp_path / "cleared"
    cleared_root.mkdir()
    first_cleared = create_desktop_remote_access(
        app=FastAPI(),
        loop=None,
        user_root=cleared_root,
        settings=settings,
    )
    try:
        first_cleared.bridge.remote_access_save_lan_config(
            {"host": "10.0.0.1", "port": _free_port(), "enabled": True}
        )
        disabled = first_cleared.bridge.remote_access_save_lan_config({"host": ""})
        assert disabled["lan"]["enabled"] is False
        assert disabled["lan"]["selectedHost"] is None
        assert disabled["lan"]["pairingUrl"] is None
    finally:
        first_cleared.close()

    restarted_cleared = create_desktop_remote_access(
        app=FastAPI(),
        loop=None,
        user_root=cleared_root,
        settings=settings,
    )
    try:
        restarted_cleared.start()
        state = restarted_cleared.bridge.remote_access_get_state()
        assert state["lan"]["enabled"] is False
        assert state["lan"]["status"] == "disabled"
        assert state["lan"]["selectedHost"] is None
        assert state["lan"]["pairingUrl"] is None
        assert all(item["preferred"] is False for item in state["lan"]["addresses"])
    finally:
        restarted_cleared.close()

    # 3. Disabling via set_lan_enabled(False) hides selection and stays disabled across restarts
    toggled_root = tmp_path / "toggled"
    toggled_root.mkdir()
    first_toggled = create_desktop_remote_access(
        app=FastAPI(),
        loop=None,
        user_root=toggled_root,
        settings=settings,
    )
    try:
        first_toggled.bridge.remote_access_save_lan_config(
            {"host": "10.0.0.1", "port": _free_port(), "enabled": True}
        )
        toggled_off = first_toggled.bridge.remote_access_set_lan_enabled(False)
        assert toggled_off["lan"]["enabled"] is False
        assert toggled_off["lan"]["selectedHost"] is None
        assert toggled_off["lan"]["pairingUrl"] is None
        assert all(item["preferred"] is False for item in toggled_off["lan"]["addresses"])
    finally:
        first_toggled.close()

    restarted_toggled = create_desktop_remote_access(
        app=FastAPI(),
        loop=None,
        user_root=toggled_root,
        settings=settings,
    )
    try:
        restarted_toggled.start()
        state = restarted_toggled.bridge.remote_access_get_state()
        assert state["lan"]["enabled"] is False
        assert state["lan"]["status"] == "disabled"
        assert state["lan"]["selectedHost"] is None
        assert state["lan"]["pairingUrl"] is None
        assert all(item["preferred"] is False for item in state["lan"]["addresses"])
        raw_toggled = json.loads((toggled_root / "preferences.json").read_text(encoding="utf-8"))
        assert raw_toggled["remoteAccess"]["lanEnabled"] is False
        assert raw_toggled["remoteAccess"]["lanHost"] == "10.0.0.1"
    finally:
        restarted_toggled.close()


def test_per_interface_lan_bridge_snapshot_dhcp_rebind_and_partial_errors(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    current_interfaces = [
        LanInterface("192.168.1.10", "Wi-Fi", is_virtual=False),
        LanInterface("10.0.0.2", "Ethernet", is_virtual=False),
        LanInterface("172.18.0.1", "WSL", is_virtual=True),
    ]
    monkeypatch.setattr(
        "conflua.bootstrap.remote_access.active_lan_interfaces",
        lambda: list(current_interfaces),
    )
    settings = load_settings()
    lan_port = _free_port()
    runtime = create_desktop_remote_access(
        app=FastAPI(),
        loop=None,
        user_root=tmp_path,
        settings=settings,
    )
    stub = _StubLanListener(
        interfaces_fn=lambda: list(current_interfaces),
        failing_hosts={"192.168.1.10": "address already in use"},
    )
    runtime.service.attach_lan_listener(stub)
    try:
        # Invalid interfaces payload rejected
        with pytest.raises(ValueError, match="interfaces must be a list of strings"):
            runtime.bridge.remote_access_save_lan_config({"interfaces": "Wi-Fi"})

        # Enable Wi-Fi (fails bind) + Ethernet (succeeds) while leaving WSL disabled
        saved = runtime.bridge.remote_access_save_lan_config(
            {"interfaces": ["Wi-Fi", "Ethernet"], "port": lan_port}
        )
        lan = saved["lan"]
        assert lan["enabled"] is True
        assert lan["status"] == "listening"
        assert lan["enabledInterfaces"] == ["Wi-Fi", "Ethernet"]
        assert lan["selectedHost"] == "10.0.0.2"
        assert lan["pairingUrl"] == f"http://10.0.0.2:{lan_port}"
        assert lan["lastError"] == "address already in use"
        by_label = {item["label"]: item for item in lan["addresses"]}
        assert by_label["Wi-Fi"]["enabled"] is True
        assert by_label["Wi-Fi"]["listening"] is False
        assert by_label["Wi-Fi"]["error"] == "address already in use"
        assert by_label["Ethernet"]["enabled"] is True
        assert by_label["Ethernet"]["listening"] is True
        assert by_label["Ethernet"]["preferred"] is True
        assert by_label["Ethernet"]["error"] is None
        assert by_label["WSL"]["enabled"] is False
        assert by_label["WSL"]["listening"] is False
        assert by_label["WSL"]["isVirtual"] is True

        # DHCP changes Wi-Fi to a new IP (no longer failing) -> refresh reconciles and rebinds
        current_interfaces = [
            LanInterface("192.168.1.88", "Wi-Fi", is_virtual=False),
            LanInterface("10.0.0.2", "Ethernet", is_virtual=False),
        ]
        refreshed = runtime.bridge.remote_access_refresh_state()
        assert refreshed["lan"]["status"] == "listening"
        assert refreshed["lan"]["lastError"] is None
        assert refreshed["lan"]["selectedHost"] == "192.168.1.88"
        assert [a["listening"] for a in refreshed["lan"]["addresses"]] == [True, True]

        # Disabling all interfaces via [] disables LAN and persists []
        disabled = runtime.bridge.remote_access_save_lan_config({"interfaces": []})
        assert disabled["lan"]["enabled"] is False
        assert disabled["lan"]["status"] == "disabled"
        assert disabled["lan"]["enabledInterfaces"] == []
        assert disabled["lan"]["selectedHost"] is None
        assert disabled["lan"]["pairingUrl"] is None
        prefs = json.loads((tmp_path / "preferences.json").read_text(encoding="utf-8"))
        assert prefs["remoteAccess"]["lanInterfaces"] == []
    finally:
        runtime.close()


def test_desktop_bridge_multi_gateway_snapshot_toggle_and_restart_persistence(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    monkeypatch.setattr(
        "conflua.bootstrap.remote_access.active_lan_interfaces",
        lambda: [LanInterface("192.168.1.10", "Wi-Fi")],
    )
    settings = load_settings()
    first = create_desktop_remote_access(
        app=FastAPI(),
        loop=None,
        user_root=tmp_path,
        settings=settings,
    )
    try:
        initial = first.bridge.remote_access_get_state()
        device_id = initial["config"]["serverDeviceId"]
        gw1 = initial["gateways"][0]
        assert gw1["enabled"] is True
        assert gw1["pairingUrl"] == f"https://conflua.preflite.cn/remote/pair?device={device_id}"
        assert gw1["connectionStatus"] == "disabled"
        assert gw1["lastError"] is None
        assert gw1["connectedAt"] is None

        # Adding a second gateway defaults to disabled (D04)
        added = first.bridge.remote_access_add_gateway(
            {"url": "https://corp.gate.example/", "label": "Corp Gate"}
        )
        gw2 = added["gateways"][1]
        assert gw2 == {
            "id": gw2["id"],
            "label": "Corp Gate",
            "url": "https://corp.gate.example",
            "enabled": False,
            "connectionStatus": "disabled",
            "lastError": None,
            "connectedAt": None,
            "pairingUrl": None,
        }

        # Enabling gw2 via remote_access_update_gateway keeps gw1 enabled concurrently
        enabled_both = first.bridge.remote_access_update_gateway(
            {"gatewayId": gw2["id"], "enabled": True}
        )
        assert enabled_both["config"]["enabled"] is True
        assert [gw["enabled"] for gw in enabled_both["gateways"]] == [True, True]
        assert (
            enabled_both["gateways"][1]["pairingUrl"]
            == f"https://corp.gate.example/remote/pair?device={device_id}"
        )

        # Reject invalid enabled type
        with pytest.raises(ValueError, match="enabled must be a boolean"):
            first.bridge.remote_access_update_gateway({"gatewayId": gw2["id"], "enabled": "yes"})
    finally:
        first.close()

    # Restart preserves both enabled gateways without clobbering
    restarted = create_desktop_remote_access(
        app=FastAPI(),
        loop=None,
        user_root=tmp_path,
        settings=settings,
    )
    try:
        state = restarted.bridge.remote_access_get_state()
        assert state["config"]["enabled"] is True
        assert [(gw["url"], gw["enabled"]) for gw in state["gateways"]] == [
            ("https://conflua.preflite.cn", True),
            ("https://corp.gate.example", True),
        ]
    finally:
        restarted.close()


def test_desktop_remote_access_runtime_watcher_reconciles_ip_drift_and_refreshes_bridge_cache(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    current_interfaces = [
        LanInterface("192.168.10.20", "en0", False),
        LanInterface("10.10.0.9", "utun0", True),
    ]
    monkeypatch.setattr(
        "conflua.bootstrap.remote_access.active_lan_interfaces",
        lambda: list(current_interfaces),
    )
    settings = load_settings()
    runtime = create_desktop_remote_access(
        app=FastAPI(),
        loop=None,
        user_root=tmp_path,
        settings=settings,
    )
    stub_listener = _StubLanListener(interfaces_fn=lambda: list(current_interfaces))
    runtime.service.attach_lan_listener(stub_listener)
    runtime.lan_listener = stub_listener  # type: ignore[assignment]
    try:
        runtime.bridge.remote_access_save_lan_config(
            {"enabled": True, "port": _free_port(), "interfaces": ["en0", "utun0"]}
        )
        assert stub_listener.status().listening_hosts == ("192.168.10.20", "10.10.0.9")

        # Simulate virtual interface IP drift without manual UI refresh
        current_interfaces = [
            LanInterface("192.168.10.20", "en0", False),
            LanInterface("10.10.0.23", "utun0", True),
        ]
        assert runtime.lan_watcher is not None
        status = runtime.lan_watcher.poll_once()
        assert status is not None
        assert status.listening_hosts == ("192.168.10.20", "10.10.0.23")

        # Bridge cached interfaces should immediately reflect the new IP
        state = runtime.bridge.remote_access_get_state()
        hosts = {item["host"] for item in state["lan"]["addresses"]}
        assert "10.10.0.23" in hosts
        assert "10.10.0.9" not in hosts

        # Start and close lifecycle stops watcher cleanly
        runtime.lan_watcher.start()
        assert runtime.lan_watcher._thread is not None
        assert runtime.lan_watcher._thread.is_alive()
    finally:
        runtime.close()

    assert runtime.lan_watcher is not None
    assert runtime.lan_watcher._thread is None
