import asyncio
import json
import socket
from collections.abc import MutableMapping
from contextlib import closing
from datetime import UTC, datetime, timedelta
from http.client import HTTPConnection
from pathlib import Path
from typing import Any
from unittest.mock import Mock

from fastapi import FastAPI
from fastapi.testclient import TestClient
from pydantic import SecretStr
from pytest import MonkeyPatch

from conflua.application.dto.remote_access import INSTANCE_ID_PATTERN, PendingPairing
from conflua.bootstrap.config import load_settings
from conflua.bootstrap.desktop import (
    DesktopExitBridge,
    DesktopPathBridge,
    DesktopWindowBridge,
    LocalApiServer,
)
from conflua.bootstrap.http import build_app
from conflua.bootstrap.preferences import create_preferences_service
from conflua.bootstrap.remote_access import create_desktop_remote_access
from conflua.bootstrap.settings import DatabaseSettings, Settings
from conflua.bootstrap.storage import open_database
from conflua.infrastructure.remote_access.asgi_dispatch import build_http_scope
from conflua.infrastructure.remote_access.lan_network import LanInterface


def test_remote_access_settings_map_to_app_config(monkeypatch: MonkeyPatch) -> None:
    monkeypatch.delenv("CONFLUA_PROFILE", raising=False)
    monkeypatch.delenv("CONFLUA_REMOTE_ACCESS__VISIBLE", raising=False)
    load_settings.cache_clear()
    default_settings = load_settings()
    assert default_settings.remote_access.visible is False
    assert default_settings.to_app_config().remote_access.visible is False

    monkeypatch.setenv("CONFLUA_REMOTE_ACCESS__VISIBLE", "true")
    monkeypatch.setenv("CONFLUA_REMOTE_ACCESS__ENABLED", "true")
    monkeypatch.setenv("CONFLUA_REMOTE_ACCESS__GATE_URL", "https://gate.example/")
    monkeypatch.setenv("CONFLUA_REMOTE_ACCESS__INSTANCE_ID", "pc-home-01")
    monkeypatch.setenv("CONFLUA_REMOTE_ACCESS__INSTANCE_SECRET", "sec_env_secret")
    monkeypatch.setenv("CONFLUA_REMOTE_ACCESS__HEARTBEAT_INTERVAL_SECONDS", "15")
    load_settings.cache_clear()

    settings = load_settings()
    config = settings.to_app_config()

    assert settings.remote_access.visible is True
    assert settings.remote_access.enabled is True
    assert settings.remote_access.gate_url == "https://gate.example"
    assert settings.remote_access.instance_id == "pc-home-01"
    assert config.remote_access.visible is True
    assert config.remote_access.enabled is True
    assert config.remote_access.gate_url == "https://gate.example"
    assert config.remote_access.instance_id == "pc-home-01"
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
        auto_instance_id = initial["config"]["instanceId"]
        assert INSTANCE_ID_PATTERN.fullmatch(auto_instance_id) is not None
        assert "-" in auto_instance_id
        assert len(auto_instance_id.rsplit("-", 1)[1]) == 8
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

        edited = bridge.remote_access_save_lan_config({"host": "10.0.0.1", "port": 9083})
        assert edited["lan"]["selectedHost"] == "10.0.0.1"
        assert edited["lan"]["addresses"][1]["preferred"] is True
        assert edited["lan"]["addresses"][1]["url"] == "http://10.0.0.1:9083"
        cleared_host = bridge.remote_access_save_lan_config({"host": ""})
        assert cleared_host["lan"]["enabled"] is False
        assert cleared_host["lan"]["selectedHost"] is None
        assert bridge.remote_access_set_lan_enabled(False)["lan"]["port"] == 9083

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
        remote_user_root=tmp_path,
    )
    server.set_on_loop_shutdown(on_shutdown)

    with server:
        assert server.url.startswith("http://127.0.0.1:")
        assert isinstance(server.loop, asyncio.AbstractEventLoop)
        assert server.loop.is_running()
        captured_loop = server.loop
        with closing(
            HTTPConnection("127.0.0.1", int(server.url.rsplit(":", 1)[1]), timeout=2)
        ) as connection:
            connection.request("GET", "/local/remote-peers")
            response = connection.getresponse()
            assert response.status == 200 and json.loads(response.read()) == {"targets": []}

    assert shutdown_called is True
    assert shutdown_loop is captured_loop


