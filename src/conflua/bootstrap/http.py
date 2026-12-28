import asyncio
import logging
from collections.abc import AsyncIterator, Callable, Sequence
from contextlib import AbstractAsyncContextManager, asynccontextmanager
from pathlib import Path

from fastapi import FastAPI
from starlette.concurrency import run_in_threadpool

from conflua.application.agent_setup.service import AgentSetupService
from conflua.application.capabilities.ports import CapabilityDriver
from conflua.application.delivery.ports import DeliveryDriver
from conflua.application.dto.preferences import (
    ANTIGRAVITY_COMMAND_ARGS,
    CODEX_COMMAND_ARGS,
    DEFAULT_ANTIGRAVITY_PATH,
    DEFAULT_CODEX_PATH,
)
from conflua.application.members.sessions import SessionDriver
from conflua.application.preferences.service import PreferencesService
from conflua.application.read_cursors.service import ReadCursorsService
from conflua.application.runtimes.ports import TerminalEventSupport
from conflua.application.terminal.service import SessionTerminalService
from conflua.application.ui_order.service import UiOrderService
from conflua.bootstrap.config import load_settings
from conflua.bootstrap.dependencies import (
    create_agent_setup_service,
    create_http_dependencies,
    create_terminal_service,
)
from conflua.bootstrap.paths import (
    LocalStoragePaths,
    ensure_writable_directory,
    user_data_root,
)
from conflua.bootstrap.preferences import create_preferences_service
from conflua.bootstrap.read_cursors import create_read_cursors_service
from conflua.bootstrap.remote_access import (
    DesktopRemoteAccessRuntime,
    create_desktop_remote_access,
    mount_remote_peers,
)
from conflua.bootstrap.settings import Settings
from conflua.bootstrap.storage import open_database
from conflua.bootstrap.ui_order import create_ui_order_service
from conflua.domain.identifiers import configure_tsid_node
from conflua.domain.rooms.models import AgentRuntime
from conflua.infrastructure.antigravity.dependencies import create_antigravity_adapter
from conflua.infrastructure.claude.dependencies import create_claude_adapter
from conflua.infrastructure.codex.dependencies import CodexDriver, create_codex_driver
from conflua.infrastructure.dispatch.delivery import DeliveryRunner
from conflua.infrastructure.dispatch.dependencies import (
    create_delivery_runner,
    create_presence_runner,
)
from conflua.infrastructure.dispatch.presence import MemberPresenceRunner
from conflua.infrastructure.grok.dependencies import create_grok_adapter
from conflua.infrastructure.images.dependencies import resolve_local_image_directory
from conflua.infrastructure.persistence.dependencies import (
    Database,
    create_operation_guard,
    create_repository_scope,
)
from conflua.infrastructure.preferences.dependencies import FilePreferencesStore
from conflua.infrastructure.runtimes.dependencies import RuntimeRouter, create_runtime_router
from conflua.interfaces.http.exception_handlers import (
    register_exception_handlers,
    unexpected_exception_handler,
)
from conflua.interfaces.http.local_remote_access import router as local_remote_access_router
from conflua.interfaces.http.middleware import (
    RequestLoggingMiddleware,
    RequestTransactionMiddleware,
)
from conflua.interfaces.http.routes import api_router
from conflua.interfaces.http.static_files import mount_static_files


def _local_server_url(host: str, port: int) -> str:
    normalized = host.strip()
    if normalized in {"", "0.0.0.0", "::", "[::]"}:
        normalized = "127.0.0.1"
    elif ":" in normalized and not normalized.startswith("["):
        normalized = f"[{normalized}]"
    return f"http://{normalized}:{port}"


