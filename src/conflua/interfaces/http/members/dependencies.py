from typing import Annotated

from fastapi import Depends
from starlette.requests import HTTPConnection

from conflua.application.members.groups import MemberGroupService
from conflua.application.members.service import MemberService
from conflua.application.members.sessions import SessionDriver
from conflua.domain.rooms.names import DEFAULT_SESSION_NAME_MAX_LENGTH
from conflua.interfaces.http.dependencies import SessionConfigDependency, get_http_dependencies
from conflua.interfaces.http.persistence import (
    ChannelIdDependency,
    GlobalScopeDependency,
    IndependentManagementScopeDependency,
    OperationGuardDependency,
    RequestManagementScopeDependency,
)


def get_session_driver(connection: HTTPConnection) -> SessionDriver:
    return get_http_dependencies(connection).session_driver


SessionDriverDependency = Annotated[SessionDriver, Depends(get_session_driver)]


def get_session_name_max_length(session: SessionConfigDependency) -> int:
    return session.name_max_length


SessionNameMaxLengthDependency = Annotated[int, Depends(get_session_name_max_length)]


def get_member_service(
    connection: HTTPConnection,
    scope: IndependentManagementScopeDependency,
    guard: OperationGuardDependency,
    driver: SessionDriverDependency,
    channel_id: ChannelIdDependency,
    session_name_max_length: SessionNameMaxLengthDependency = DEFAULT_SESSION_NAME_MAX_LENGTH,
) -> MemberService:
    http_dependencies = get_http_dependencies(connection)
    return MemberService(
        scope,
        guard,
        driver,
        channel_id=channel_id,
        allowed_models_provider=getattr(http_dependencies, "allowed_models_provider", None),
        session_name_max_length=session_name_max_length,
        repository_resolver=getattr(http_dependencies, "repository_resolver", None),
    )


MemberServiceDependency = Annotated[MemberService, Depends(get_member_service)]


def get_session_service(
    scope: GlobalScopeDependency,
    guard: OperationGuardDependency,
    driver: SessionDriverDependency,
    session_name_max_length: SessionNameMaxLengthDependency = DEFAULT_SESSION_NAME_MAX_LENGTH,
) -> MemberService:
    return MemberService(scope, guard, driver, session_name_max_length=session_name_max_length)


SessionServiceDependency = Annotated[MemberService, Depends(get_session_service)]


def get_member_group_service(
    scope: RequestManagementScopeDependency,
    guard: OperationGuardDependency,
    channel_id: ChannelIdDependency,
) -> MemberGroupService:
    return MemberGroupService(scope, guard, channel_id=channel_id)


MemberGroupServiceDependency = Annotated[MemberGroupService, Depends(get_member_group_service)]
