import logging
from collections.abc import Callable
from datetime import timedelta
from pathlib import Path

from conflua.application.config import DispatchConfig, ImageStorageConfig
from conflua.application.delivery.ports import DeliveryDriver
from conflua.application.delivery.service import DeliveryService
from conflua.application.members.service import MemberService
from conflua.application.members.sessions import SessionDriver
from conflua.application.transactions import OperationGuard
from conflua.domain.rooms.names import DEFAULT_NAME_MAX_LENGTH
from conflua.infrastructure.dispatch.delivery import DeliveryRunner
from conflua.infrastructure.dispatch.lock import (
    DispatchLock,
    PostgresDispatchLease,
    SubmitterLock,
)
from conflua.infrastructure.dispatch.presence import MemberPresenceRunner
from conflua.infrastructure.images.dependencies import create_image_store
from conflua.infrastructure.persistence.dependencies import create_repository_scope
from conflua.infrastructure.persistence.orm.database import Database


def create_delivery_runner(
    database: Database,
    driver: DeliveryDriver,
    logger: logging.Logger,
    concurrency: int,
    request_presence: Callable[[str], None],
    *,
    rooms_directory: Path,
    dispatch_target: Path,
    name_max_length: int = DEFAULT_NAME_MAX_LENGTH,
    image_max_bytes: int | None = None,
    image_config: ImageStorageConfig | None = None,
    dispatch: DispatchConfig | None = None,
) -> DeliveryRunner:
    active_dispatch = dispatch or DispatchConfig()
    images = create_image_store(rooms_directory, config=image_config, max_bytes=image_max_bytes)
    service = DeliveryService(
        create_repository_scope(database),
        driver,
        logger,
        images,
        request_presence=request_presence,
        name_max_length=name_max_length,
        retry_base_seconds=active_dispatch.retry_base_seconds,
        retry_max_seconds=active_dispatch.retry_max_seconds,
    )
    is_postgresql = database.engine.dialect.name == "postgresql"
    lock: DispatchLock = (
        PostgresDispatchLease(database.engine, database.postgresql_schema, logger=logger)
        if is_postgresql
        else SubmitterLock(dispatch_target)
    )
    return DeliveryRunner(
        service,
        lock,
        logger,
        concurrency,
        lock_verify_interval=10.0 if is_postgresql else 30.0,
    )


def create_presence_runner(
    database: Database,
    driver: SessionDriver,
    logger: logging.Logger,
    *,
    guard: OperationGuard,
    dispatch: DispatchConfig | None = None,
) -> MemberPresenceRunner:
    active_dispatch = dispatch or DispatchConfig()
    return MemberPresenceRunner(
        MemberService(
            create_repository_scope(database),
            guard,
            driver,
            observation_checkpoint=timedelta(
                seconds=active_dispatch.observation_checkpoint_seconds
            ),
        ),
        logger,
        interval=active_dispatch.presence_interval_seconds,
    )
