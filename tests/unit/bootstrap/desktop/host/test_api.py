from __future__ import annotations

import asyncio
import json
import sys
import threading
from pathlib import Path
from typing import Any
from unittest.mock import Mock

import pytest
from fastapi import FastAPI
from fastapi.testclient import TestClient
from starlette.types import Receive, Scope, Send

from conflua.application.dto.desktop import DesktopExitSessionFailure
from conflua.bootstrap.desktop.host.desktop_api import (
    DesktopShellService,
    mount_local_desktop_routes,
)
from conflua.bootstrap.desktop.host.events import (
    APP_UPDATE_EVENT_NAME,
    REMOTE_ACCESS_UPDATED_EVENT_NAME,
    DesktopUiEvent,
    SseDesktopEventBus,
    format_desktop_sse_frame,
)
from conflua.bootstrap.desktop.host.security import (
    DESKTOP_TOKEN_HEADER,
    generate_desktop_token,
)
from conflua.bootstrap.desktop.host.window_state import DesktopWindowStateStore
from conflua.bootstrap.desktop.pywebview.bridge import DesktopWindowBridge
from conflua.bootstrap.desktop.pywebview.events import (
    PyWebViewEventSink,
    format_pywebview_event_script,
)
from conflua.infrastructure.remote_access.lan_gate import LanAccessAsgiGate

_TEST_TOKEN = "test-desktop-token-123456"
_AUTH_HEADERS = {DESKTOP_TOKEN_HEADER: _TEST_TOKEN}

_ALL_DESKTOP_ROUTES: list[tuple[str, str, dict[str, Any] | None]] = [
    ("GET", "/local/desktop/shell", None),
    ("DELETE", "/local/desktop/shell/portable-migration", None),
    ("PUT", "/local/desktop/shell/close-behavior", {"behavior": "exit"}),
    ("PUT", "/local/desktop/window/geometry", {"width": 1280, "height": 800}),
    ("GET", "/local/desktop/exit/active-sessions", None),
    ("POST", "/local/desktop/exit/close-sessions", None),
    ("POST", "/local/desktop/exit/notify-offline", None),
    ("POST", "/local/desktop/shutdown", {"notifyOffline": False}),
    ("GET", "/local/desktop/update/state", None),
    ("POST", "/local/desktop/update/check", {"manual": True}),
    ("POST", "/local/desktop/update/download", None),
    ("POST", "/local/desktop/update/cancel", None),
    ("POST", "/local/desktop/update/install", None),
    ("POST", "/local/desktop/update/open-download", None),
    ("POST", "/local/desktop/workspace/explorer", {"roomId": "r1"}),
    ("POST", "/local/desktop/workspace/terminal", {"roomId": "r1", "channelId": "c1"}),
    ("POST", "/local/desktop/dialog/initial-directory", {"initialPath": ""}),
    ("GET", "/local/desktop/tray/icon?unread=0", None),
    ("GET", "/local/desktop/events", None),
]


def _make_app(
    tmp_path: Path,
    *,
    token: str = _TEST_TOKEN,
    tray_available: bool = True,
    notify_offline: Mock | None = None,
    on_shutdown: Mock | None = None,
) -> tuple[FastAPI, DesktopShellService, SseDesktopEventBus, Mock, Mock]:
    store = DesktopWindowStateStore(tmp_path)
    update_manager = Mock()
    update_manager.get_state.return_value = {"status": "idle", "latestVersion": None}
    update_manager.check_for_update.return_value = {"status": "checking", "latestVersion": None}
    update_manager.download_update.return_value = {"status": "downloading", "progress": 10}
    update_manager.cancel_download.return_value = {"status": "available"}
    update_manager.install_update.return_value = {"status": "installing"}
    update_manager.open_download_location.return_value = {"ok": True, "path": str(tmp_path)}

    workspace_actions = Mock()
    workspace_actions.open_in_explorer.return_value = {"status": "ok", "path": str(tmp_path)}
    workspace_actions.open_in_terminal.return_value = {"status": "ok", "path": str(tmp_path)}

    event_bus = SseDesktopEventBus(keepalive_seconds=0.5)
    app = FastAPI()
    service = DesktopShellService(
        app=app,
        window_state_store=store,
        update_manager=update_manager,
        workspace_actions=workspace_actions,
        language=lambda: "zh-CN",
        background_color=lambda: "#101216",
        notify_offline=notify_offline or Mock(),
        on_shutdown=on_shutdown or Mock(),
        tray_available=tray_available,
    )
    mount_local_desktop_routes(app, service, desktop_token=token, event_bus=event_bus)
    return app, service, event_bus, update_manager, workspace_actions


