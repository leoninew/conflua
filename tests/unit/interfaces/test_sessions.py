import logging
from unittest.mock import Mock

import pytest
from fastapi import FastAPI
from fastapi.testclient import TestClient

from conflua.application.dto.members import CreatedSession, CreateSessionRequest, SessionSnapshot
from conflua.application.errors.members import (
    CodexUnavailableError,
    SessionCloseRejectedError,
    SessionNotFoundError,
    SessionRenameRejectedError,
    SessionRenameUnsupportedError,
)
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


def test_rename_session_returns_snapshot(session_api: tuple[TestClient, Mock]) -> None:
    client, service = session_api
    snapshot = SessionSnapshot(
        id=SESSION_ID,
        provider="codex",
        name="New title",
        status="idle",
        archived=False,
        cwd="D:/project",
        usable=True,
    )
    service.rename_session.return_value = snapshot
    response = client.patch(f"/api/session/{SESSION_ID}", json={"name": snapshot.name})

    assert response.status_code == 200
    assert response.json() == snapshot.model_dump(mode="json", by_alias=True)
    assert response.json()["canRename"] is True
    service.rename_session.assert_called_once_with(SESSION_ID, "New title")


@pytest.mark.parametrize(
    ("failure", "status", "code"),
    [
        (SessionRenameUnsupportedError(), 400, "session_rename_unsupported"),
        (SessionRenameRejectedError("会话已归档，无法修改名称"), 409, "session_rename_rejected"),
        (SessionNotFoundError(), 404, "session_not_found"),
        (CodexUnavailableError(), 503, "codex_daemon_unavailable"),
    ],
)
def test_rename_session_keeps_error_code_and_request_id(
    session_api: tuple[TestClient, Mock], failure: Exception, status: int, code: str
) -> None:
    client, service = session_api
    service.rename_session.side_effect = failure
    response = client.patch(
        f"/api/session/{SESSION_ID}", json={"name": "New title"}, headers={"X-Request-Id": "rename"}
    )

    assert response.status_code == status
    assert response.json()["code"] == code
    assert response.json()["requestId"] == response.headers["X-Request-Id"] == "rename"
