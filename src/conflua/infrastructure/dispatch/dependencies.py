import logging
from collections.abc import Callable

from conflua.application.delivery.ports import DeliveryDriver
from conflua.application.delivery.service import DeliveryService
from conflua.application.members.service import MemberService
from conflua.application.members.sessions import SessionDriver
from conflua.domain.rooms.names import DEFAULT_NAME_MAX_LENGTH
from conflua.infrastructure.dispatch.delivery import DeliveryRunner
from conflua.infrastructure.dispatch.lock import SubmitterLock
from conflua.infrastructure.dispatch.presence import MemberPresenceRunner
from conflua.infrastructure.images.files import FileImageStore
from conflua.infrastructure.persistence.dependencies import (
    create_operation_guard,
    create_repository_scope,
)
from conflua.infrastructure.persistence.orm.database import Database


def create_delivery_runner(
    database: Database,
    driver: DeliveryDriver,
    logger: logging.Logger,
    concurrency: int,
    request_presence: Callable[[str], None],
    *,
    name_max_length: int = DEFAULT_NAME_MAX_LENGTH,
) -> DeliveryRunner:
    service = DeliveryService(
        create_repository_scope(database),
        driver,
        logger,
        FileImageStore(database.path.parent / "rooms"),
        request_presence=request_presence,
        name_max_length=name_max_length,
    )
    return DeliveryRunner(
        service,
        SubmitterLock(database.path),
        logger,
        concurrency,
    )


def create_presence_runner(
    database: Database, driver: SessionDriver, logger: logging.Logger
) -> MemberPresenceRunner:
    return MemberPresenceRunner(
        MemberService(create_repository_scope(database), create_operation_guard(database), driver),
        logger,
    )
