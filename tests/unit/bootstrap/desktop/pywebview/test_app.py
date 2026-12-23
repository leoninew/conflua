import ctypes
import errno
import io
import shutil
import sys
from datetime import UTC, datetime
from importlib import import_module
from pathlib import Path
from threading import Event, Lock, Thread
from types import SimpleNamespace
from typing import Any
from unittest.mock import MagicMock, Mock

import pytest
from fastapi import FastAPI
from fastapi.testclient import TestClient
from pytest import MonkeyPatch

from conflua.application.dto.desktop import DesktopExitSessionFailure, PublishedExitNotification
from conflua.bootstrap.config import load_settings
from conflua.bootstrap.desktop.host import dialog_paths, exit_flow, startup
from conflua.bootstrap.desktop.host.runtime import (
    ACTIVATION_TOKEN_HEADER,
    DesktopInstanceAlreadyRunningError,
)
from conflua.bootstrap.desktop.host.server import LocalApiServer, mount_desktop_activation_route
from conflua.bootstrap.desktop.host.window_state import DesktopWindowState, DesktopWindowStateStore
from conflua.bootstrap.desktop.pywebview import app as desktop
from conflua.bootstrap.desktop.pywebview import launch
from conflua.bootstrap.desktop.pywebview.bridge import DesktopPathBridge, DesktopWindowBridge
from conflua.bootstrap.desktop.pywebview.window import (
    _enable_windows_context_menu,
    activate_desktop_window,
)
from conflua.bootstrap.settings import Settings


def create_test_app(*, settings: Settings, static_directory: Path) -> FastAPI:
    return FastAPI()