def create_app(
    logger: logging.Logger,
    *,
    settings: Settings | None = None,
    static_directory: Path | None = None,
    database: Database | None = None,
    session_driver: SessionDriver | None = None,
    queue_driver: DeliveryDriver | None = None,
    capability_driver: CapabilityDriver | None = None,
    preferences_service: PreferencesService | None = None,
    ui_order_service: UiOrderService | None = None,
    read_cursors_service: ReadCursorsService | None = None,
    agent_setup_service: AgentSetupService | None = None,
    on_agent_install_succeeded: Callable[[AgentRuntime], bool] | None = None,
    terminal_service: SessionTerminalService | None = None,
    enable_local_remote_access: bool = False,
    remote_user_root: Path | None = None,
) -> FastAPI:
    configured = settings if settings is not None else load_settings()
    configure_tsid_node(configured.database.tsid_node)
    owned = database is None
    active_database = database if database is not None else open_database(configured.database)
    try:
        return _configure_app(
            logger,
            configured,
            active_database,
            owned=owned,
            static_directory=static_directory,
            session_driver=session_driver,
            queue_driver=queue_driver,
            capability_driver=capability_driver,
            preferences_service=preferences_service,
            ui_order_service=ui_order_service,
            read_cursors_service=read_cursors_service,
            agent_setup_service=agent_setup_service,
            on_agent_install_succeeded=on_agent_install_succeeded,
            terminal_service=terminal_service,
            enable_local_remote_access=enable_local_remote_access,
            remote_user_root=remote_user_root,
        )
    except BaseException:
        if owned:
            active_database.close()
        raise


def _build_runtime_drivers(
    configured: Settings,
    database: Database,
    preferences: PreferencesService,
    *,
    terminal_service: SessionTerminalService | None,
) -> tuple[RuntimeRouter, SessionTerminalService | None]:
    app_config = configured.to_app_config()
    lookup_scope = create_repository_scope(database)
    server_url = _local_server_url(configured.server.host, configured.server.port)

    def lookup_runtime(session_id: str) -> AgentRuntime | None:
        with lookup_scope.read() as repos:
            return repos.members.session_runtime(session_id)

    def lookup_runtimes(session_ids: Sequence[str]) -> dict[str, AgentRuntime]:
        with lookup_scope.read() as repos:
            return repos.members.session_runtimes(session_ids)

    codex_driver = create_codex_driver(
        [DEFAULT_CODEX_PATH, *CODEX_COMMAND_ARGS],
        configured.codex.rpc_timeout,
        config_provider=preferences.codex_config,
        persistent=True,
        session_name_max_length=configured.session.name_max_length,
    )
    antigravity_adapter = create_antigravity_adapter(
        [DEFAULT_ANTIGRAVITY_PATH, *ANTIGRAVITY_COMMAND_ARGS],
        configured.antigravity.rpc_timeout,
        conflua_url=server_url,
        config_provider=preferences.antigravity_config,
        model_cache_ttl_seconds=configured.antigravity.model_cache_ttl_seconds,
    )
    grok_adapter = create_grok_adapter(
        conflua_url=server_url,
        config_provider=preferences.grok_config,
        model_cache_ttl_seconds=configured.grok.model_cache_ttl_seconds,
    )
    claude_adapter = create_claude_adapter(
        conflua_url=server_url,
        config_provider=preferences.claude_config,
        cache_ttl_seconds=configured.claude.cache_ttl_seconds,
        config_dir=configured.claude.resolved_config_dir(),
    )
    if (
        terminal_service is None
        and isinstance(codex_driver, CodexDriver)
        and isinstance(antigravity_adapter, TerminalEventSupport)
    ):
        terminal_service = create_terminal_service(
            lookup_scope,
            codex_driver,
            {
                "antigravity": antigravity_adapter,
                "grok": grok_adapter,
                "claude": claude_adapter,
            },
            terminal=app_config.terminal,
        )
    runtime_router = create_runtime_router(
        {
            "codex": codex_driver,
            "antigravity": antigravity_adapter,
            "grok": grok_adapter,
            "claude": claude_adapter,
        },
        runtime_lookup=lookup_runtime,
        batch_runtime_lookup=lookup_runtimes,
    )
    return runtime_router, terminal_service


