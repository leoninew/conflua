import ctypes
import errno
import io
import sys
from datetime import UTC, datetime
from importlib import import_module
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import MagicMock, Mock

import pytest
from fastapi import FastAPI
from pytest import MonkeyPatch

from conflua.bootstrap import desktop
from conflua.bootstrap.config import load_settings
from conflua.bootstrap.desktop import LocalApiServer
from conflua.bootstrap.desktop_runtime import DesktopInstanceAlreadyRunningError
from conflua.bootstrap.settings import Settings


def create_test_app(*, settings: Settings, static_directory: Path) -> FastAPI:
    return FastAPI()


@pytest.mark.parametrize("frozen", [False, True])
def test_desktop_starts_plugin_sync_only_when_frozen(
    frozen: bool, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    (tmp_path / "index.html").touch()
    settings = load_settings().model_copy(
        update={"static": load_settings().static.model_copy(update={"directory": tmp_path})}
    )
    preferences = Mock()
    start_sync = Mock()
    api_server = MagicMock()
    api_server.return_value.__enter__.return_value.url = "http://127.0.0.1:9081"
    monkeypatch.setattr(sys, "frozen", frozen, raising=False)
    monkeypatch.setattr(desktop, "configure_logging", Mock())
    monkeypatch.setattr(desktop, "create_preferences_service", Mock(return_value=preferences))
    monkeypatch.setattr(desktop, "LocalApiServer", api_server)
    monkeypatch.setattr(desktop, "start_plugin_sync", start_sync)

    desktop.run_desktop(
        settings=settings, resources=tmp_path, user_root=tmp_path, webview_api=MagicMock()
    )

    assert not (tmp_path / "runtime.json").exists()

    if frozen:
        start_sync.assert_called_once_with(preferences, tmp_path, tmp_path)
    else:
        start_sync.assert_not_called()


def test_local_api_server_prebinds_before_building_and_stops(monkeypatch: MonkeyPatch) -> None:
    listener = Mock()
    listener.getsockname.return_value = ("127.0.0.1", 19080)
    uvicorn_server = Mock(started=True)
    thread = Mock()
    monkeypatch.setattr("conflua.bootstrap.desktop.socket.socket", lambda *_: listener)
    monkeypatch.setattr("conflua.bootstrap.desktop.uvicorn.Server", lambda _: uvicorn_server)
    monkeypatch.setattr("conflua.bootstrap.desktop.threading.Thread", lambda **_: thread)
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
    monkeypatch.setattr("conflua.bootstrap.desktop.socket.socket", lambda *_: listener)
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
    monkeypatch.setattr("conflua.bootstrap.desktop.socket.socket", lambda *_: listener)
    settings = load_settings().model_copy(
        update={"server": load_settings().server.model_copy(update={"port": 0})}
    )

    def fail_app(**_kwargs: object) -> FastAPI:
        raise RuntimeError("invalid app configuration")

    server = LocalApiServer(settings, Path("static"), app_factory=fail_app)
    with pytest.raises(RuntimeError, match="invalid app configuration"):
        server.start()

    listener.close.assert_called_once()


@pytest.mark.parametrize("scenario", ["claimed", "unclaimed", "empty", "read-error"])
def test_exit_notifications_bound_wait_without_waiting_for_receipts(
    monkeypatch: MonkeyPatch, scenario: str
) -> None:
    notification = Mock(id="offline-message")
    notifications = Mock()
    notifications.publish.return_value = [] if scenario == "empty" else [("room-one", notification)]
    queries = Mock()
    if scenario == "read-error":
        queries.message.side_effect = RuntimeError("database read failed")
    else:
        queries.message.side_effect = [
            Mock(deliveries=[Mock(status="pending")]),
            Mock(deliveries=[Mock(status="submitting")]),
        ]
    sleep = Mock()
    logger = Mock()
    monkeypatch.setattr(desktop, "DesktopExitNotificationService", lambda *_: notifications)
    monkeypatch.setattr(desktop, "DesktopExitNotificationReader", lambda _: Mock())
    monkeypatch.setattr(desktop, "MessageService", lambda _: Mock())
    monkeypatch.setattr(desktop, "RoomReader", lambda _: queries)
    monkeypatch.setattr(desktop, "create_repository_scope", lambda _: Mock())
    monkeypatch.setattr("conflua.bootstrap.desktop.time.sleep", sleep)
    monkeypatch.setattr(
        "conflua.bootstrap.desktop.time.monotonic",
        Mock(side_effect=[0, 6 if scenario == "unclaimed" else 0.1]),
    )
    monkeypatch.setattr(desktop, "logger", logger)
    started_at = datetime(2026, 11, 12, tzinfo=UTC)

    desktop._publish_exit_notifications(Mock(), started_at, "run-one", "offline")

    notifications.publish.assert_called_once_with(
        started_at=started_at, run_id="run-one", content="offline"
    )
    assert queries.message.call_count == (
        0 if scenario == "empty" else 2 if scenario == "claimed" else 1
    )
    assert sleep.call_count == (1 if scenario == "claimed" else 0)
    assert logger.warning.call_count == (1 if scenario == "unclaimed" else 0)
    assert logger.exception.call_count == (1 if scenario == "read-error" else 0)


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
    assert desktop._desktop_language(preferences, settings) == "zh-CN"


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
    monkeypatch.setattr("conflua.bootstrap.desktop.socket.socket", lambda *_: next(listeners))
    monkeypatch.setattr("conflua.bootstrap.desktop.uvicorn.Server", lambda _: uvicorn_server)
    monkeypatch.setattr("conflua.bootstrap.desktop.threading.Thread", lambda **_: thread)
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

    desktop._show_startup_error("boom", "zh-CN", active_user_root=tmp_path)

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
    settings = load_settings().model_copy(
        update={"static": load_settings().static.model_copy(update={"directory": tmp_path})}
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

    desktop.run_desktop(
        settings=settings, resources=tmp_path, user_root=tmp_path, webview_api=webview_api
    )

    assert webview_api.create_window.call_args.kwargs["hidden"] is True
    assert webview_api.create_window.call_args.kwargs["background_color"] == expected_bg
    window.show.assert_called_once_with()
    window.evaluate_js.assert_called_once()
