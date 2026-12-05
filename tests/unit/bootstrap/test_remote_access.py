import asyncio
import json
from datetime import UTC, datetime, timedelta
from pathlib import Path
from unittest.mock import Mock

from fastapi import FastAPI
from pytest import MonkeyPatch

from conflua.application.dto.remote_access import PendingPairing
from conflua.bootstrap.config import load_settings
from conflua.bootstrap.desktop import (
    DesktopExitBridge,
    DesktopPathBridge,
    DesktopWindowBridge,
    LocalApiServer,
)
from conflua.bootstrap.preferences import create_preferences_service
from conflua.bootstrap.remote_access import create_desktop_remote_access
from conflua.bootstrap.settings import Settings


def test_remote_access_settings_map_to_app_config(monkeypatch: MonkeyPatch) -> None:
    monkeypatch.setenv("CONFLUA_REMOTE_ACCESS__ENABLED", "true")
    monkeypatch.setenv("CONFLUA_REMOTE_ACCESS__GATE_URL", "https://gate.example/")
    monkeypatch.setenv("CONFLUA_REMOTE_ACCESS__INSTANCE_ID", "pc-home-01")
    monkeypatch.setenv("CONFLUA_REMOTE_ACCESS__INSTANCE_SECRET", "sec_env_secret")
    monkeypatch.setenv("CONFLUA_REMOTE_ACCESS__HEARTBEAT_INTERVAL_SECONDS", "15")
    load_settings.cache_clear()

    settings = load_settings()
    config = settings.to_app_config()

    assert settings.remote_access.enabled is True
    assert settings.remote_access.gate_url == "https://gate.example"
    assert settings.remote_access.instance_id == "pc-home-01"
    assert config.remote_access.enabled is True
    assert config.remote_access.gate_url == "https://gate.example"
    assert config.remote_access.instance_id == "pc-home-01"
    assert config.remote_access.heartbeat_interval_seconds == 15
    assert "sec_env_secret" not in repr(settings.remote_access)
    assert "sec_env_secret" not in repr(config)


def test_desktop_window_bridge_remote_access_contract_and_notifications(tmp_path: Path) -> None:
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
        auto_instance_id = initial["config"]["instanceId"]
        assert auto_instance_id.startswith("pc-")
        assert initial == {
            "config": {
                "enabled": False,
                "gateUrl": "",
                "instanceId": auto_instance_id,
                "hasInstanceSecret": True,
                "pairingUrl": None,
            },
            "connectionStatus": "disabled",
            "lastError": None,
            "connectedAt": None,
            "pendingPairings": [],
            "grants": [],
        }

        # Auto-generated identity is saved in preferences.json and hidden from public preferences
        prefs_file = tmp_path / "preferences.json"
        raw_prefs = json.loads(prefs_file.read_text(encoding="utf-8"))
        assert raw_prefs["remoteAccess"]["instanceId"] == auto_instance_id
        auto_secret = raw_prefs["remoteAccess"]["instanceSecret"]
        assert len(auto_secret) >= 32
        assert auto_secret not in str(initial)

        prefs_service = create_preferences_service(settings, user_root=tmp_path)
        public_prefs = prefs_service.get().model_dump(by_alias=True)
        assert "remoteAccess" not in public_prefs
        assert auto_secret not in str(public_prefs)

        # Updating regular preferences preserves remoteAccess in preferences.json
        prefs_service.update(theme="dark")
        after_theme = json.loads(prefs_file.read_text(encoding="utf-8"))
        assert after_theme["theme"] == "dark"
        assert after_theme["remoteAccess"]["instanceId"] == auto_instance_id
        assert after_theme["remoteAccess"]["instanceSecret"] == auto_secret

        # Saving only gateUrl automatically enables remote access with the auto-generated identity
        url_only = bridge.remote_access_save_config({"gateUrl": "http://192.168.1.5:8443"})
        assert url_only["config"] == {
            "enabled": True,
            "gateUrl": "http://192.168.1.5:8443",
            "instanceId": auto_instance_id,
            "hasInstanceSecret": True,
            "pairingUrl": f"http://192.168.1.5:8443/remote/pair?instance={auto_instance_id}",
        }

        # Clearing gateUrl disables remote access
        cleared = bridge.remote_access_save_config({"gateUrl": ""})
        assert cleared["config"]["enabled"] is False
        assert cleared["config"]["gateUrl"] == ""
        assert cleared["config"]["pairingUrl"] is None

        saved = bridge.remote_access_save_config(
            {
                "gateUrl": "https://gate.example/",
                "instanceId": "pc-home-01",
                "instanceSecret": "sec_secret_never_exposed",
                "enabled": True,
            }
        )
        assert saved["config"] == {
            "enabled": True,
            "gateUrl": "https://gate.example",
            "instanceId": "pc-home-01",
            "hasInstanceSecret": True,
            "pairingUrl": "https://gate.example/remote/pair?instance=pc-home-01",
        }
        assert "sec_secret_never_exposed" not in str(saved)

        # Saving same instanceId with empty secret retains existing secret
        resaved = bridge.remote_access_save_config(
            {
                "gateUrl": "http://127.0.0.1:9090",
                "instanceId": "pc-home-01",
                "instanceSecret": "",
            }
        )
        assert resaved["config"]["hasInstanceSecret"] is True
        assert (
            resaved["config"]["pairingUrl"]
            == "http://127.0.0.1:9090/remote/pair?instance=pc-home-01"
        )

        now = datetime.now(UTC)
        runtime.service.register_pair_request(
            PendingPairing(
                request_id="pair_1",
                instance_id="pc-home-01",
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
                instance_id="pc-home-01",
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

        after_approve = bridge.remote_access_approve_pairing("pair_1")
        assert [item["requestId"] for item in after_approve["pendingPairings"]] == ["pair_2"]
        assert len(after_approve["grants"]) == 1
        grant_id = after_approve["grants"][0]["grantId"]
        assert after_approve["grants"][0]["status"] == "active"

        after_reject = bridge.remote_access_reject_pairing("pair_2")
        assert after_reject["pendingPairings"] == []

        after_revoke = bridge.remote_access_revoke_grant(grant_id)
        assert after_revoke["grants"][0]["status"] == "revoked"
        assert after_revoke["grants"][0]["revokedAt"] is not None

        after_disable = bridge.remote_access_set_enabled(False)
        assert after_disable["config"]["enabled"] is False
        assert after_disable["connectionStatus"] == "disabled"
    finally:
        runtime.close()


def test_local_api_server_captures_real_uvicorn_loop_and_runs_shutdown_hook(
    tmp_path: Path,
) -> None:
    settings = load_settings().model_copy(
        update={
            "server": load_settings().server.model_copy(update={"port": 0}),
        }
    )
    shutdown_called = False
    shutdown_loop: asyncio.AbstractEventLoop | None = None

    async def on_shutdown() -> None:
        nonlocal shutdown_called, shutdown_loop
        shutdown_called = True
        shutdown_loop = asyncio.get_running_loop()

    server = LocalApiServer(
        settings,
        tmp_path,
        app_factory=lambda **_kwargs: FastAPI(),
    )
    server.set_on_loop_shutdown(on_shutdown)

    with server:
        assert server.url.startswith("http://127.0.0.1:")
        assert isinstance(server.loop, asyncio.AbstractEventLoop)
        assert server.loop.is_running()
        captured_loop = server.loop

    assert shutdown_called is True
    assert shutdown_loop is captured_loop