def _build_lifespan(
    *,
    delivery_runner: DeliveryRunner,
    presence_runner: MemberPresenceRunner,
    agent_setup: AgentSetupService,
    terminal_service: SessionTerminalService | None,
    runtime_router: RuntimeRouter | None,
    database: Database,
    owned: bool,
) -> Callable[[FastAPI], AbstractAsyncContextManager[None]]:
    @asynccontextmanager
    async def lifespan(app: FastAPI) -> AsyncIterator[None]:
        remote_runtime: DesktopRemoteAccessRuntime | None = getattr(
            app.state, "remote_access_runtime", None
        )
        try:
            delivery_runner.start()
            try:
                presence_runner.start()
                try:
                    if remote_runtime is not None:
                        if remote_runtime.tunnel is not None:
                            remote_runtime.tunnel.attach_loop(asyncio.get_running_loop())
                        remote_runtime.start()
                    try:
                        yield
                    finally:
                        if remote_runtime is not None:
                            await remote_runtime.close_async()
                            await run_in_threadpool(remote_runtime.close)
                finally:
                    await run_in_threadpool(presence_runner.close)
            finally:
                await run_in_threadpool(delivery_runner.close)
        finally:
            try:
                await run_in_threadpool(agent_setup.close)
            finally:
                try:
                    if terminal_service is not None:
                        await run_in_threadpool(terminal_service.close_all)
                finally:
                    try:
                        if runtime_router is not None:
                            await run_in_threadpool(runtime_router.close)
                    finally:
                        if owned:
                            await run_in_threadpool(database.close)

    return lifespan


def _configure_remote_access(
    app: FastAPI,
    configured: Settings,
    preferences: PreferencesService,
    *,
    enable_local_remote_access: bool,
    remote_user_root: Path | None,
) -> DesktopRemoteAccessRuntime | None:
    if not enable_local_remote_access:
        return None
    effective_remote_root = (
        remote_user_root.resolve()
        if remote_user_root is not None
        else (
            configured.data.directory.resolve()
            if configured.profile == "debug"
            else user_data_root().resolve()
        )
    )
    mount_remote_peers(app, effective_remote_root)
    if not configured.remote_access.visible:
        return None
    remote_runtime = create_desktop_remote_access(
        app=app,
        loop=None,
        user_root=effective_remote_root,
        settings=configured,
        preferences_store=(
            preferences.store if isinstance(preferences.store, FilePreferencesStore) else None
        ),
    )
    app.state.local_remote_access = remote_runtime.bridge
    app.state.remote_access_runtime = remote_runtime
    return remote_runtime


