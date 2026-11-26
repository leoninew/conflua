import logging
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager
from pathlib import Path

from fastapi import FastAPI
from starlette.concurrency import run_in_threadpool

from conflua.application.capabilities.ports import CapabilityDriver
from conflua.application.delivery.ports import DeliveryDriver
from conflua.application.members.sessions import SessionDriver
from conflua.application.preferences.service import PreferencesService
from conflua.bootstrap.config import load_settings
from conflua.bootstrap.dependencies import create_http_dependencies
from conflua.bootstrap.preferences import create_preferences_service
from conflua.bootstrap.settings import Settings
from conflua.infrastructure.codex.dependencies import (
    create_capability_driver,
    create_queue_driver,
    create_session_driver,
)
from conflua.infrastructure.dispatch.dependencies import (
    create_delivery_runner,
    create_presence_runner,
)
from conflua.infrastructure.persistence.dependencies import create_database
from conflua.infrastructure.persistence.orm.database import Database
from conflua.interfaces.http.exception_handlers import (
    register_exception_handlers,
    unexpected_exception_handler,
)
from conflua.interfaces.http.middleware import (
    RequestLoggingMiddleware,
    RequestTransactionMiddleware,
)
from conflua.interfaces.http.routes import api_router
from conflua.interfaces.http.static_files import mount_static_files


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
) -> FastAPI:
    configured = settings if settings is not None else load_settings()
    owned = database is None
    active_database = (
        database if database is not None else create_database(configured.database.path)
    )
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
        )
    except BaseException:
        if owned:
            active_database.close()
        raise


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
) -> FastAPI:
    codex = configured.codex
    sessions = (
        session_driver
        if session_driver is not None
        else create_session_driver(codex.command, codex.rpc_timeout)
    )
    queue = (
        queue_driver
        if queue_driver is not None
        else create_queue_driver(codex.command, codex.rpc_timeout)
    )
    presence_runner = create_presence_runner(database, sessions, logger)
    delivery_runner = create_delivery_runner(
        database, queue, logger, codex.queue_concurrency, presence_runner.request_refresh
    )

    @asynccontextmanager
    async def lifespan(app: FastAPI) -> AsyncIterator[None]:
        try:
            delivery_runner.start()
            try:
                presence_runner.start()
                try:
                    yield
                finally:
                    await run_in_threadpool(presence_runner.close)
            finally:
                await run_in_threadpool(delivery_runner.close)
        finally:
            if owned:
                await run_in_threadpool(database.close)

    app = FastAPI(title="Conflua", lifespan=lifespan)
    app.state.logger = logger
    app.state.database = database
    app.state.preferences = (
        preferences_service
        if preferences_service is not None
        else create_preferences_service(configured)
    )
    capabilities = (
        capability_driver
        if capability_driver is not None
        else create_capability_driver(codex.command, codex.rpc_timeout)
    )
    app.state.http_dependencies = create_http_dependencies(
        database, sessions, queue, capabilities, configured.logging
    )
    app.state.delivery_runner = delivery_runner
    app.state.presence_runner = presence_runner
    app.add_middleware(
        RequestTransactionMiddleware, transaction_factory=database.request_transaction
    )
    app.add_middleware(RequestLoggingMiddleware, exception_handler=unexpected_exception_handler)
    register_exception_handlers(app)
    app.include_router(api_router)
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
    )
