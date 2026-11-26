import asyncio
from pathlib import Path
from unittest.mock import Mock

import httpx2
import pytest
from fastapi import FastAPI

from conflua.application.dto.members import SessionInfo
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
