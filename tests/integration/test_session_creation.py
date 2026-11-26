import asyncio
import logging
from pathlib import Path
from unittest.mock import Mock

import httpx2
import pytest
from fastapi import FastAPI

from conflua.application.dto.members import SessionInfo
from conflua.application.errors.members import SessionCloseRejectedError
from conflua.application.members.sessions import SessionDriver
from conflua.bootstrap.http import create_app
from conflua.domain.rooms.rules import normalize_workspace_path
from conflua.infrastructure.persistence.orm.database import Database

pytestmark = pytest.mark.integration


def request(app: FastAPI, method: str, path: str, body: object = None) -> httpx2.Response:
    async def send() -> httpx2.Response:
        async with httpx2.AsyncClient(
            transport=httpx2.ASGITransport(app=app), base_url="http://test"
        ) as client:
            return await client.request(method, path, json=body)

    return asyncio.run(send())


@pytest.fixture
def creation_api(database: Database, tmp_path: Path) -> tuple[FastAPI, Mock, str]:
    driver = Mock(spec=SessionDriver)
    working_path = normalize_workspace_path(str(tmp_path))
    driver.create_session.return_value = SessionInfo(
        "created-session",
        "sub2api",
        "Created",
        "idle",
        model="gpt-6.1-terra",
        cwd=working_path,
    )
    app = create_app(
        Mock(),
        database=database,
        static_directory=tmp_path,
        session_driver=driver,
        queue_driver=Mock(),
        capability_driver=Mock(),
        preferences_service=Mock(),
    )
    return app, driver, working_path


def test_create_session_returns_confirmed_identity(
    creation_api: tuple[FastAPI, Mock, str],
) -> None:
    app, driver, working_path = creation_api

    response = request(
        app,
        "POST",
        "/api/session",
        {
            "model": "sub2api/gpt-6.1-terra",
            "cwd": working_path,
        },
    )

    assert response.status_code == 201
    payload = response.json()
    assert payload["id"] == "created-session"
    assert payload["requestedModel"] == "sub2api/gpt-6.1-terra"
    assert payload["provider"] == "sub2api"
    assert payload["model"] == "gpt-6.1-terra"
    assert payload["cwd"] == working_path
    driver.create_session.assert_called_once_with(working_path, "sub2api/gpt-6.1-terra")


def test_remove_member_allows_missing_codex_session_with_warning_while_direct_close_rejects(
    creation_api: tuple[FastAPI, Mock, str],
    caplog: pytest.LogCaptureFixture,
) -> None:
    app, driver, working_path = creation_api
    session_id = "01a216e4-d7f5-73b3-8308-99f771c059a5"
    room_response = request(
        app,
        "POST",
        "/api/room",
        {"name": "Room", "workspacePath": working_path},
    )
    assert room_response.status_code == 201
    room_id = room_response.json()["id"]
    channels_response = request(app, "GET", f"/api/room/{room_id}/channel")
    assert channels_response.status_code == 200
    channel_id = channels_response.json()[0]["id"]
    driver.inspect.return_value = SessionInfo(
        session_id, "magpie", "Test", "idle", cwd=working_path
    )
    added = request(
        app,
        "POST",
        f"/api/room/{room_id}/channel/{channel_id}/member/add",
        {"name": "test2", "session": {"kind": "existing", "id": session_id}},
    )
    assert added.status_code == 201
    member_id = added.json()["id"]

    driver.close_session.side_effect = SessionCloseRejectedError(
        "Codex 中不存在该会话或会话已失效，无需归档",
        session_id=session_id,
        code="session_not_found",
    )
    with caplog.at_level(logging.WARNING):
        removed = request(
            app,
            "POST",
            f"/api/room/{room_id}/channel/{channel_id}/member/{member_id}/remove",
            {"closeSession": True, "expectedSessionId": session_id},
        )

    assert removed.status_code == 200
    body = removed.json()
    assert body["deletedAt"] is not None
    assert body["sessionClose"] == {"sessionId": session_id, "status": "not_found"}
    assert any(session_id in record.getMessage() for record in caplog.records)

    direct_close = request(app, "POST", f"/api/session/{session_id}/close")
    assert direct_close.status_code == 409
    assert direct_close.json()["code"] == "session_not_found"
