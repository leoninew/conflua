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


def resolve_channel_room_id(
    connection: HTTPConnection, scope: RepositoryScope[Repositories], channel_id: str
) -> str:
    cached = getattr(connection.state, "resolved_room_id", None)
    if isinstance(cached, str):
        return cached
    with scope.read() as repos:
        room_id = repos.channels.room_id_for_channel(channel_id)
        repos.rooms.room(room_id)
    connection.state.resolved_room_id = room_id
    return room_id


def validate_caller(
    connection: HTTPConnection, scope: RepositoryScope[Repositories], channel_id: str | None
) -> None:
    session_id = connection.headers.get("X-Conflua-Session-Id")
    if session_id and channel_id:
        room_id = connection.path_params.get("room_id") or resolve_channel_room_id(
            connection, scope, channel_id
        )
        member = RoomReader(scope, channel_id=channel_id).member_for_session(room_id, session_id)
        connection.state.caller_member_id = member.id


def get_operation_guard(connection: HTTPConnection) -> OperationGuard:
    return get_http_dependencies(connection).guard


OperationGuardDependency = Annotated[OperationGuard, Depends(get_operation_guard)]


def get_independent_management_scope(connection: HTTPConnection) -> RepositoryScope[Repositories]:
    """Short-lived repository scope for channel management endpoints without caller check."""
    return get_http_dependencies(connection).scope


IndependentManagementScopeDependency = Annotated[
    RepositoryScope[Repositories], Depends(get_independent_management_scope)
]


def get_independent_scope(connection: HTTPConnection) -> RepositoryScope[Repositories]:
    """Short-lived repository scope for RPC-orchestrated endpoints and long-lived streams."""
    scope = get_independent_management_scope(connection)
    validate_caller(connection, scope, get_channel_id(connection))
    return scope


IndependentScopeDependency = Annotated[
    RepositoryScope[Repositories], Depends(get_independent_scope)
]


def get_global_scope(connection: HTTPConnection) -> RepositoryScope[Repositories]:
    """Global repository scope for session-level operations that span channels."""
    return get_http_dependencies(connection).scope


GlobalScopeDependency = Annotated[RepositoryScope[Repositories], Depends(get_global_scope)]


def get_request_management_scope(request: Request) -> RepositoryScope[Repositories]:
    """Request-scoped transaction repository scope for channel management endpoints."""
    transaction = cast(RequestTransaction, request.state.database_transaction)
    return get_http_dependencies(request).request_scope(transaction)


RequestManagementScopeDependency = Annotated[
    RepositoryScope[Repositories], Depends(get_request_management_scope)
]


def get_request_scope(request: Request) -> RepositoryScope[Repositories]:
    scope = get_request_management_scope(request)
    validate_caller(request, scope, get_channel_id(request))
    return scope


RequestScopeDependency = Annotated[RepositoryScope[Repositories], Depends(get_request_scope)]


def get_caller_member_id(request: Request, _scope: RequestScopeDependency) -> str | None:
    caller_member_id = getattr(request.state, "caller_member_id", None)
    return caller_member_id if isinstance(caller_member_id, str) else None


CallerMemberIdDependency = Annotated[str | None, Depends(get_caller_member_id)]


def _resolve_path_room_id(connection: HTTPConnection, scope: RepositoryScope[Repositories]) -> str:
    return resolve_channel_room_id(connection, scope, connection.path_params["channel_id"])


def get_request_room_id(request: Request, scope: RequestScopeDependency) -> str:
    return _resolve_path_room_id(request, scope)


RequestRoomIdDependency = Annotated[str, Depends(get_request_room_id)]


def get_request_management_room_id(
    request: Request, scope: RequestManagementScopeDependency
) -> str:
    return _resolve_path_room_id(request, scope)


RequestManagementRoomIdDependency = Annotated[str, Depends(get_request_management_room_id)]


def get_independent_room_id(connection: HTTPConnection, scope: IndependentScopeDependency) -> str:
    return _resolve_path_room_id(connection, scope)


IndependentRoomIdDependency = Annotated[str, Depends(get_independent_room_id)]


def get_independent_management_room_id(
    connection: HTTPConnection, scope: IndependentManagementScopeDependency
) -> str:
    return _resolve_path_room_id(connection, scope)


IndependentManagementRoomIdDependency = Annotated[str, Depends(get_independent_management_room_id)]


def get_context_service(request: Request, scope: RequestScopeDependency) -> ContextService:
    return ContextService(scope, request.path_params["channel_id"])


ContextServiceDependency = Annotated[ContextService, Depends(get_context_service)]


def get_context_queries(request: Request, scope: RequestScopeDependency) -> ContextQueries:
    return ContextReader(scope, request.path_params["channel_id"])


ContextQueriesDependency = Annotated[ContextQueries, Depends(get_context_queries)]