def test_local_remote_access_http_visibility_and_tunnel_isolation(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    monkeypatch.delenv("CONFLUA_PROFILE", raising=False)
    monkeypatch.delenv("CONFLUA_REMOTE_ACCESS__VISIBLE", raising=False)
    load_settings.cache_clear()
    base = load_settings()
    db_file = tmp_path / "app.db"
    db = open_database(DatabaseSettings(url=SecretStr(f"sqlite+pysqlite:///{db_file.as_posix()}")))
    try:
        hidden_app = build_app(
            settings=base,
            static_directory=tmp_path,
            database=db,
            session_driver=Mock(),
            queue_driver=Mock(),
            capability_driver=Mock(),
            preferences_service=create_preferences_service(base, user_root=tmp_path / "hidden"),
            enable_local_remote_access=True,
            remote_user_root=tmp_path / "hidden",
        )
        with TestClient(hidden_app) as client:
            app_resp = client.get("/api/app")
            assert app_resp.status_code == 200
            assert app_resp.json()["remoteAccessVisible"] is False
            assert client.get("/local/remote-access/state").status_code == 404
            assert client.get("/local/remote-peers").json() == {"targets": []}

        visible_settings = base.model_copy(
            update={"remote_access": base.remote_access.model_copy(update={"visible": True})}
        )
        visible_root = tmp_path / "visible"
        visible_app = build_app(
            settings=visible_settings,
            static_directory=tmp_path,
            database=db,
            session_driver=Mock(),
            queue_driver=Mock(),
            capability_driver=Mock(),
            preferences_service=create_preferences_service(
                visible_settings, user_root=visible_root
            ),
            enable_local_remote_access=True,
            remote_user_root=visible_root,
        )
        with TestClient(visible_app) as client:
            with socket.socket() as free_socket:
                free_socket.bind(("127.0.0.1", 0))
                lan_port = free_socket.getsockname()[1]
            enabled = client.put(
                "/local/remote-access/lan/config", json={"port": lan_port, "enabled": True}
            )
            assert enabled.json()["lan"]["status"] == "listening"
            assert enabled.json()["config"]["gateUrl"] == ""
            with closing(HTTPConnection("127.0.0.1", lan_port, timeout=2)) as connection:
                connection.request("GET", "/")
                redirect_response = connection.getresponse()
                assert redirect_response.status == 307
                assert redirect_response.getheader("Location") == "/static/"
                redirect_response.read()
                connection.request("GET", "/local/remote-access/state")
                denied = connection.getresponse()
                assert denied.status == 403
                denied.read()
                connection.request("GET", "/local/remote-peers")
                assert connection.getresponse().status == 403
            assert client.get("/local/remote-access/state").json()["lan"]["port"] == lan_port
            disabled = client.post("/local/remote-access/lan/enabled", json={"enabled": False})
            assert disabled.json()["lan"]["status"] == "disabled"
            redirect = client.get("/", follow_redirects=False)
            assert redirect.status_code == 307 and redirect.headers["location"] == "/static/"
            assert (
                client.put("/local/remote-access/lan/config", json={"port": 1023}).status_code
                == 422
            )
            assert (
                client.put("/local/remote-access/lan/config", json={"port": 65536}).status_code
                == 422
            )
            lan = client.put("/local/remote-access/lan/config", json={"port": 1024})
            assert lan.status_code == 200 and lan.json()["lan"]["port"] == 1024
            assert (
                client.post("/local/remote-access/lan/enabled", json={"enabled": False}).status_code
                == 200
            )
            assert (
                client.post(
                    "/local/remote-access/lan/enabled",
                    json={"enabled": True},
                    headers={"Origin": "https://example.org"},
                ).status_code
                == 403
            )
            assert client.get("/api/app").json()["remoteAccessVisible"] is True
            state_resp = client.get("/local/remote-access/state")
            assert state_resp.status_code == 200
            assert (
                INSTANCE_ID_PATTERN.fullmatch(state_resp.json()["config"]["instanceId"]) is not None
            )

            # Cross-origin write is rejected
            bad_origin = client.put(
                "/local/remote-access/config",
                json={"gateUrl": "https://gate.example"},
                headers={"Origin": "https://evil.example"},
            )
            assert bad_origin.status_code == 403

            # Loopback write succeeds
            saved = client.put(
                "/local/remote-access/config",
                json={"gateUrl": "http://127.0.0.1:9099", "enabled": False},
                headers={"Origin": "http://localhost:9080"},
            )
            assert saved.status_code == 200
            assert saved.json()["config"]["gateUrl"] == "http://127.0.0.1:9099"

        # Requests dispatched through the remote tunnel ASGI scope are isolated
        async def _call_asgi(path: str) -> tuple[int, bytes]:
            scope = build_http_scope(method="GET", path=path, query="", headers=[])
            status_code = 0
            chunks: list[bytes] = []

            async def receive() -> MutableMapping[str, Any]:
                return {"type": "http.request", "body": b"", "more_body": False}

            async def send(message: MutableMapping[str, Any]) -> None:
                nonlocal status_code
                if message["type"] == "http.response.start":
                    status_code = int(message["status"])
                elif message["type"] == "http.response.body":
                    chunks.append(bytes(message.get("body") or b""))

            await visible_app(scope, receive, send)
            return status_code, b"".join(chunks)

        remote_app_status, remote_app_body = asyncio.run(_call_asgi("/api/app"))
        assert remote_app_status == 200
        assert json.loads(remote_app_body)["remoteAccessVisible"] is False

        remote_admin_status, _ = asyncio.run(_call_asgi("/local/remote-access/state"))
        assert remote_admin_status == 403

        # Desktop-embedded FastAPI app (enable_local_remote_access=False) does not mount HTTP admin
        embedded_app = build_app(
            settings=visible_settings,
            static_directory=tmp_path,
            database=db,
            session_driver=Mock(),
            queue_driver=Mock(),
            capability_driver=Mock(),
            preferences_service=create_preferences_service(
                visible_settings, user_root=tmp_path / "embedded"
            ),
            enable_local_remote_access=False,
        )
        with TestClient(embedded_app) as client:
            assert client.get("/api/app").json()["remoteAccessVisible"] is False
            assert client.get("/local/remote-access/state").status_code == 404

        # Dev profile webapi stores remote_access.db inside data.directory instead of ~/.conflua
        dev_data = tmp_path / "dev-data"
        dev_settings = visible_settings.model_copy(
            update={
                "profile": "dev",
                "data": visible_settings.data.model_copy(update={"directory": dev_data}),
            }
        )
        dev_app = build_app(
            settings=dev_settings,
            static_directory=tmp_path,
            database=db,
            session_driver=Mock(),
            queue_driver=Mock(),
            capability_driver=Mock(),
            enable_local_remote_access=True,
        )
        with TestClient(dev_app) as client:
            assert client.get("/api/app").json()["remoteAccessVisible"] is True
            assert client.get("/local/remote-access/state").status_code == 200
            assert (dev_data / "remote_access.db").is_file()
    finally:
        db.close()
