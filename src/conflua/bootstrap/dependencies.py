from collections.abc import Callable, Sequence
from typing import cast

from conflua.application.capabilities.ports import CapabilityDriver
from conflua.application.channels.service import ChannelService
from conflua.application.delivery.ports import QueueDriver
from conflua.application.members.sessions import SessionDriver
from conflua.application.persistence import Repositories
from conflua.application.transactions import RepositoryScope
from conflua.bootstrap.settings import LoggingSettings
from conflua.domain.rooms.models import AgentRuntime
from conflua.infrastructure.git.worktrees import GitWorktrees
from conflua.infrastructure.images.files import FileImageStore
from conflua.infrastructure.persistence.dependencies import (
    create_operation_guard,
    create_repository_scope,
)
from conflua.infrastructure.persistence.orm.database import Database
from conflua.infrastructure.persistence.orm.transaction import SQLAlchemyTransaction
from conflua.interfaces.http.dto import HttpDependencies, HttpLogging
from conflua.interfaces.http.transactions import RequestTransaction


def create_http_dependencies(
    database: Database,
    sessions: SessionDriver,
    queue: QueueDriver,
    capabilities: CapabilityDriver,
    logging: LoggingSettings,
    *,
    allowed_models_provider: Callable[[AgentRuntime], Sequence[str]],
) -> HttpDependencies:
    guard = create_operation_guard(database)

    def request_scope(transaction: RequestTransaction) -> RepositoryScope[Repositories]:
        return create_repository_scope(database, cast(SQLAlchemyTransaction, transaction))

    def request_channel_service(transaction: RequestTransaction) -> ChannelService:
        return ChannelService(
            request_scope(transaction),
            guard,
            GitWorktrees(),
            database.path.parent / "worktrees",
        )

    return HttpDependencies(
        request_scope=request_scope,
        request_channel_service=request_channel_service,
        scope=create_repository_scope(database),
        guard=guard,
        session_driver=sessions,
        queue_driver=queue,
        capability_driver=capabilities,
        image_store=FileImageStore(database.path.parent / "rooms"),
        allowed_models_provider=allowed_models_provider,
        logging=HttpLogging(
            body_limit=logging.body.limit,
            request_begin=logging.request.begin,
            request_body=logging.request.body,
            request_end=logging.request.end,
            request_failed=logging.request.failed,
            response_body=logging.response.body,
        ),
    )