def _configure_app(
    logger: logging.Logger,
    configured: Settings,
    database: Database,
    *,
    owned: bool,
    static_directory: Path | None,
    session_driver: SessionDriver | None,
    queue_driver: DeliveryDriver | None,
    capability_driver: CapabilityDriver | None,
    preferences_service: PreferencesService | None,
    ui_order_service: UiOrderService | None,
    read_cursors_service: ReadCursorsService | None,
    agent_setup_service: AgentSetupService | None,
    on_agent_install_succeeded: Callable[[AgentRuntime], bool] | None,
    terminal_service: SessionTerminalService | None,
    enable_local_remote_access: bool,
    remote_user_root: Path | None,
) -> FastAPI:
    app_config = configured.to_app_config()
    preferences = (
        preferences_service
        if preferences_service is not None
        else create_preferences_service(configured)
    )
    ui_order_root = (
        remote_user_root.resolve()
        if remote_user_root is not None
        else (
            preferences.store.path.parent
            if isinstance(preferences.store, FilePreferencesStore)
            else None
        )
    )
    ui_order = (
        ui_order_service
        if ui_order_service is not None
        else create_ui_order_service(configured, user_root=ui_order_root)
    )
    read_cursors = (
        read_cursors_service
        if read_cursors_service is not None
        else create_read_cursors_service(configured, user_root=ui_order_root)
    )
    agent_setup = (
        agent_setup_service
        if agent_setup_service is not None
        else create_agent_setup_service(
            preferences, on_install_succeeded=on_agent_install_succeeded
        )
    )
    runtime_router: RuntimeRouter | None = None
    if session_driver is None or queue_driver is None or capability_driver is None:
        runtime_router, terminal_service = _build_runtime_drivers(
            configured,
            database,
            preferences,
            terminal_service=terminal_service,
        )

    sessions = session_driver if session_driver is not None else runtime_router
    queue = queue_driver if queue_driver is not None else runtime_router
    capabilities = capability_driver if capability_driver is not None else runtime_router
    assert sessions is not None and queue is not None and capabilities is not None

    paths = LocalStoragePaths.resolve(configured.data.directory)
    paths.prepare()
    image_directory = resolve_local_image_directory(paths.rooms, app_config.images)
    if image_directory != paths.rooms:
        ensure_writable_directory(image_directory, label="Local image directory")
    guard = create_operation_guard(paths.locks)
    presence_runner = create_presence_runner(
        database, sessions, logger, guard=guard, dispatch=app_config.dispatch
    )
    if runtime_router is not None:
        runtime_router.set_activity_callback(presence_runner.request_refresh)
        runtime_router.set_reconnect_callback(presence_runner.request_full_refresh)
    delivery_runner = create_delivery_runner(
        database,
        queue,
        logger,
        configured.codex.queue_concurrency,
        presence_runner.request_refresh,
        rooms_directory=paths.rooms,
        dispatch_target=paths.dispatch_target,
        name_max_length=configured.session.name_max_length,
        image_max_bytes=app_config.limits.image_max_bytes,
        image_config=app_config.images,
        dispatch=app_config.dispatch,
    )

    app = FastAPI(
        title="Conflua",
        lifespan=_build_lifespan(
            delivery_runner=delivery_runner,
            presence_runner=presence_runner,
            agent_setup=agent_setup,
            terminal_service=terminal_service,
            runtime_router=runtime_router,
            database=database,
            owned=owned,
        ),
    )
    remote_runtime = _configure_remote_access(
        app,
        configured,
        preferences,
        enable_local_remote_access=enable_local_remote_access,
        remote_user_root=remote_user_root,
    )
    app.state.logger = logger
    app.state.config = app_config
    app.state.database = database
    app.state.preferences = preferences
    app.state.ui_order = ui_order
    app.state.read_cursors = read_cursors
    app.state.agent_setup = agent_setup
    app.state.runtime_router = runtime_router
    app.state.http_dependencies = create_http_dependencies(
        database,
        sessions,
        queue,
        capabilities,
        configured.logging,
        paths=paths,
        guard=guard,
        allowed_models_provider=preferences.allowed_models,
        preferences=preferences,
        ui_order=ui_order,
        read_cursors=read_cursors,
        agent_setup=agent_setup,
        terminal_service=terminal_service,
        session_name_max_length=configured.session.name_max_length,
        config=app_config,
    )
    app.state.delivery_runner = delivery_runner
    app.state.presence_runner = presence_runner
    app.add_middleware(
        RequestTransactionMiddleware, transaction_factory=database.request_transaction
    )
    app.add_middleware(RequestLoggingMiddleware, exception_handler=unexpected_exception_handler)
    register_exception_handlers(app)
    app.include_router(api_router)
    if remote_runtime is not None:
        app.include_router(local_remote_access_router)
    mount_static_files(app, directory=static_directory or configured.static.directory)
    return app


def build_app(
    *,
    settings: Settings | None = None,
    static_directory: Path | None = None,
    database: Database | None = None,
    session_driver: SessionDriver | None = None,
    queue_driver: DeliveryDriver | None = None,
    capability_driver: CapabilityDriver | None = None,
    preferences_service: PreferencesService | None = None,
    ui_order_service: UiOrderService | None = None,
    read_cursors_service: ReadCursorsService | None = None,
    agent_setup_service: AgentSetupService | None = None,
    on_agent_install_succeeded: Callable[[AgentRuntime], bool] | None = None,
    terminal_service: SessionTerminalService | None = None,
    enable_local_remote_access: bool = False,
    remote_user_root: Path | None = None,
) -> FastAPI:
    return create_app(
        logging.getLogger("conflua.http"),
        settings=settings,
        static_directory=static_directory,
        database=database,
        session_driver=session_driver,
        queue_driver=queue_driver,
        capability_driver=capability_driver,
        preferences_service=preferences_service,
        ui_order_service=ui_order_service,
        read_cursors_service=read_cursors_service,
        agent_setup_service=agent_setup_service,
        on_agent_install_succeeded=on_agent_install_succeeded,
        terminal_service=terminal_service,
        enable_local_remote_access=enable_local_remote_access,
        remote_user_root=remote_user_root,
    )
