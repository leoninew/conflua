from typing import Annotated

from fastapi import APIRouter, Query, Request

from conflua.application.dto.members import (
    ClosedSession,
    CreatedSession,
    CreateSessionRequest,
    RenameSessionRequest,
    SessionBinding,
    SessionSnapshot,
)
from conflua.application.dto.session_models import SessionModelOption, filter_allowed_models
from conflua.domain.rooms.errors import RoomInputError
from conflua.domain.rooms.models import AgentRuntime
from conflua.interfaces.http.members.dependencies import (
    SessionDriverDependency,
    SessionServiceDependency,
)
from conflua.interfaces.http.preferences.dependencies import PreferencesDependency

router = APIRouter(prefix="/session", tags=["session"])


@router.post("", status_code=201)
def create_session(
    request: CreateSessionRequest,
    service: SessionServiceDependency,
) -> CreatedSession:
    return service.create_session(request)


@router.get("/models")
def list_session_models(
    driver: SessionDriverDependency,
    preferences: PreferencesDependency,
    runtime: Annotated[AgentRuntime, Query()] = "codex",
    all: Annotated[bool, Query()] = False,
) -> list[SessionModelOption]:
    models = driver.list_models(runtime=runtime)
    if all:
        return models
    return filter_allowed_models(models, preferences.allowed_models(runtime))


@router.get("/{session_id}")
def get_session(
    session_id: str,
    service: SessionServiceDependency,
    runtime: Annotated[AgentRuntime | None, Query()] = None,
) -> SessionSnapshot:
    return service.session_status(session_id, runtime=runtime)


@router.patch("/{session_id}")
def rename_session(
    session_id: str, request: RenameSessionRequest, service: SessionServiceDependency
) -> SessionSnapshot:
    return service.rename_session(session_id, request.name)


@router.get("/{session_id}/bindings")
def list_session_bindings(
    session_id: str, service: SessionServiceDependency
) -> list[SessionBinding]:
    return service.session_bindings(session_id)


@router.post("/{session_id}/close")
def close_session(
    session_id: str,
    service: SessionServiceDependency,
    request: Request,
) -> ClosedSession:
    if request.query_params:
        raise RoomInputError("关闭会话不接受查询参数", code="validation_error")
    return service.close_session(session_id)
