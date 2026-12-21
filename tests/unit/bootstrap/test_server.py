from pathlib import Path
from typing import Any
from unittest.mock import Mock

import pytest
import uvicorn
from fastapi import FastAPI
from tsidpy import TSID

from conflua import server
from conflua.application.delivery.service import DeliveryService
from conflua.bootstrap import plugin_sync
from conflua.bootstrap import reload as development_reload
from conflua.bootstrap.config import load_settings
from conflua.bootstrap.http import build_app
from conflua.domain.identifiers import configure_tsid_node, current_tsid_node, new_tsid
from conflua.infrastructure.images.files import FileImageStore
from conflua.infrastructure.persistence.dependencies import create_database


@pytest.mark.parametrize("reload_enabled", [True, False])
def test_server_uses_configured_startup(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, reload_enabled: bool
) -> None:
    base = load_settings()
    settings = base.model_copy(
        update={
            "profile": "qa",
            "server": base.server.model_copy(update={"reload": reload_enabled}),
        }
    )
    run = Mock()
    run_development = Mock()
    preferences = Mock()
    start_sync = Mock()
    resources = tmp_path / "resources"
    user_root = tmp_path / "user"
    monkeypatch.setattr(server, "load_settings", lambda: settings)
    monkeypatch.setattr(server, "configure_logging", Mock())
    monkeypatch.setattr(server, "create_preferences_service", Mock(return_value=preferences))
    monkeypatch.setattr(server, "resource_root", lambda: resources)
    monkeypatch.setattr(server, "user_data_root", lambda: user_root)
    monkeypatch.setattr(server, "start_plugin_sync", start_sync)
    monkeypatch.setattr(server, "run_development", run_development)
    monkeypatch.setattr("uvicorn.run", run)
    monkeypatch.setattr("sys.argv", ["conflua-server"])

    server.main()

    start_sync.assert_called_once_with(
        preferences,
        resources.resolve(),
        user_root.resolve(),
        host_timeout=settings.plugin_sync.host_timeout_seconds,
        command_timeout=settings.plugin_sync.command_timeout_seconds,
    )
    if reload_enabled:
        run_development.assert_called_once_with(settings.server, "qa")
        run.assert_not_called()
    else:
        run_development.assert_not_called()
        run.assert_called_once_with(
            "conflua.server:create_server_app",
            host=settings.server.host,
            port=settings.server.port,
            timeout_graceful_shutdown=settings.server.shutdown_grace_seconds,
            reload=False,
            factory=True,
            loop="asyncio:SelectorEventLoop",
            access_log=False,
            log_config=None,
        )


