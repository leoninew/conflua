from fastapi import APIRouter, Request

from conflua.application.dto.members import (
    ClosedSession,
    CreatedSession,
    CreateSessionRequest,
    SessionBinding,
    SessionSnapshot,
)
from conflua.application.dto.session_models import SessionModelOption
from conflua.domain.rooms.errors import RoomInputError
from conflua.interfaces.http.members.dependencies import (
    SessionDriverDependency,
    SessionServiceDependency,
)

router = APIRouter(prefix="/session", tags=["session"])


@router.post("", status_code=201)
def create_session(
    request: CreateSessionRequest,
    service: SessionServiceDependency,
) -> CreatedSession:
    return service.create_session(request)


@router.get("/models")
def list_session_models(driver: SessionDriverDependency) -> list[SessionModelOption]:
    return driver.list_models()


@router.get("/{session_id}")
def get_session(session_id: str, service: SessionServiceDependency) -> SessionSnapshot:
    return service.session_status(session_id)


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
