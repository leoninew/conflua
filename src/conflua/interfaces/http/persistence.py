from typing import Annotated, cast

from fastapi import Depends, Request
from starlette.requests import HTTPConnection

from conflua.application.context.ports import ContextQueries
from conflua.application.context.queries import ContextReader
from conflua.application.context.service import ContextService
from conflua.application.persistence import Repositories
from conflua.application.rooms.queries import RoomReader
from conflua.application.transactions import OperationGuard, RepositoryScope
from conflua.interfaces.http.dependencies import get_http_dependencies
from conflua.interfaces.http.transactions import RequestTransaction


def get_channel_id(connection: HTTPConnection) -> str | None:
    return connection.path_params.get("channel_id")


ChannelIdDependency = Annotated[str | None, Depends(get_channel_id)]


def validate_caller(
    connection: HTTPConnection, scope: RepositoryScope[Repositories], channel_id: str | None
) -> None:
    session_id = connection.headers.get("X-Conflua-Session-Id")
    room_id = connection.path_params.get("room_id")
    if session_id and room_id and channel_id:
        RoomReader(scope, channel_id=channel_id).member_for_session(room_id, session_id)


def get_operation_guard(connection: HTTPConnection) -> OperationGuard:
    return get_http_dependencies(connection).guard


OperationGuardDependency = Annotated[OperationGuard, Depends(get_operation_guard)]


def get_independent_scope(connection: HTTPConnection) -> RepositoryScope[Repositories]:
    """Short-lived repository scope for RPC-orchestrated endpoints and long-lived streams."""
    scope = get_http_dependencies(connection).scope
    validate_caller(connection, scope, get_channel_id(connection))
    return scope


IndependentScopeDependency = Annotated[
    RepositoryScope[Repositories], Depends(get_independent_scope)
]


def get_global_scope(connection: HTTPConnection) -> RepositoryScope[Repositories]:
    """Global repository scope for session-level operations that span channels."""
    return get_http_dependencies(connection).scope


GlobalScopeDependency = Annotated[RepositoryScope[Repositories], Depends(get_global_scope)]


def get_request_scope(request: Request) -> RepositoryScope[Repositories]:
    transaction = cast(RequestTransaction, request.state.database_transaction)
    scope = get_http_dependencies(request).request_scope(transaction)
    validate_caller(request, scope, get_channel_id(request))
    return scope


RequestScopeDependency = Annotated[RepositoryScope[Repositories], Depends(get_request_scope)]


def get_context_service(request: Request, scope: RequestScopeDependency) -> ContextService:
    return ContextService(scope, request.path_params["channel_id"])


ContextServiceDependency = Annotated[ContextService, Depends(get_context_service)]


def get_context_queries(request: Request, scope: RequestScopeDependency) -> ContextQueries:
    return ContextReader(scope, request.path_params["channel_id"])


ContextQueriesDependency = Annotated[ContextQueries, Depends(get_context_queries)]