def test_create_server_app_wires_agent_install_sync_without_starting_startup_sync(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    settings = load_settings()
    preferences = Mock()
    start_sync = Mock()
    sync_single = Mock(return_value=True)
    resources = tmp_path / "resources"
    user_root = tmp_path / "user"
    captured_kwargs: dict[str, Any] = {}
    sentinel_app = FastAPI()

    def fake_build_app(**kwargs: Any) -> FastAPI:
        captured_kwargs.update(kwargs)
        return sentinel_app

    monkeypatch.setattr(server, "configure_logging", Mock())
    monkeypatch.setattr(server, "load_settings", lambda: settings)
    monkeypatch.setattr(server, "create_preferences_service", Mock(return_value=preferences))
    monkeypatch.setattr(server, "resource_root", lambda: resources)
    monkeypatch.setattr(server, "user_data_root", lambda: user_root)
    monkeypatch.setattr(server, "start_plugin_sync", start_sync)
    monkeypatch.setattr(server, "sync_host_plugin_async", sync_single)
    monkeypatch.setattr(server, "build_app", fake_build_app)

    app = server.create_server_app()

    assert app is sentinel_app
    start_sync.assert_not_called()
    assert captured_kwargs["settings"] is settings
    assert captured_kwargs["preferences_service"] is preferences
    assert captured_kwargs["enable_local_remote_access"] is True
    callback = captured_kwargs["on_agent_install_succeeded"]
    assert callable(callback)
    assert callback("claude") is True
    sync_single.assert_called_once_with(
        "claude",
        preferences,
        resources.resolve(),
        user_root.resolve(),
        host_timeout=settings.plugin_sync.host_timeout_seconds,
        command_timeout=settings.plugin_sync.command_timeout_seconds,
    )


def test_build_app_does_not_trigger_plugin_sync_automatically(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    base = load_settings()
    settings = base.model_copy(
        update={
            "data": base.data.model_copy(update={"directory": tmp_path / "data"}),
            "static": base.static.model_copy(update={"directory": tmp_path / "static"}),
            "remote_access": base.remote_access.model_copy(update={"enabled": False}),
        }
    )
    (tmp_path / "static").mkdir(parents=True, exist_ok=True)
    db = create_database(tmp_path / "test.db")
    start_sync = Mock()
    sync_single = Mock()
    monkeypatch.setattr(plugin_sync, "start_plugin_sync", start_sync)
    monkeypatch.setattr(plugin_sync, "sync_host_plugin_async", sync_single)

    try:
        build_app(
            settings=settings,
            database=db,
            session_driver=Mock(),
            queue_driver=Mock(),
            capability_driver=Mock(),
            preferences_service=Mock(),
        )
    finally:
        db.close()

    start_sync.assert_not_called()
    sync_single.assert_not_called()


def test_development_startup_resolves_active_profile(monkeypatch: pytest.MonkeyPatch) -> None:
    settings = load_settings().server
    config = Mock()
    config_factory = Mock(return_value=config)
    reload_factory = Mock()
    monkeypatch.setattr(uvicorn, "Config", config_factory)
    monkeypatch.setattr(uvicorn, "Server", Mock())
    monkeypatch.setattr(development_reload, "DevelopmentReload", reload_factory)

    development_reload.run_development(settings, "qa")

    assert config.reload is True
    assert (
        config_factory.call_args.kwargs["timeout_graceful_shutdown"]
        == settings.shutdown_grace_seconds
    )
    assert reload_factory.call_args.kwargs["paths"] == [
        "src/conflua/**/*.py",
        "src/conflua/logging.yaml",
        "config/*.yaml",
        ".env.qa",
    ]
    reload_factory.return_value.run.assert_called_once_with()


def test_build_app_configures_tsid_node_and_wires_custom_image_directory(tmp_path: Path) -> None:
    base = load_settings()
    custom_images = tmp_path / "custom-images"
    settings = base.model_copy(
        update={
            "database": base.database.model_copy(update={"tsid_node": 42}),
            "data": base.data.model_copy(update={"directory": tmp_path / "data"}),
            "images": base.images.model_copy(
                update={"local": base.images.local.model_copy(update={"directory": custom_images})}
            ),
            "static": base.static.model_copy(update={"directory": tmp_path / "static"}),
            "remote_access": base.remote_access.model_copy(update={"enabled": False}),
        }
    )
    (tmp_path / "static").mkdir(parents=True, exist_ok=True)
    db = create_database(tmp_path / "test.db")
    try:
        app = build_app(
            settings=settings,
            database=db,
            session_driver=Mock(),
            queue_driver=Mock(),
            capability_driver=Mock(),
            preferences_service=Mock(),
        )
        assert current_tsid_node() == 42
        assert ((TSID.from_string(new_tsid()).number >> 12) & 0x3FF) == 42
        assert custom_images.is_dir()
        http_images = app.state.http_dependencies.image_store
        assert isinstance(http_images, FileImageStore)
        assert http_images.root == custom_images.resolve()
        coordinator = app.state.delivery_runner.coordinator
        assert isinstance(coordinator, DeliveryService)
        assert isinstance(coordinator.images, FileImageStore)
        assert coordinator.images.root == custom_images.resolve()
    finally:
        configure_tsid_node(0)
        db.close()


def test_build_app_fails_fast_when_custom_image_directory_is_not_writable(tmp_path: Path) -> None:
    base = load_settings()
    blocked_path = tmp_path / "not-a-directory"
    blocked_path.touch()
    settings = base.model_copy(
        update={
            "data": base.data.model_copy(update={"directory": tmp_path / "data"}),
            "images": base.images.model_copy(
                update={"local": base.images.local.model_copy(update={"directory": blocked_path})}
            ),
            "static": base.static.model_copy(update={"directory": tmp_path / "static"}),
            "remote_access": base.remote_access.model_copy(update={"enabled": False}),
        }
    )
    (tmp_path / "static").mkdir(parents=True, exist_ok=True)
    db = create_database(tmp_path / "test.db")
    try:
        with pytest.raises(RuntimeError, match="Local image directory is not writable"):
            build_app(
                settings=settings,
                database=db,
                session_driver=Mock(),
                queue_driver=Mock(),
                capability_driver=Mock(),
                preferences_service=Mock(),
            )
    finally:
        configure_tsid_node(0)
        db.close()