@pytest.mark.parametrize("frozen", [False, True])
def test_desktop_starts_plugin_sync_in_dev_and_frozen_modes(
    frozen: bool, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    (tmp_path / "index.html").touch()
    base_settings = load_settings()
    settings = base_settings.model_copy(
        update={
            "static": base_settings.static.model_copy(update={"directory": tmp_path}),
            "remote_access": base_settings.remote_access.model_copy(update={"enabled": False}),
        }
    )
    preferences = Mock()
    start_sync = Mock()
    hydrate_env = Mock()
    api_server = MagicMock()
    api_server.return_value.__enter__.return_value.url = "http://127.0.0.1:9081"
    monkeypatch.setattr(sys, "frozen", frozen, raising=False)
    monkeypatch.setattr(desktop, "configure_logging", Mock())
    monkeypatch.setattr(desktop, "hydrate_macos_shell_environment", hydrate_env)
    monkeypatch.setattr(desktop, "create_preferences_service", Mock(return_value=preferences))
    monkeypatch.setattr(desktop, "LocalApiServer", api_server)
    monkeypatch.setattr(desktop, "start_plugin_sync", start_sync)

    desktop.run_desktop(
        settings=settings, resources=tmp_path, user_root=tmp_path, webview_api=MagicMock()
    )

    assert not (tmp_path / "runtime.json").exists()

    if frozen and sys.platform == "darwin":
        hydrate_env.assert_called_once_with()
    else:
        hydrate_env.assert_not_called()
    start_sync.assert_called_once_with(
        preferences,
        tmp_path.resolve(),
        tmp_path.resolve(),
        host_timeout=45.0,
        command_timeout=8.0,
    )


def test_local_api_server_prebinds_before_building_and_stops(monkeypatch: MonkeyPatch) -> None:
    listener = Mock()
    listener.getsockname.return_value = ("127.0.0.1", 19080)
    uvicorn_server = Mock(started=True)
    thread = Mock()
    monkeypatch.setattr("conflua.bootstrap.desktop.host.server.socket.socket", lambda *_: listener)
    monkeypatch.setattr(
        "conflua.bootstrap.desktop.host.server.uvicorn.Server", lambda _: uvicorn_server
    )
    monkeypatch.setattr(
        "conflua.bootstrap.desktop.host.server.threading.Thread", lambda **_: thread
    )
    settings = load_settings()

    def app_factory(**kwargs: object) -> FastAPI:
        listener.bind.assert_called_once_with(("127.0.0.1", 0))
        return FastAPI()

    server = LocalApiServer(
        settings.model_copy(update={"server": settings.server.model_copy(update={"port": 0})}),
        Path("static"),
        app_factory=app_factory,
    )

    with server:
        assert server.url == "http://127.0.0.1:19080"
        thread.start.assert_called_once()

    assert uvicorn_server.should_exit is True
    thread.join.assert_called_once_with()
    listener.close.assert_called_once()


def test_local_api_server_reports_port_conflict(monkeypatch: MonkeyPatch) -> None:
    listener = Mock()
    listener.bind.side_effect = OSError("address in use")
    monkeypatch.setattr("conflua.bootstrap.desktop.host.server.socket.socket", lambda *_: listener)
    settings = load_settings().model_copy(
        update={"server": load_settings().server.model_copy(update={"port": 0})}
    )
    conflicting = LocalApiServer(
        settings,
        Path("static"),
        app_factory=create_test_app,
    )
    with pytest.raises(RuntimeError, match="address in use"):
        conflicting.start()
    listener.close.assert_called_once()


def test_local_api_server_releases_listener_when_app_creation_fails(
    monkeypatch: MonkeyPatch,
) -> None:
    listener = Mock()
    listener.getsockname.return_value = ("127.0.0.1", 19080)
    monkeypatch.setattr("conflua.bootstrap.desktop.host.server.socket.socket", lambda *_: listener)
    settings = load_settings().model_copy(
        update={"server": load_settings().server.model_copy(update={"port": 0})}
    )

    def fail_app(**_kwargs: object) -> FastAPI:
        raise RuntimeError("invalid app configuration")

    server = LocalApiServer(settings, Path("static"), app_factory=fail_app)
    with pytest.raises(RuntimeError, match="invalid app configuration"):
        server.start()

    listener.close.assert_called_once()


@pytest.mark.parametrize("scenario", ["claimed", "unclaimed", "empty", "read-error", "stopped"])
def test_exit_notifications_bound_wait_without_waiting_for_receipts(
    monkeypatch: MonkeyPatch, scenario: str
) -> None:
    notification = Mock(id="offline-message")
    published_item = PublishedExitNotification("room-one", "channel-api", notification)
    notifications = Mock()
    notifications.publish.return_value = [] if scenario == "empty" else [published_item]
    queries = Mock()
    queries.for_channel.return_value = queries
    if scenario == "read-error":
        queries.message.side_effect = RuntimeError("database read failed")
    else:
        queries.message.side_effect = [
            Mock(deliveries=[Mock(status="pending")]),
            Mock(deliveries=[Mock(status="submitting")]),
        ]
    sleep = Mock()
    logger = Mock()
    monkeypatch.setattr(exit_flow, "DesktopExitNotificationService", lambda *_: notifications)
    monkeypatch.setattr(exit_flow, "DesktopExitNotificationReader", lambda _: Mock())
    monkeypatch.setattr(exit_flow, "MessageService", lambda _: Mock())
    monkeypatch.setattr(exit_flow, "RoomReader", lambda _: queries)
    monkeypatch.setattr(exit_flow, "create_repository_scope", lambda _: Mock())
    monkeypatch.setattr("conflua.bootstrap.desktop.host.exit_flow.time.sleep", sleep)
    monkeypatch.setattr(
        "conflua.bootstrap.desktop.host.exit_flow.time.monotonic",
        Mock(side_effect=[0, 6 if scenario == "unclaimed" else 0.1]),
    )
    monkeypatch.setattr(exit_flow, "logger", logger)
    started_at = datetime(2026, 11, 12, tzinfo=UTC)

    exit_flow._publish_exit_notifications(
        Mock(),
        started_at,
        "run-one",
        "offline",
        stop_requested=(lambda: True) if scenario == "stopped" else None,
    )

    notifications.publish.assert_called_once_with(
        started_at=started_at, run_id="run-one", content="offline"
    )
    if scenario != "empty":
        queries.for_channel.assert_called_with("channel-api")
    assert queries.message.call_count == (
        0 if scenario == "empty" else 2 if scenario == "claimed" else 1
    )
    assert sleep.call_count == (1 if scenario == "claimed" else 0)
    assert logger.warning.call_count == (1 if scenario in ("unclaimed", "stopped") else 0)
    assert logger.exception.call_count == (1 if scenario == "read-error" else 0)
    if scenario in ("unclaimed", "stopped"):
        notifications.discard_pending.assert_called_once_with([published_item])
    else:
        notifications.discard_pending.assert_not_called()


def test_desktop_modules_do_not_import_pywebview_until_startup() -> None:
    import_module("conflua.desktop")
    import_module("conflua.server")

    assert "webview" not in sys.modules


def test_desktop_language_falls_back_to_config(monkeypatch: MonkeyPatch) -> None:
    settings = load_settings().model_copy(
        update={"preferences": load_settings().preferences.model_copy(update={"language": "zh-CN"})}
    )
    preferences = Mock()
    preferences.get.side_effect = OSError("unreadable")
    assert startup._desktop_language(preferences, settings) == "zh-CN"


def test_local_api_server_falls_back_when_preferred_port_is_in_use_and_passes_actual_port(
    monkeypatch: MonkeyPatch,
) -> None:
    first_listener = Mock()
    first_listener.bind.side_effect = OSError(errno.EADDRINUSE, "in use")
    second_listener = Mock()
    second_listener.getsockname.return_value = ("127.0.0.1", 9082)
    listeners = iter([first_listener, second_listener])
    uvicorn_server = Mock(started=True)
    thread = Mock()
    monkeypatch.setattr(
        "conflua.bootstrap.desktop.host.server.socket.socket", lambda *_: next(listeners)
    )
    monkeypatch.setattr(
        "conflua.bootstrap.desktop.host.server.uvicorn.Server", lambda _: uvicorn_server
    )
    monkeypatch.setattr(
        "conflua.bootstrap.desktop.host.server.threading.Thread", lambda **_: thread
    )
    seen_ports: list[int] = []

    def app_factory(*, settings: Settings, static_directory: Path, **_kwargs: object) -> FastAPI:
        seen_ports.append(settings.server.port)
        return FastAPI()

    settings = load_settings().model_copy(
        update={"server": load_settings().server.model_copy(update={"port": 9081})}
    )
    server = LocalApiServer(settings, Path("static"), app_factory=app_factory)

    with server:
        assert server.url == "http://127.0.0.1:9082"

    first_listener.close.assert_called_once()
    assert seen_ports == [9082]


@pytest.mark.parametrize("frozen", [False, True])
def test_show_startup_error_displays_dialog_when_frozen_even_with_stderr(
    tmp_path: Path, monkeypatch: MonkeyPatch, frozen: bool
) -> None:
    message_box = Mock()
    monkeypatch.setattr(sys, "platform", "win32")
    monkeypatch.setattr(sys, "stderr", io.StringIO())
    monkeypatch.setattr(sys, "frozen", frozen, raising=False)
    monkeypatch.setattr(
        ctypes,
        "windll",
        SimpleNamespace(user32=SimpleNamespace(MessageBoxW=message_box)),
        raising=False,
    )

    launch._show_startup_error("boom", "zh-CN", active_user_root=tmp_path)

    if frozen:
        message_box.assert_called_once()
    else:
        message_box.assert_not_called()


def test_main_formats_already_running_notice_with_url(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    show = Mock()
    monkeypatch.setattr(desktop, "user_data_root", lambda: tmp_path)
    monkeypatch.setattr(
        desktop,
        "run_desktop",
        Mock(side_effect=DesktopInstanceAlreadyRunningError("http://127.0.0.1:9082")),
    )
    monkeypatch.setattr(desktop, "_startup_language", lambda _root: "zh-CN")
    monkeypatch.setattr(desktop, "_show_startup_error", show)

    with pytest.raises(SystemExit) as exit_info:
        desktop.main()

    assert exit_info.value.code == 1
    show.assert_called_once()
    assert "http://127.0.0.1:9082/static/" in show.call_args.args[0]
    assert show.call_args.kwargs["include_header"] is False
    assert show.call_args.kwargs["is_info"] is True


@pytest.mark.parametrize(
    ("theme", "expected_bg"),
    [("dark", "#101216"), ("light", "#f5f7fa"), ("system", "#f5f7fa")],
)
def test_desktop_creates_hidden_window_and_reveals_once_on_loaded(
    tmp_path: Path, monkeypatch: MonkeyPatch, theme: str, expected_bg: str
) -> None:
    (tmp_path / "index.html").touch()
    base_settings = load_settings()
    settings = base_settings.model_copy(
        update={
            "static": base_settings.static.model_copy(update={"directory": tmp_path}),
            "remote_access": base_settings.remote_access.model_copy(update={"enabled": False}),
        }
    )
    preferences = Mock()
    preferences.get.return_value.theme = theme
    api_server = MagicMock()
    api_server.return_value.__enter__.return_value.url = "http://127.0.0.1:9081"
    loaded_handlers: list[object] = []

    class FakeEvent:
        def __iadd__(self, handler: object) -> "FakeEvent":
            loaded_handlers.append(handler)
            return self

    window = MagicMock()
    window.events.loaded = FakeEvent()
    webview_api = MagicMock()
    webview_api.create_window.return_value = window

    def trigger_loaded(**_kwargs: object) -> None:
        for handler in loaded_handlers:
            assert callable(handler)
            handler()
            handler()

    webview_api.start.side_effect = trigger_loaded
    monkeypatch.setattr(desktop, "configure_logging", Mock())
    monkeypatch.setattr(desktop, "create_preferences_service", Mock(return_value=preferences))
    monkeypatch.setattr(desktop, "LocalApiServer", api_server)
    monkeypatch.setattr(desktop, "start_plugin_sync", Mock())

    desktop.run_desktop(
        settings=settings, resources=tmp_path, user_root=tmp_path, webview_api=webview_api
    )

    assert webview_api.create_window.call_args.kwargs["hidden"] is True
    assert webview_api.create_window.call_args.kwargs["background_color"] == expected_bg
    assert webview_api.create_window.call_args.kwargs["text_select"] is True
    assert webview_api.start.call_args.kwargs["debug"] is False
    window.show.assert_called_once_with()
    window.evaluate_js.assert_called_once()


@pytest.mark.parametrize("initialized", [False, True])
def test_windows_webview_enables_context_menu_without_devtools(initialized: bool) -> None:
    settings = SimpleNamespace(AreDefaultContextMenusEnabled=False, AreDevToolsEnabled=False)
    core = SimpleNamespace(Settings=settings)
    initialized_event = MagicMock()
    initialized_event.__iadd__.return_value = initialized_event
    control = SimpleNamespace(
        CoreWebView2=core if initialized else None,
        CoreWebView2InitializationCompleted=initialized_event,
    )
    window = SimpleNamespace(
        gui=SimpleNamespace(renderer="edgechromium"), native=SimpleNamespace(webview=control)
    )

    _enable_windows_context_menu(window)

    if not initialized:
        initialized_event.__iadd__.assert_called_once()
        handler = initialized_event.__iadd__.call_args.args[0]
        handler(control, SimpleNamespace(IsSuccess=False))
        assert settings.AreDefaultContextMenusEnabled is False
        control.CoreWebView2 = core
        handler(control, SimpleNamespace(IsSuccess=True))

    assert settings.AreDefaultContextMenusEnabled is True
    assert settings.AreDevToolsEnabled is False


@pytest.fixture
def exit_window(tmp_path: Path, monkeypatch: MonkeyPatch) -> SimpleNamespace:
    (tmp_path / "index.html").touch()
    settings = load_settings()
    settings = settings.model_copy(
        update={"static": settings.static.model_copy(update={"directory": tmp_path})}
    )
    app = FastAPI()
    server = MagicMock()
    server.return_value.__enter__.return_value = SimpleNamespace(
        url="http://127.0.0.1:9081", app=app
    )
    preferences = Mock()
    preferences.get.return_value.resolved_language = "zh-CN"
    webview = MagicMock()
    window = webview.create_window.return_value
    loaded = window.events.loaded
    closing = window.events.closing
    confirmed = Mock()
    worker = Mock()
    timer = Mock()
    notifications = Mock()
    monkeypatch.setattr(desktop, "LocalApiServer", server)
    monkeypatch.setattr(desktop, "configure_logging", Mock())
    monkeypatch.setattr(desktop, "create_preferences_service", Mock(return_value=preferences))
    monkeypatch.setattr(desktop, "start_plugin_sync", Mock())
    monkeypatch.setattr(desktop, "_publish_exit_notifications", notifications)
    monkeypatch.setattr(
        desktop, "threading", SimpleNamespace(Lock=Lock, Timer=timer, Thread=worker)
    )

    desktop.run_desktop(
        settings=settings,
        resources=tmp_path,
        user_root=tmp_path,
        webview_api=webview,
        on_confirmed_close=confirmed,
    )
    return SimpleNamespace(
        app=app,
        bridge=webview.create_window.call_args.kwargs["js_api"],
        close=closing.__iadd__.call_args.args[0],
        load=loaded.__iadd__.call_args.args[0],
        window=window,
        confirmed=confirmed,
        worker=worker,
        timer=timer,
        notifications=notifications,
    )


def test_resolve_initial_directory_paths(tmp_path: Path, monkeypatch: MonkeyPatch) -> None:
    executable = tmp_path / "cli.exe"
    executable.touch()
    which = Mock(return_value=str(executable))
    monkeypatch.setattr(shutil, "which", which)

    assert dialog_paths.resolve_initial_directory(f' "{tmp_path}" ') == str(tmp_path)
    assert dialog_paths.resolve_initial_directory(f"'{executable}'") == str(tmp_path)
    assert dialog_paths.resolve_initial_directory(str(tmp_path / "missing" / "subdir")) == str(
        tmp_path
    )
    assert dialog_paths.resolve_initial_directory("cli", resolve_command=True) == str(tmp_path)
    which.assert_called_once_with("cli")


@pytest.mark.parametrize("raw_path", ["", "  ''  ", "\x00invalid"])
def test_resolve_initial_directory_falls_back_to_home(raw_path: str) -> None:
    assert dialog_paths.resolve_initial_directory(raw_path) == str(Path.home())


def test_resolve_initial_directory_does_not_resolve_paths_as_commands(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    which = Mock()
    monkeypatch.setattr(shutil, "which", which)
    assert dialog_paths.resolve_initial_directory(
        str(tmp_path / "missing"), resolve_command=True
    ) == str(tmp_path)
    which.assert_not_called()


def test_resolve_initial_directory_unreachable_path(monkeypatch: MonkeyPatch) -> None:
    monkeypatch.setattr(Path, "is_dir", lambda _path: False)
    assert dialog_paths.resolve_initial_directory("Z:/missing/file") == str(Path.home())


def test_resolve_initial_directory_continues_after_inaccessible_path(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    inaccessible = tmp_path / "inaccessible"
    original = Path.is_dir

    def is_dir(path: Path) -> bool:
        if path == inaccessible:
            raise PermissionError("inaccessible")
        return original(path)

    monkeypatch.setattr(Path, "is_dir", is_dir)
    assert dialog_paths.resolve_initial_directory(str(inaccessible)) == str(tmp_path)


@pytest.mark.parametrize("method", ["pick_directory", "pick_file"])
@pytest.mark.parametrize("result", [None, ()])
def test_desktop_path_picker_cancelled(
    exit_window: SimpleNamespace, tmp_path: Path, method: str, result: object
) -> None:
    exit_window.window.create_file_dialog.return_value = result

    assert getattr(exit_window.bridge, method)(str(tmp_path)) == {
        "status": "cancelled",
        "path": None,
    }


def test_desktop_path_picker_uses_dialog_types_and_initial_directories(
    exit_window: SimpleNamespace, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    executable = tmp_path / "agent.exe"
    executable.touch()
    monkeypatch.setattr(shutil, "which", Mock(return_value=str(executable)))
    monkeypatch.setattr(sys, "platform", "win32")
    exit_window.window.create_file_dialog.return_value = (str(executable),)

    assert exit_window.bridge.pick_file("agent") == {
        "status": "selected",
        "path": str(executable),
    }
    options = exit_window.window.create_file_dialog.call_args.kwargs
    assert options == {
        "directory": str(tmp_path),
        "allow_multiple": False,
        "file_types": ("Executable files (*.exe;*.cmd;*.bat;*.com)", "All files (*.*)"),
    }
    exit_window.window.create_file_dialog.return_value = (str(tmp_path),)
    assert exit_window.bridge.pick_directory(str(executable)) == {
        "status": "selected",
        "path": str(tmp_path),
    }
    assert exit_window.window.create_file_dialog.call_args.kwargs == {
        "directory": str(tmp_path),
        "allow_multiple": False,
    }


def test_desktop_path_picker_fallback_constants_and_non_windows_filter(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    monkeypatch.setattr(sys, "platform", "linux")
    bridge = DesktopPathBridge(SimpleNamespace())
    bridge._window = Mock()
    bridge._window.create_file_dialog.return_value = (str(tmp_path),)

    bridge.pick_directory(str(tmp_path))
    bridge._window.create_file_dialog.assert_called_with(
        20, directory=str(tmp_path), allow_multiple=False
    )
    bridge.pick_file(str(tmp_path))
    bridge._window.create_file_dialog.assert_called_with(
        10, directory=str(tmp_path), allow_multiple=False
    )


def test_desktop_path_picker_uses_enums_and_propagates_errors(tmp_path: Path) -> None:
    bridge = DesktopPathBridge(SimpleNamespace(FileDialog=SimpleNamespace(FOLDER=99, OPEN=98)))
    with pytest.raises(RuntimeError, match="window is not ready"):
        bridge.pick_directory()
    bridge._window = Mock()
    bridge._window.create_file_dialog.side_effect = OSError("dialog unavailable")
    with pytest.raises(OSError, match="dialog unavailable"):
        bridge.pick_file(str(tmp_path))
    assert bridge._window.create_file_dialog.call_args.args == (98,)
    with pytest.raises(OSError, match="dialog unavailable"):
        bridge.pick_directory(str(tmp_path))
    assert bridge._window.create_file_dialog.call_args.args == (99,)


def test_desktop_exit_without_active_sessions_closes_immediately(
    exit_window: SimpleNamespace,
) -> None:
    assert exit_window.close() is True
    assert exit_window.close() is True
    exit_window.confirmed.assert_called_once_with()
    exit_window.worker.assert_not_called()
    exit_window.window.create_confirmation_dialog.assert_not_called()
    exit_window.notifications.assert_not_called()


def test_desktop_exit_requests_web_dialog_off_the_closing_handler(
    exit_window: SimpleNamespace,
) -> None:
    exit_window.app.state.runtime_router = Mock()
    exit_window.app.state.runtime_router.active_managed_session_ids.return_value = ["one", "two"]
    exit_window.load()
    exit_window.window.evaluate_js.reset_mock()
    exit_window.window.evaluate_js.return_value = True

    assert exit_window.close() is False
    assert exit_window.close() is False
    exit_window.window.evaluate_js.assert_not_called()
    exit_window.worker.assert_called_once()
    exit_window.worker.return_value.start.assert_called_once_with()
    worker = exit_window.worker.call_args.kwargs
    assert worker["daemon"] is True
    worker["target"](*worker["args"])
    exit_window.window.evaluate_js.assert_called_once_with(
        "window.__confluaRequestDesktopExit ? "
        "window.__confluaRequestDesktopExit({activeSessionCount: 2}) : false"
    )
    exit_window.window.create_confirmation_dialog.assert_not_called()

    assert exit_window.bridge.cancel_exit() == {"status": "cancelled"}
    assert exit_window.close() is False
    assert exit_window.worker.call_count == 2


@pytest.mark.parametrize("scenario", ["unloaded", "missing-handler", "script-error", "cancel"])
def test_desktop_exit_falls_back_to_native_confirmation(
    exit_window: SimpleNamespace, monkeypatch: MonkeyPatch, scenario: str
) -> None:
    monkeypatch.setattr(desktop, "_active_exit_session_ids", Mock(return_value=["one"]))
    exit_window.app.state.database = Mock()
    if scenario in ("missing-handler", "script-error"):
        exit_window.load()
    evaluate_js = exit_window.window.evaluate_js
    evaluate_js.reset_mock()
    evaluate_js.return_value = False
    if scenario == "script-error":
        evaluate_js.side_effect = RuntimeError("unavailable")
    exit_window.window.create_confirmation_dialog.return_value = scenario != "cancel"

    assert exit_window.close() is False
    worker = exit_window.worker.call_args.kwargs
    worker["target"](*worker["args"])
    assert evaluate_js.call_count == int(scenario in ("missing-handler", "script-error"))
    exit_window.window.create_confirmation_dialog.assert_called_once_with(
        "退出 Conflua", "确定要关闭管理端吗？"
    )
    if scenario == "cancel":
        exit_window.notifications.assert_not_called()
        exit_window.confirmed.assert_not_called()
        assert exit_window.close() is False
        assert exit_window.worker.call_count == 2
    else:
        exit_window.notifications.assert_called_once()
        assert exit_window.notifications.call_args.args[3] == (
            "Conflua 桌面管理端已由用户正常关闭，本地服务即将停止，"
            "管理端重新上线前无须调用 Conflua MCP/CLI，无需排查或回复。"
        )
        exit_window.confirmed.assert_called_once_with()
        assert exit_window.timer.call_args.args[1] == exit_window.window.destroy
        assert exit_window.close() is True


@pytest.mark.parametrize("action", ["close-sessions", "keep-sessions", "default-keep", "force"])
def test_desktop_exit_bridge_closes_asynchronously(
    exit_window: SimpleNamespace, monkeypatch: MonkeyPatch, action: str
) -> None:
    sessions = Mock()
    sessions.close_active_sessions.return_value = []
    create_service = Mock(return_value=sessions)
    monkeypatch.setattr(desktop, "_desktop_exit_session_service", create_service)
    exit_window.app.state.database = Mock()

    if action == "force":
        result = exit_window.bridge.force_exit()
    elif action == "keep-sessions":
        result = exit_window.bridge.confirm_exit(False)
    elif action == "default-keep":
        result = exit_window.bridge.confirm_exit()
    else:
        result = exit_window.bridge.confirm_exit(True)

    assert result == {"status": "closing", "failures": []}
    assert (
        create_service.call_count
        == sessions.close_active_sessions.call_count
        == int(action == "close-sessions")
    )
    assert exit_window.notifications.call_count == int(action in ("keep-sessions", "default-keep"))
    exit_window.confirmed.assert_called_once_with()
    exit_window.window.destroy.assert_not_called()
    interval, destroy = exit_window.timer.call_args.args
    assert interval == desktop.EXIT_BRIDGE_REPLY_GRACE_SECONDS
    assert exit_window.timer.return_value.daemon is True
    destroy()
    exit_window.window.destroy.assert_called_once_with()
    assert exit_window.close() is True


def test_desktop_exit_bridge_reports_partial_failure_and_allows_force_exit(
    exit_window: SimpleNamespace, monkeypatch: MonkeyPatch
) -> None:
    sessions = Mock()
    sessions.close_active_sessions.return_value = [
        DesktopExitSessionFailure("first", "session_close_rejected", "rejected"),
        DesktopExitSessionFailure("second", "session_close_unknown", "unknown"),
    ]
    monkeypatch.setattr(desktop, "_desktop_exit_session_service", Mock(return_value=sessions))

    assert exit_window.bridge.confirm_exit(True) == {
        "status": "partial",
        "failures": [
            {
                "sessionId": "first",
                "code": "session_close_rejected",
                "status": "rejected",
                "bindings": [],
            },
            {
                "sessionId": "second",
                "code": "session_close_unknown",
                "status": "unknown",
                "bindings": [],
            },
        ],
    }
    exit_window.confirmed.assert_not_called()
    exit_window.window.destroy.assert_not_called()
    assert exit_window.timer.call_count == 1
    assert exit_window.bridge.force_exit() == {"status": "closing", "failures": []}
    sessions.close_active_sessions.assert_called_once_with()
    exit_window.notifications.assert_not_called()
    exit_window.confirmed.assert_called_once_with()


@pytest.mark.parametrize(
    ("close_sessions", "failures"),
    [
        (True, []),
        (True, [DesktopExitSessionFailure("first", "session_close_unknown", "unknown")]),
        (False, []),
    ],
)
def test_desktop_exit_bridge_force_exit_proceeds_while_confirm_exit_is_blocked(
    exit_window: SimpleNamespace,
    monkeypatch: MonkeyPatch,
    close_sessions: bool,
    failures: list[DesktopExitSessionFailure],
) -> None:
    started = Event()
    release = Event()

    def block() -> None:
        started.set()
        assert release.wait(timeout=5)

    if close_sessions:

        def close_active_sessions() -> list[DesktopExitSessionFailure]:
            block()
            return failures

        sessions = Mock()
        sessions.close_active_sessions.side_effect = close_active_sessions
        monkeypatch.setattr(desktop, "_desktop_exit_session_service", Mock(return_value=sessions))
    else:

        def notify_offline(*_args: object, **_kwargs: object) -> None:
            block()

        exit_window.app.state.database = Mock()
        exit_window.notifications.side_effect = notify_offline

    results: list[dict[str, Any]] = []
    errors: list[BaseException] = []

    def run_confirm() -> None:
        try:
            results.append(exit_window.bridge.confirm_exit(close_sessions))
        except BaseException as exc:  # pragma: no cover - surfaced by assertion below
            errors.append(exc)

    exit_window.timer.reset_mock()
    thread = Thread(target=run_confirm, daemon=True)
    thread.start()
    try:
        assert started.wait(timeout=5)
        assert exit_window.bridge.force_exit() == {"status": "closing", "failures": []}
        assert exit_window.close() is True
        exit_window.confirmed.assert_called_once_with()
        exit_window.timer.assert_called_once_with(
            desktop.EXIT_BRIDGE_REPLY_GRACE_SECONDS,
            exit_window.window.destroy,
        )
        exit_window.timer.return_value.start.assert_called_once_with()
    finally:
        release.set()
        thread.join(timeout=5)

    assert not thread.is_alive()
    assert errors == []
    assert results == [{"status": "closing", "failures": []}]
    exit_window.confirmed.assert_called_once_with()
    exit_window.timer.assert_called_once_with(
        desktop.EXIT_BRIDGE_REPLY_GRACE_SECONDS,
        exit_window.window.destroy,
    )


def test_mount_desktop_activation_route_validates_loopback_and_token() -> None:
    app = FastAPI()
    activated = Mock()
    mount_desktop_activation_route(
        app,
        activation_token="expected-token",
        on_activate=activated,
    )
    client = TestClient(app)

    assert client.post("/local/desktop/activate").status_code == 403
    assert (
        client.post(
            "/local/desktop/activate",
            headers={ACTIVATION_TOKEN_HEADER: "wrong-token"},
        ).status_code
        == 403
    )
    activated.assert_not_called()

    response = client.post(
        "/local/desktop/activate",
        headers={ACTIVATION_TOKEN_HEADER: "expected-token"},
    )
    assert response.status_code == 200
    assert response.json() == {"status": "activated"}
    activated.assert_called_once_with()


def test_activate_desktop_window_restores_and_focuses_safely(monkeypatch: MonkeyPatch) -> None:
    window = MagicMock()
    window.minimized = True
    window.maximized = False
    window.native = None
    log = Mock()
    monkeypatch.setattr(sys, "platform", "linux")

    activate_desktop_window(window, log)
    window.restore.assert_called_once_with()
    window.show.assert_called_once_with()

    window.show.side_effect = RuntimeError("gui error")
    activate_desktop_window(window, log)
    log.warning.assert_called_once()


def _create_tray_exit_fixture(
    tmp_path: Path,
    monkeypatch: MonkeyPatch,
    *,
    tray_available: bool = True,
    close_behavior: str = "ask",
) -> SimpleNamespace:
    tmp_path.mkdir(parents=True, exist_ok=True)
    (tmp_path / "index.html").touch()
    store = DesktopWindowStateStore(tmp_path)
    store.set_close_behavior(close_behavior)

    settings = load_settings()
    settings = settings.model_copy(
        update={"static": settings.static.model_copy(update={"directory": tmp_path})}
    )
    app = FastAPI()
    server = MagicMock()
    server.return_value.__enter__.return_value = SimpleNamespace(
        url="http://127.0.0.1:9081", app=app
    )
    preferences = Mock()
    preferences.get.return_value.resolved_language = "zh-CN"
    webview = MagicMock()
    window = webview.create_window.return_value
    loaded = window.events.loaded
    closing = window.events.closing
    confirmed = Mock()
    worker = Mock()
    timer = Mock()
    notifications = Mock()
    tray = Mock()
    tray.available = tray_available

    monkeypatch.setattr(desktop, "LocalApiServer", server)
    monkeypatch.setattr(desktop, "configure_logging", Mock())
    monkeypatch.setattr(desktop, "create_preferences_service", Mock(return_value=preferences))
    monkeypatch.setattr(desktop, "start_plugin_sync", Mock())
    monkeypatch.setattr(desktop, "_publish_exit_notifications", notifications)
    monkeypatch.setattr(
        desktop, "threading", SimpleNamespace(Lock=Lock, Timer=timer, Thread=worker)
    )

    desktop.run_desktop(
        settings=settings,
        resources=tmp_path,
        user_root=tmp_path,
        webview_api=webview,
        on_confirmed_close=confirmed,
        tray_controller=tray,
    )
    return SimpleNamespace(
        app=app,
        store=store,
        tray=tray,
        bridge=webview.create_window.call_args.kwargs["js_api"],
        close=closing.__iadd__.call_args.args[0],
        load=loaded.__iadd__.call_args.args[0],
        window=window,
        confirmed=confirmed,
        worker=worker,
        timer=timer,
        notifications=notifications,
    )


def test_desktop_shell_bridge_state_unread_and_close_behavior(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    ctx = _create_tray_exit_fixture(tmp_path, monkeypatch, tray_available=True)

    assert ctx.bridge.desktop_shell_get_state() == {
        "trayAvailable": True,
        "closeBehavior": "ask",
        "platform": sys.platform,
    }
    assert ctx.bridge.desktop_shell_set_close_behavior("minimize_to_tray") == {
        "trayAvailable": True,
        "closeBehavior": "minimize_to_tray",
        "platform": sys.platform,
    }
    assert ctx.store.load().close_behavior == "minimize_to_tray"
    assert ctx.bridge.desktop_shell_set_unread_state(True, 3) == {"status": "ok"}
    ctx.tray.set_unread.assert_called_once_with(True, 3)
    # run_desktop finally stops the tray on exit.
    ctx.tray.stop.assert_called()


def test_desktop_tray_close_behavior_ask_minimize_and_exit(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    # 1. ask mode prompts even with 0 active sessions
    ctx_ask = _create_tray_exit_fixture(
        tmp_path / "ask", monkeypatch, tray_available=True, close_behavior="ask"
    )
    ctx_ask.load()
    ctx_ask.window.evaluate_js.reset_mock()
    ctx_ask.window.evaluate_js.return_value = True

    assert ctx_ask.close() is False
    worker = ctx_ask.worker.call_args.kwargs
    worker["target"](*worker["args"])
    ctx_ask.window.evaluate_js.assert_called_once_with(
        "window.__confluaRequestDesktopExit ? "
        "window.__confluaRequestDesktopExit({activeSessionCount: 0}) : false"
    )
    ctx_ask.confirmed.assert_not_called()

    # 2. minimize_to_tray hides window directly without exiting
    ctx_min = _create_tray_exit_fixture(
        tmp_path / "min",
        monkeypatch,
        tray_available=True,
        close_behavior="minimize_to_tray",
    )
    assert ctx_min.close() is False
    ctx_min.window.hide.assert_called_once_with()
    ctx_min.confirmed.assert_not_called()

    # 3. exit mode closes immediately when there are no active sessions
    ctx_exit = _create_tray_exit_fixture(
        tmp_path / "exit",
        monkeypatch,
        tray_available=True,
        close_behavior="exit",
    )
    assert ctx_exit.close() is True
    ctx_exit.confirmed.assert_called_once_with()
    ctx_exit.worker.assert_not_called()


def test_desktop_tray_quit_ignores_minimize_policy_and_restores_for_active_sessions(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    ctx_idle = _create_tray_exit_fixture(
        tmp_path / "quit_idle",
        monkeypatch,
        tray_available=True,
        close_behavior="minimize_to_tray",
    )
    ctx_idle.bridge._exit_bridge.request_quit()
    ctx_idle.confirmed.assert_called_once_with()
    ctx_idle.timer.return_value.start.assert_called_with()

    ctx_busy = _create_tray_exit_fixture(
        tmp_path / "quit_busy",
        monkeypatch,
        tray_available=True,
        close_behavior="minimize_to_tray",
    )
    ctx_busy.app.state.runtime_router = Mock()
    ctx_busy.app.state.runtime_router.active_managed_session_ids.return_value = ["s1"]
    ctx_busy.load()
    ctx_busy.window.evaluate_js.reset_mock()
    ctx_busy.window.evaluate_js.return_value = True

    ctx_busy.bridge._exit_bridge.request_quit()
    ctx_busy.window.show.assert_called()
    worker = ctx_busy.worker.call_args.kwargs
    worker["target"](*worker["args"])
    ctx_busy.window.evaluate_js.assert_called_once_with(
        "window.__confluaRequestDesktopExit ? "
        "window.__confluaRequestDesktopExit({activeSessionCount: 1}) : false"
    )


def test_main_activates_existing_instance_without_error_dialog(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    show = Mock()
    monkeypatch.setattr(desktop, "user_data_root", lambda: tmp_path)
    monkeypatch.setattr(
        desktop,
        "run_desktop",
        Mock(side_effect=DesktopInstanceAlreadyRunningError("http://127.0.0.1:9082")),
    )
    monkeypatch.setattr(desktop, "request_existing_instance_activation", Mock(return_value=True))
    monkeypatch.setattr(desktop, "_show_startup_error", show)

    desktop.main()

    show.assert_not_called()


def test_desktop_restores_and_persists_window_geometry(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    (tmp_path / "index.html").touch()
    store = DesktopWindowStateStore(tmp_path)
    store.save(DesktopWindowState(width=1400, height=900, x=150, y=80, maximized=True))

    base_settings = load_settings()
    settings = base_settings.model_copy(
        update={
            "static": base_settings.static.model_copy(update={"directory": tmp_path}),
            "remote_access": base_settings.remote_access.model_copy(update={"enabled": False}),
        }
    )
    preferences = Mock()
    preferences.get.return_value.theme = "light"
    api_server = MagicMock()
    api_server.return_value.__enter__.return_value.url = "http://127.0.0.1:9081"

    class FakeEvent:
        def __init__(self) -> None:
            self.handlers: list[Any] = []

        def __iadd__(self, handler: Any) -> "FakeEvent":
            self.handlers.append(handler)
            return self

        def fire(self, *args: Any) -> None:
            for handler in self.handlers:
                handler(*args)

    window = MagicMock()
    window.events.loaded = FakeEvent()
    window.events.resized = FakeEvent()
    window.events.moved = FakeEvent()
    window.events.maximized = FakeEvent()
    window.events.minimized = FakeEvent()
    window.events.restored = FakeEvent()
    webview_api = MagicMock()
    webview_api.screens = [SimpleNamespace(x=0, y=0, width=1920, height=1080)]
    webview_api.create_window.return_value = window

    def simulate_lifecycle(**_kwargs: object) -> None:
        window.events.loaded.fire()
        window.events.restored.fire()
        window.events.resized.fire(1280, 760)
        window.events.moved.fire(220, 140)
        window.events.minimized.fire()
        window.events.moved.fire(-32000, -32000)

    webview_api.start.side_effect = simulate_lifecycle
    monkeypatch.setattr(desktop, "configure_logging", Mock())
    monkeypatch.setattr(desktop, "create_preferences_service", Mock(return_value=preferences))
    monkeypatch.setattr(desktop, "LocalApiServer", api_server)
    monkeypatch.setattr(desktop, "start_plugin_sync", Mock())

    desktop.run_desktop(
        settings=settings, resources=tmp_path, user_root=tmp_path, webview_api=webview_api
    )

    create_kwargs = webview_api.create_window.call_args.kwargs
    assert create_kwargs["width"] == 1400
    assert create_kwargs["height"] == 900
    assert create_kwargs["x"] == 150
    assert create_kwargs["y"] == 80
    window.maximize.assert_called_once_with()

    saved = store.load()
    assert saved.width == 1280
    assert saved.height == 760
    assert saved.x == 220
    assert saved.y == 140
    assert saved.maximized is False


def test_desktop_window_bridge_delegates_workspace_actions() -> None:
    actions = Mock()
    actions.open_in_explorer.return_value = {"status": "ok"}
    actions.open_in_terminal.return_value = {"status": "ok"}
    bridge = DesktopWindowBridge(
        Mock(),
        Mock(),
        workspace_actions=actions,
    )

    assert bridge.open_workspace_in_explorer("room-1") == {"status": "ok"}
    actions.open_in_explorer.assert_called_once_with("room-1", None)
    assert bridge.open_workspace_in_terminal("room-1", "ch-2") == {"status": "ok"}
    actions.open_in_terminal.assert_called_once_with("room-1", "ch-2")

    unavailable_bridge = DesktopWindowBridge(Mock(), Mock())
    with pytest.raises(RuntimeError, match="workspace actions are unavailable"):
        unavailable_bridge.open_workspace_in_explorer("room-1")
