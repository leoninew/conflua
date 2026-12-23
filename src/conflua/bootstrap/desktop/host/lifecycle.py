from __future__ import annotations

import logging
import secrets
import sys
from collections.abc import Callable
from dataclasses import dataclass
from datetime import UTC, datetime
from pathlib import Path
from typing import Any
from uuid import uuid4

from fastapi import FastAPI

from conflua.application.dto.preferences import ResolvedLanguage
from conflua.application.preferences.service import PreferencesService
from conflua.bootstrap.desktop.host.exit_flow import _publish_exit_notifications
from conflua.bootstrap.desktop.host.messages import native_message
from conflua.bootstrap.desktop.host.runtime import clear_runtime_endpoint, write_runtime_endpoint
from conflua.bootstrap.desktop.host.security import generate_desktop_token
from conflua.bootstrap.desktop.host.server import (
    AppFactory,
    DesktopAppServices,
    mount_desktop_activation_route,
)
from conflua.bootstrap.desktop.host.startup import _is_frozen, _resolve_state_root
from conflua.bootstrap.desktop.host.window_state import DesktopWindowStateStore
from conflua.bootstrap.http import build_app
from conflua.bootstrap.logging import configure_logging
from conflua.bootstrap.paths import load_app_settings, resource_root, user_data_root
from conflua.bootstrap.plugin_sync import start_plugin_sync, sync_host_plugin_async
from conflua.bootstrap.preferences import create_preferences_service
from conflua.bootstrap.settings import Settings
from conflua.bootstrap.shell_env import hydrate_macos_shell_environment
from conflua.domain.rooms.models import AgentRuntime

logger = logging.getLogger("conflua.desktop")


@dataclass(frozen=True)
class DesktopHostContext:
    active_user_root: Path
    active_resources: Path
    configured: Settings
    static_directory: Path
    storage_path: Path
    state_root: Path
    preferences: PreferencesService
    active_app_factory: AppFactory
    started_at: datetime
    run_id: str
    activation_token: str
    desktop_token: str
    window_state_store: DesktopWindowStateStore


def prepare_desktop_host(
    *,
    settings: Settings | None = None,
    resources: Path | None = None,
    user_root: Path | None = None,
    app_factory: AppFactory = build_app,
    configure_logging_fn: Callable[[Path], None] = configure_logging,
    hydrate_env_fn: Callable[[], Any] = hydrate_macos_shell_environment,
    preferences_factory: Callable[..., PreferencesService] = create_preferences_service,
    default_app_factory: AppFactory = build_app,
    sync_host_plugin_fn: Callable[..., bool] = sync_host_plugin_async,
) -> DesktopHostContext:
    """Run window-independent initialization shared by PyWebView and sidecar hosts."""
    active_user_root = (user_root or user_data_root()).resolve()
    active_resources = (resources or resource_root()).resolve()
    configure_logging_fn(active_user_root)
    if sys.platform == "darwin" and _is_frozen():
        hydrate_env_fn()
    configured = settings or load_app_settings(
        user_root=active_user_root, resources=active_resources
    )
    static_directory = configured.static.directory
    if not (static_directory / "index.html").is_file():
        raise FileNotFoundError(f"Built web app not found: {static_directory / 'index.html'}")
    storage_path = active_user_root / "webview"
    storage_path.mkdir(parents=True, exist_ok=True)
    state_root = _resolve_state_root(active_user_root, user_root, configured)
    preferences = preferences_factory(configured, user_root=state_root)
    active_app_factory: AppFactory = app_factory
    if app_factory is default_app_factory:

        def _on_agent_install_succeeded(runtime: AgentRuntime) -> bool:
            return sync_host_plugin_fn(
                runtime,
                preferences,
                active_resources,
                active_user_root,
                host_timeout=configured.plugin_sync.host_timeout_seconds,
                command_timeout=configured.plugin_sync.command_timeout_seconds,
            )

        def _desktop_app_factory(**kwargs: Any) -> FastAPI:
            return default_app_factory(
                **kwargs,
                on_agent_install_succeeded=_on_agent_install_succeeded,
            )

        active_app_factory = _desktop_app_factory

    return DesktopHostContext(
        active_user_root=active_user_root,
        active_resources=active_resources,
        configured=configured,
        static_directory=static_directory,
        storage_path=storage_path,
        state_root=state_root,
        preferences=preferences,
        active_app_factory=active_app_factory,
        started_at=datetime.now(UTC),
        run_id=uuid4().hex,
        activation_token=secrets.token_hex(24),
        desktop_token=generate_desktop_token(),
        window_state_store=DesktopWindowStateStore(active_user_root),
    )


def notify_desktop_offline(
    app: FastAPI | None,
    context: DesktopHostContext,
    language: ResolvedLanguage,
    *,
    stop_requested: Callable[[], bool] | None = None,
    publish_fn: Callable[..., None] = _publish_exit_notifications,
) -> None:
    """Publish desktop offline notifications if the database is available."""
    database = DesktopAppServices.from_app(app).database
    if database is None:
        return
    try:
        publish_fn(
            database,
            context.started_at,
            context.run_id,
            native_message(language, "offline"),
            stop_requested,
            timeout_seconds=context.configured.desktop.exit_notification_timeout_seconds,
        )
    except Exception:
        logger.exception("Unable to finish desktop exit notifications")


def register_runtime_host(
    app: FastAPI | None,
    context: DesktopHostContext,
    url: str,
    *,
    on_activate: Callable[[], None],
    plugin_sync_fn: Callable[..., Any] = start_plugin_sync,
) -> None:
    """Mount activation route, publish ``runtime.json``, and start plugin sync."""
    if isinstance(app, FastAPI):
        mount_desktop_activation_route(
            app,
            activation_token=context.activation_token,
            on_activate=on_activate,
        )
    write_runtime_endpoint(
        context.active_user_root,
        url,
        activation_token=context.activation_token,
    )
    plugin_sync_fn(
        context.preferences,
        context.active_resources,
        context.active_user_root,
        host_timeout=context.configured.plugin_sync.host_timeout_seconds,
        command_timeout=context.configured.plugin_sync.command_timeout_seconds,
    )


def cleanup_runtime_endpoint(user_root: Path) -> None:
    """Remove ``runtime.json`` owned by the current process."""
    clear_runtime_endpoint(user_root)