def test_generate_desktop_token_is_unique_and_opaque() -> None:
    first = generate_desktop_token()
    second = generate_desktop_token()
    assert len(first) >= 32
    assert first != second


@pytest.mark.parametrize(("method", "path", "payload"), _ALL_DESKTOP_ROUTES)
def test_local_desktop_routes_reject_all_four_guard_violations(
    tmp_path: Path,
    method: str,
    path: str,
    payload: dict[str, Any] | None,
) -> None:
    app, _service, event_bus, _update, _workspace = _make_app(tmp_path)

    async def remote_ingress(scope: Scope, receive: Receive, send: Send) -> None:
        await app({**scope, "conflua_remote": True}, receive, send)

    try:
        # 1. Non-loopback client even with valid token
        with TestClient(app, client=("192.168.1.50", 12345)) as lan_client:
            res = lan_client.request(method, path, json=payload, headers=_AUTH_HEADERS)
            assert res.status_code == 403

        # 2. Non-loopback Origin even with valid token
        with TestClient(app) as client:
            res = client.request(
                method,
                path,
                json=payload,
                headers={**_AUTH_HEADERS, "Origin": "https://evil.example"},
            )
            assert res.status_code == 403

        # 3. conflua_remote scope even with valid token
        with TestClient(remote_ingress) as remote_client:
            res = remote_client.request(method, path, json=payload, headers=_AUTH_HEADERS)
            assert res.status_code == 403

        # 4a. Missing token
        with TestClient(app) as client:
            res = client.request(method, path, json=payload)
            assert res.status_code == 403

        # 4b. Wrong token
        with TestClient(app) as client:
            res = client.request(
                method,
                path,
                json=payload,
                headers={DESKTOP_TOKEN_HEADER: "wrong-token"},
            )
            assert res.status_code == 403
    finally:
        event_bus.close()


def test_sse_events_rejects_query_parameter_token(tmp_path: Path) -> None:
    app, _service, event_bus, _update, _workspace = _make_app(tmp_path)
    try:
        with TestClient(app) as client:
            res = client.get(f"/local/desktop/events?token={_TEST_TOKEN}")
            assert res.status_code == 403
            res_alt = client.get(f"/local/desktop/events?desktopToken={_TEST_TOKEN}")
            assert res_alt.status_code == 403
    finally:
        event_bus.close()


@pytest.mark.parametrize(("method", "path", "payload"), _ALL_DESKTOP_ROUTES)
def test_lan_gate_blocks_all_local_desktop_routes(
    tmp_path: Path,
    method: str,
    path: str,
    payload: dict[str, Any] | None,
) -> None:
    app, _service, event_bus, _update, _workspace = _make_app(tmp_path)
    gate = LanAccessAsgiGate(app, Mock(), Mock(), Mock())
    try:
        with TestClient(gate, client=("192.168.1.50", 12345)) as client:
            res = client.request(method, path, json=payload, headers=_AUTH_HEADERS)
            assert res.status_code == 403
            assert res.json()["code"] == "local_only"
    finally:
        event_bus.close()


