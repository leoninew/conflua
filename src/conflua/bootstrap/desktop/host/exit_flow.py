from __future__ import annotations

import logging
import time
from collections.abc import Callable, Sequence
from datetime import datetime, timedelta
from typing import Any

from fastapi import FastAPI

from conflua.application.desktop.queries import (
    DesktopActiveSessionReader,
    DesktopExitNotificationReader,
)
from conflua.application.desktop.service import (
    DesktopExitNotificationService,
    DesktopExitSessionService,
)
from conflua.application.dto.desktop import DesktopExitSessionFailure
from conflua.application.messages.service import MessageService
from conflua.application.rooms.queries import RoomReader
from conflua.bootstrap.desktop.host.server import DesktopAppServices
from conflua.infrastructure.persistence.dependencies import Database, create_repository_scope

logger = logging.getLogger("conflua.desktop")
EXIT_NOTIFICATION_SUBMISSION_TIMEOUT_SECONDS = 5


def _active_exit_session_ids(app: FastAPI | None) -> list[str]:
    services = DesktopAppServices.from_app(app)
    bound_ids = (
        DesktopActiveSessionReader(create_repository_scope(services.database)).active_session_ids()
        if services.database is not None
        else []
    )
    managed_ids = (
        services.runtime_router.active_managed_session_ids() if services.runtime_router else []
    )
    return list(dict.fromkeys([*bound_ids, *managed_ids]))


def _desktop_exit_session_service(app: FastAPI | None) -> DesktopExitSessionService:
    services = DesktopAppServices.from_app(app)
    dependencies = services.http_dependencies
    if (
        services.database is None
        or dependencies is None
        or dependencies.guard is None
        or dependencies.session_driver is None
    ):
        raise RuntimeError("Desktop exit session service is unavailable")
    scope = create_repository_scope(services.database)
    managed_ids = (
        services.runtime_router.active_managed_session_ids
        if services.runtime_router is not None
        else None
    )
    return DesktopExitSessionService(
        DesktopActiveSessionReader(scope),
        scope,
        dependencies.guard,
        dependencies.session_driver,
        logger,
        managed_ids,
        observation_checkpoint=timedelta(seconds=services.observation_checkpoint_seconds),
    )


def _publish_exit_notifications(
    database: Database,
    started_at: datetime,
    run_id: str,
    content: str,
    stop_requested: Callable[[], bool] | None = None,
    *,
    timeout_seconds: float = EXIT_NOTIFICATION_SUBMISSION_TIMEOUT_SECONDS,
) -> None:
    scope = create_repository_scope(database)
    service = DesktopExitNotificationService(
        DesktopExitNotificationReader(scope), MessageService(scope), logger
    )
    remaining = list(service.publish(started_at=started_at, run_id=run_id, content=content))
    queries = RoomReader(scope)
    deadline = time.monotonic() + timeout_seconds
    while remaining:
        for item in remaining[:]:
            try:
                saved = queries.for_channel(item.channel_id).message(item.room_id, item.message.id)
            except Exception:
                logger.exception(
                    "Unable to observe desktop exit notification room=%s message=%s",
                    item.room_id,
                    item.message.id,
                )
                remaining.remove(item)
                continue
            if all(delivery.status != "pending" for delivery in saved.deliveries):
                remaining.remove(item)
        if not remaining:
            return
        if (stop_requested is not None and stop_requested()) or time.monotonic() >= deadline:
            logger.warning(
                "Discarding unclaimed desktop exit notifications: %s",
                [(item.room_id, item.message.id) for item in remaining],
            )
            try:
                service.discard_pending(remaining)
            except Exception:
                logger.exception("Unable to discard unclaimed desktop exit notifications")
            return
        time.sleep(0.05)


def _serialize_exit_failures(failures: Sequence[DesktopExitSessionFailure]) -> list[dict[str, Any]]:
    return [
        {
            "sessionId": failure.session_id,
            "code": failure.code,
            "status": failure.status,
            "bindings": [],
        }
        for failure in failures
    ]
