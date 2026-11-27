import logging
from unittest.mock import Mock

import pytest
from fastapi import FastAPI
from fastapi.testclient import TestClient

from conflua.application.dto.members import CreatedSession, CreateSessionRequest
from conflua.application.errors.members import SessionCloseRejectedError
from conflua.application.members.service import MemberService
from conflua.interfaces.http.exception_handlers import register_exception_handlers
from conflua.interfaces.http.members.dependencies import get_session_service
from conflua.interfaces.http.sessions.routes import router

SESSION_ID = "00000000-0000-4000-8000-000000000001"


@pytest.fixture
def session_api() -> tuple[TestClient, Mock]:
    service = Mock(spec=MemberService)
    app = FastAPI()
    app.state.logger = logging.getLogger(__name__)
    app.include_router(router, prefix="/api")
    app.dependency_overrides[get_session_service] = lambda: service
    register_exception_handlers(app)
    return TestClient(app), service


def test_create_session_serializes_the_confirmed_identity(
    session_api: tuple[TestClient, Mock],
) -> None:
    client, service = session_api
    requested_model = "sub2api/gpt-6.1-terra"
    working_path = "D:/project"
    service.create_session.return_value = CreatedSession(
        id=SESSION_ID,
        provider="sub2api",
        name="Created",
        status="idle",
        model="gpt-6.1-terra",
        cwd=working_path,
        requested_model=requested_model,
    )

    response = client.post("/api/session", json={"model": requested_model, "cwd": working_path})

    assert response.status_code == 201
    payload = response.json()
    assert (payload["id"], payload["requestedModel"], payload["provider"]) == (
        SESSION_ID,
        requested_model,
        "sub2api",
    )
    assert (payload["model"], payload["cwd"]) == ("gpt-6.1-terra", working_path)
    service.create_session.assert_called_once_with(
        CreateSessionRequest(model=requested_model, cwd=working_path)
    )


def test_direct_close_reports_missing_session(session_api: tuple[TestClient, Mock]) -> None:
    client, service = session_api
    service.close_session.side_effect = SessionCloseRejectedError(
        "Codex 中不存在该会话或会话已失效，无需归档",
        session_id=SESSION_ID,
        code="session_not_found",
    )

    response = client.post(f"/api/session/{SESSION_ID}/close")

    assert response.status_code == 409
    assert response.json()["code"] == "session_not_found"
    service.close_session.assert_called_once_with(SESSION_ID)