def test_local_desktop_routes_success_contracts(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    notify_mock = Mock()
    shutdown_done = threading.Event()
    shutdown_args: list[bool] = []

    def on_shutdown(notify_offline: bool) -> None:
        shutdown_args.append(notify_offline)
        shutdown_done.set()

    app, _service, event_bus, update_manager, workspace_actions = _make_app(
        tmp_path,
        notify_offline=notify_mock,
        on_shutdown=Mock(side_effect=on_shutdown),
    )
    app.state.runtime_router = Mock()
    app.state.runtime_router.active_managed_session_ids.return_value = ["s-1", "s-2"]
    exit_service = Mock()
    exit_service.close_active_sessions.return_value = [
        DesktopExitSessionFailure("s-1", "session_close_unknown", "unknown")
    ]
    monkeypatch.setattr(
        "conflua.bootstrap.desktop.host.desktop_api._desktop_exit_session_service",
        lambda _app: exit_service,
    )

    try:
        with TestClient(app) as client:
            # Shell info & loopback Origin allowed
            shell_res = client.get(
                "/local/desktop/shell",
                headers={**_AUTH_HEADERS, "Origin": "http://127.0.0.1:9081"},
            )
            assert shell_res.status_code == 200
            shell_data = shell_res.json()
            assert shell_data["trayAvailable"] is True
            assert shell_data["closeBehavior"] == "ask"
            assert shell_data["platform"] == sys.platform
            assert shell_data["language"] == "zh-CN"
            assert shell_data["backgroundColor"] == "#101216"
            assert shell_data["messages"]["trayOpen"] == "打开 Conflua"
            assert shell_data["messages"]["trayQuit"] == "退出 Conflua"

            # Close behavior update + invalid value
            cb_res = client.put(
                "/local/desktop/shell/close-behavior",
                json={"behavior": "minimize_to_tray"},
                headers=_AUTH_HEADERS,
            )
            assert cb_res.status_code == 200
            assert cb_res.json() == {
                "trayAvailable": True,
                "closeBehavior": "minimize_to_tray",
                "platform": sys.platform,
            }
            bad_cb = client.put(
                "/local/desktop/shell/close-behavior",
                json={"behavior": "invalid"},
                headers=_AUTH_HEADERS,
            )
            assert bad_cb.status_code == 400

            # Window geometry
            geo_res = client.put(
                "/local/desktop/window/geometry",
                json={"width": 1440, "height": 900, "x": 100, "y": 80, "maximized": False},
                headers=_AUTH_HEADERS,
            )
            assert geo_res.status_code == 200
            assert geo_res.json() == {
                "width": 1440,
                "height": 900,
                "x": 100,
                "y": 80,
                "maximized": False,
                "closeBehavior": "minimize_to_tray",
            }

            # Exit active sessions / close sessions / notify offline
            active_res = client.get("/local/desktop/exit/active-sessions", headers=_AUTH_HEADERS)
            assert active_res.status_code == 200
            assert active_res.json() == {"count": 2, "sessionIds": ["s-1", "s-2"]}

            close_res = client.post("/local/desktop/exit/close-sessions", headers=_AUTH_HEADERS)
            assert close_res.status_code == 200
            assert close_res.json() == {
                "status": "partial",
                "failures": [
                    {
                        "sessionId": "s-1",
                        "code": "session_close_unknown",
                        "status": "unknown",
                        "bindings": [],
                    }
                ],
            }

            notify_res = client.post("/local/desktop/exit/notify-offline", headers=_AUTH_HEADERS)
            assert notify_res.status_code == 200
            assert notify_res.json() == {"status": "ok"}
            notify_mock.assert_called_once_with("zh-CN")

            # Update endpoints
            assert client.get("/local/desktop/update/state", headers=_AUTH_HEADERS).json() == {
                "status": "idle",
                "latestVersion": None,
            }
            assert client.post(
                "/local/desktop/update/check", json={"manual": False}, headers=_AUTH_HEADERS
            ).json() == {"status": "checking", "latestVersion": None}
            update_manager.check_for_update.assert_called_once_with(False)
            assert (
                client.post("/local/desktop/update/check", headers=_AUTH_HEADERS).status_code == 200
            )
            assert update_manager.check_for_update.call_args_list[-1].args == (True,)
            assert client.post("/local/desktop/update/download", headers=_AUTH_HEADERS).json() == {
                "status": "downloading",
                "progress": 10,
            }
            assert client.post("/local/desktop/update/cancel", headers=_AUTH_HEADERS).json() == {
                "status": "available"
            }
            assert client.post("/local/desktop/update/install", headers=_AUTH_HEADERS).json() == {
                "status": "installing"
            }
            assert client.post(
                "/local/desktop/update/open-download", headers=_AUTH_HEADERS
            ).json() == {"ok": True, "path": str(tmp_path)}

            # Workspace actions
            exp_res = client.post(
                "/local/desktop/workspace/explorer",
                json={"roomId": "room-1"},
                headers=_AUTH_HEADERS,
            )
            assert exp_res.status_code == 200
            workspace_actions.open_in_explorer.assert_called_once_with("room-1", None)

            term_res = client.post(
                "/local/desktop/workspace/terminal",
                json={"roomId": "room-1", "channelId": "ch-2"},
                headers=_AUTH_HEADERS,
            )
            assert term_res.status_code == 200
            workspace_actions.open_in_terminal.assert_called_once_with("room-1", "ch-2")

            # Initial directory
            dir_res = client.post(
                "/local/desktop/dialog/initial-directory",
                json={"initialPath": str(tmp_path), "resolveCommand": False},
                headers=_AUTH_HEADERS,
            )
            assert dir_res.status_code == 200
            assert dir_res.json() == {"path": str(tmp_path)}

            # Tray icon PNG (normal & unread)
            normal_icon = client.get("/local/desktop/tray/icon?unread=0", headers=_AUTH_HEADERS)
            unread_icon = client.get("/local/desktop/tray/icon?unread=1", headers=_AUTH_HEADERS)
            assert normal_icon.status_code == 200
            assert normal_icon.headers["content-type"] == "image/png"
            assert normal_icon.content.startswith(b"\x89PNG\r\n\x1a\n")
            assert unread_icon.status_code == 200
            assert unread_icon.content.startswith(b"\x89PNG\r\n\x1a\n")
            assert unread_icon.content != normal_icon.content

            invalid_icon = client.get("/local/desktop/tray/icon?unread=2", headers=_AUTH_HEADERS)
            assert invalid_icon.status_code == 422

            # Shutdown (async trigger after response)
            shut_res = client.post(
                "/local/desktop/shutdown", json={"notifyOffline": True}, headers=_AUTH_HEADERS
            )
            assert shut_res.status_code == 200
            assert shut_res.json() == {"status": "stopping"}
            assert shutdown_done.wait(timeout=2.0)
            assert shutdown_args == [True]
    finally:
        event_bus.close()


def test_local_desktop_routes_return_503_when_dependencies_unavailable() -> None:
    app = FastAPI()
    event_bus = SseDesktopEventBus()
    service = DesktopShellService(app=app)
    mount_local_desktop_routes(app, service, desktop_token=_TEST_TOKEN, event_bus=event_bus)
    try:
        with TestClient(app) as client:
            assert (
                client.put(
                    "/local/desktop/shell/close-behavior",
                    json={"behavior": "exit"},
                    headers=_AUTH_HEADERS,
                ).status_code
                == 503
            )
            assert (
                client.get("/local/desktop/update/state", headers=_AUTH_HEADERS).status_code == 503
            )
            assert (
                client.post(
                    "/local/desktop/workspace/explorer",
                    json={"roomId": "r1"},
                    headers=_AUTH_HEADERS,
                ).status_code
                == 503
            )
            assert client.post("/local/desktop/shutdown", headers=_AUTH_HEADERS).status_code == 503
    finally:
        event_bus.close()


def test_sse_event_bus_streams_events_and_closes_cleanly(tmp_path: Path) -> None:
    async def run() -> list[str]:
        bus = SseDesktopEventBus(keepalive_seconds=1.0)
        chunks: list[str] = []

        async def consume() -> None:
            async for chunk in bus.subscribe():
                chunks.append(chunk)

        task = asyncio.create_task(consume())
        await asyncio.sleep(0.02)
        bus.publish(APP_UPDATE_EVENT_NAME, {"status": "available", "latestVersion": "1.2.3"})
        bus.publish(REMOTE_ACCESS_UPDATED_EVENT_NAME, {})
        await asyncio.sleep(0.02)
        bus.close()
        await asyncio.wait_for(task, timeout=2.0)
        return chunks

    chunks = asyncio.run(run())
    assert chunks[0] == ": connected\n\n"
    assert chunks[1] == format_desktop_sse_frame(
        DesktopUiEvent(APP_UPDATE_EVENT_NAME, {"status": "available", "latestVersion": "1.2.3"})
    )
    assert chunks[2] == format_desktop_sse_frame(
        DesktopUiEvent(REMOTE_ACCESS_UPDATED_EVENT_NAME, {})
    )
    assert chunks[1].startswith("event: conflua-app-update-state\ndata: ")
    assert chunks[1].endswith("\n\n")
    assert chunks[2] == "event: conflua-remote-access-updated\ndata: {}\n\n"

    # Also verify HTTP streaming response headers & body with TestClient
    app, _service, http_bus, _update, _workspace = _make_app(tmp_path)

    def publish_and_close() -> None:
        http_bus.publish(APP_UPDATE_EVENT_NAME, {"status": "up_to_date"})
        http_bus.close()

    timer = threading.Timer(0.15, publish_and_close)
    timer.start()
    try:
        with (
            TestClient(app) as client,
            client.stream("GET", "/local/desktop/events", headers=_AUTH_HEADERS) as response,
        ):
            assert response.status_code == 200
            assert response.headers["content-type"].startswith("text/event-stream")
            body = "".join(response.iter_text())
        assert ": connected\n\n" in body
        assert 'event: conflua-app-update-state\ndata: {"status":"up_to_date"}\n\n' in body
    finally:
        timer.cancel()
        http_bus.close()


def test_pywebview_event_sink_matches_legacy_scripts_verbatim() -> None:
    expected_remote = "window.__confluaRemoteAccessUpdated && window.__confluaRemoteAccessUpdated()"
    assert format_pywebview_event_script(REMOTE_ACCESS_UPDATED_EVENT_NAME, {}) == expected_remote

    snapshot = {
        "status": "available",
        "latestVersion": "0.141.0",
        "errorMessage": "发现新版本",
    }
    expected_update = (
        f"window.dispatchEvent(new CustomEvent({json.dumps(APP_UPDATE_EVENT_NAME)}, "
        f"{{detail: {json.dumps(snapshot, ensure_ascii=False)}}}))"
    )
    assert format_pywebview_event_script(APP_UPDATE_EVENT_NAME, snapshot) == expected_update

    window = Mock()
    sink = PyWebViewEventSink(window)
    sink.publish(REMOTE_ACCESS_UPDATED_EVENT_NAME, {})
    sink.publish(APP_UPDATE_EVENT_NAME, snapshot)
    assert [call.args[0] for call in window.evaluate_js.call_args_list] == [
        expected_remote,
        expected_update,
    ]


def test_desktop_window_bridge_delegates_to_shell_service() -> None:
    shell_service = Mock()
    shell_service.get_shell_state.return_value = {"trayAvailable": False, "closeBehavior": "ask"}
    shell_service.set_close_behavior.return_value = {
        "trayAvailable": False,
        "closeBehavior": "exit",
    }
    shell_service.update_state.return_value = {"status": "idle"}
    shell_service.update_check.return_value = {"status": "checking"}
    shell_service.open_workspace_in_explorer.return_value = {"status": "ok"}
    shell_service.open_workspace_in_terminal.return_value = {"status": "ok"}

    bridge = DesktopWindowBridge(Mock(), Mock(), shell_service=shell_service)
    assert bridge.desktop_shell_get_state() == {"trayAvailable": False, "closeBehavior": "ask"}
    assert bridge.desktop_shell_set_close_behavior("exit") == {
        "trayAvailable": False,
        "closeBehavior": "exit",
    }
    assert bridge.app_update_get_state() == {"status": "idle"}
    assert bridge.app_update_check(False) == {"status": "checking"}
    shell_service.update_check.assert_called_once_with(False)
    assert bridge.open_workspace_in_explorer("r1") == {"status": "ok"}
    assert bridge.open_workspace_in_terminal("r1", "c1") == {"status": "ok"}


def test_desktop_api_rejects_multiple_origin_headers_with_non_loopback() -> None:
    from fastapi import HTTPException
    from starlette.requests import Request

    from conflua.bootstrap.desktop.host.security import verify_desktop_api_request

    scope: Scope = {
        "type": "http",
        "method": "GET",
        "path": "/local/desktop/shell",
        "client": ("127.0.0.1", 12345),
        "headers": [
            (b"origin", b"http://127.0.0.1:9080"),
            (b"origin", b"https://evil.example"),
            (DESKTOP_TOKEN_HEADER.lower().encode("ascii"), _TEST_TOKEN.encode("ascii")),
        ],
    }
    with pytest.raises(HTTPException) as exc_info:
        verify_desktop_api_request(Request(scope), expected_token=_TEST_TOKEN)
    assert exc_info.value.status_code == 403


def test_local_desktop_updater_mode_tauri_returns_shell_managed_snapshot(tmp_path: Path) -> None:
    event_bus = SseDesktopEventBus(keepalive_seconds=0.5)
    update_manager = Mock()
    app = FastAPI()
    service = DesktopShellService(
        app=app,
        window_state_store=DesktopWindowStateStore(tmp_path),
        update_manager=update_manager,
        updater_mode="tauri",
        user_root=tmp_path,
    )
    mount_local_desktop_routes(app, service, desktop_token=_TEST_TOKEN, event_bus=event_bus)
    try:
        with TestClient(app) as client:
            for method, path, body in (
                ("GET", "/local/desktop/update/state", None),
                ("POST", "/local/desktop/update/check", {"manual": True}),
                ("POST", "/local/desktop/update/download", None),
                ("POST", "/local/desktop/update/cancel", None),
                ("POST", "/local/desktop/update/install", None),
                ("POST", "/local/desktop/update/open-download", None),
            ):
                res = client.request(method, path, json=body, headers=_AUTH_HEADERS)
                assert res.status_code == 200
                payload = res.json()
                assert payload["status"] == "idle"
                assert payload["managedByShell"] is True
                assert payload["canApplyInPlace"] is False
                assert payload["platform"] == "desktop"
    finally:
        event_bus.close()

    update_manager.get_state.assert_not_called()
    update_manager.check_for_update.assert_not_called()
    update_manager.download_update.assert_not_called()
    update_manager.cancel_download.assert_not_called()
    update_manager.install_update.assert_not_called()
    update_manager.open_download_location.assert_not_called()


def test_local_desktop_shell_returns_and_dismisses_portable_migration_hint(tmp_path: Path) -> None:
    from conflua.bootstrap.desktop.host.update import (
        PORTABLE_MIGRATION_FILENAME,
        write_portable_migration_marker,
    )

    user_root = tmp_path / "user"
    portable_dir = tmp_path / "portable-conflua"
    installed_dir = tmp_path / "installed-conflua"
    portable_dir.mkdir(parents=True)
    installed_dir.mkdir(parents=True)
    write_portable_migration_marker(
        user_root,
        portable_install_dir=portable_dir,
        target_version="0.230.0",
        created_at="2026-12-23T08:30:00Z",
    )

    # Running from the SAME portable directory suppresses the hint
    same_bus = SseDesktopEventBus(keepalive_seconds=0.5)
    same_app = FastAPI()
    same_service = DesktopShellService(
        app=same_app,
        window_state_store=DesktopWindowStateStore(user_root),
        user_root=user_root,
        current_install_dir=portable_dir,
        tray_available=True,
    )
    mount_local_desktop_routes(
        same_app, same_service, desktop_token=_TEST_TOKEN, event_bus=same_bus
    )
    try:
        with TestClient(same_app) as client:
            res = client.get("/local/desktop/shell", headers=_AUTH_HEADERS)
            assert res.status_code == 200
            assert "portableMigration" not in res.json()
    finally:
        same_bus.close()

    # Running from a different (NSIS installed) directory exposes portableMigration & dismiss
    new_bus = SseDesktopEventBus(keepalive_seconds=0.5)
    new_app = FastAPI()
    new_service = DesktopShellService(
        app=new_app,
        window_state_store=DesktopWindowStateStore(user_root),
        user_root=user_root,
        current_install_dir=installed_dir,
        tray_available=True,
    )
    mount_local_desktop_routes(new_app, new_service, desktop_token=_TEST_TOKEN, event_bus=new_bus)
    try:
        with TestClient(new_app) as client:
            res = client.get("/local/desktop/shell", headers=_AUTH_HEADERS)
            assert res.status_code == 200
            data = res.json()
            assert data["trayAvailable"] is True
            assert data["portableMigration"] == {
                "portableInstallDir": str(portable_dir.resolve()),
                "targetVersion": "0.230.0",
                "createdAt": "2026-12-23T08:30:00Z",
                "exists": True,
            }

            dismiss = client.delete(
                "/local/desktop/shell/portable-migration", headers=_AUTH_HEADERS
            )
            assert dismiss.status_code == 200
            assert dismiss.json() == {"dismissed": True, "removed": True}
            assert not (user_root / PORTABLE_MIGRATION_FILENAME).exists()
            assert portable_dir.is_dir()

            after = client.get("/local/desktop/shell", headers=_AUTH_HEADERS)
            assert after.status_code == 200
            assert "portableMigration" not in after.json()
    finally:
        new_bus.close()
