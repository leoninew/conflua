import argparse

import uvicorn
from fastapi import FastAPI

from conflua.bootstrap.config import load_settings
from conflua.bootstrap.http import build_app
from conflua.bootstrap.logging import configure_logging
from conflua.bootstrap.paths import resource_root, user_data_root
from conflua.bootstrap.plugin_sync import start_plugin_sync, sync_host_plugin_async
from conflua.bootstrap.preferences import create_preferences_service
from conflua.bootstrap.reload import run_development
from conflua.bootstrap.settings import ServerSettings, Settings
from conflua.domain.rooms.models import AgentRuntime


def _start_server_plugin_sync(settings: Settings) -> None:
    preferences = create_preferences_service(settings)
    start_plugin_sync(
        preferences,
        resource_root().resolve(),
        user_data_root().resolve(),
        host_timeout=settings.plugin_sync.host_timeout_seconds,
        command_timeout=settings.plugin_sync.command_timeout_seconds,
    )


def create_server_app() -> FastAPI:
    configure_logging()
    settings = load_settings()
    preferences = create_preferences_service(settings)
    active_resources = resource_root().resolve()
    active_user_root = user_data_root().resolve()

    def _on_agent_install_succeeded(runtime: AgentRuntime) -> bool:
        return sync_host_plugin_async(
            runtime,
            preferences,
            active_resources,
            active_user_root,
            host_timeout=settings.plugin_sync.host_timeout_seconds,
            command_timeout=settings.plugin_sync.command_timeout_seconds,
        )

    return build_app(
        settings=settings,
        preferences_service=preferences,
        on_agent_install_succeeded=_on_agent_install_succeeded,
        enable_local_remote_access=True,
    )


def main() -> None:
    parser = argparse.ArgumentParser(description="Run the Conflua API service.")
    parser.add_argument("--host")
    parser.add_argument("--port", type=int)
    parser.add_argument("--reload", action="store_true", default=None)
    args = parser.parse_args()
    configure_logging(include_files=False)
    settings = load_settings()
    server = ServerSettings.model_validate(
        {
            **settings.server.model_dump(),
            **{name: value for name, value in vars(args).items() if value is not None},
        }
    )
    _start_server_plugin_sync(settings)
    if server.reload:
        run_development(server, settings.profile)
        return
    uvicorn.run(
        "conflua.server:create_server_app",
        host=server.host,
        port=server.port,
        timeout_graceful_shutdown=server.shutdown_grace_seconds,
        reload=server.reload,
        factory=True,
        # Windows Proactor socket resets can prevent Server.wait_closed() from finishing.
        loop="asyncio:SelectorEventLoop",
        access_log=False,
        log_config=None,
    )


if __name__ == "__main__":
    main()
