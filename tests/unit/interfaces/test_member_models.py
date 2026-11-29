import asyncio
import logging
from types import SimpleNamespace
from unittest.mock import MagicMock, Mock

import httpx2
import pytest
from fastapi import FastAPI

from conflua.application.channels.ports import ChannelRepository
from conflua.application.dto.session_models import (
    SessionModelCatalog,
    SessionModelOption,
    UpdateSessionModel,
)
from conflua.application.errors.members import SessionModelRejectedError, SessionUnavailableError
from conflua.application.members.ports import MemberRepository
from conflua.application.persistence import Repositories
from conflua.application.rooms.ports import RoomRepository
from conflua.application.transactions import OperationGuard, RepositoryScope
from conflua.domain.rooms.models import Channel, Member, Room, RoomState
from conflua.interfaces.http.exception_handlers import register_exception_handlers
from conflua.interfaces.http.members.routes import router as member_router


@pytest.fixture
def model_api() -> tuple[FastAPI, Mock, Mock]:
    state = RoomState(
        room=Room(
            id="room",
            name="Room",
            workspace_path="D:/project",
            raw_workspace_path="D:/project",
            description="",
        ),
        channel_id="channel",
        working_path="D:/worktree",
        sessions=[],
        members=[
            Member(
                id="member",
                session_id="thread",
                name="Worker",
                initials="W",
                activity="",
                presence="busy",
            )
        ],
    )
    repos = Mock(spec=Repositories)
    repos.rooms = Mock(spec=RoomRepository)
    repos.rooms.room.return_value = state.room
    repos.channels = Mock(spec=ChannelRepository)
    repos.channels.room_id_for_channel.return_value = "room"
    repos.channels.channel.return_value = Channel(
        id="channel",
        room_id="room",
        name="Channel",
        description="",
        working_path="D:/worktree",
        is_default=False,
        workspace_kind="worktree",
    )
    repos.members = Mock(spec=MemberRepository)
    repos.members.list_members.return_value = state.members
    repos.members.list_sessions.side_effect = AssertionError("Single-member reads must be scoped")

    scope = MagicMock(spec=RepositoryScope)
    scope.read.return_value.__enter__.return_value = repos
    guard = MagicMock(spec=OperationGuard)
    driver = Mock()
    result = SessionModelCatalog(
        session_id="thread",
        provider="provider",
        current_model="gpt/model",
        models=[
            SessionModelOption(
                id="catalog-id",
                model="gpt/model",
                display_name="GPT display",
                description="Tip",
                supported_reasoning_efforts=["low", "high"],
            )
        ],
    )
    driver.model_catalog.return_value = result
    driver.update_model.return_value = result
    app = FastAPI()
    app.include_router(member_router, prefix="/api")
    app.state.http_dependencies = SimpleNamespace(scope=scope, guard=guard, session_driver=driver)
    app.state.logger = logging.getLogger(__name__)
    register_exception_handlers(app)
    return app, repos, driver


def request(
    app: FastAPI, method: str = "GET", member: str = "member", body: object = None
) -> httpx2.Response:
    async def send() -> httpx2.Response:
        async with httpx2.AsyncClient(
            transport=httpx2.ASGITransport(app=app), base_url="http://test"
        ) as client:
            return await client.request(
                method,
                f"/api/channel/channel/member/{member}/model",
                json=body,
                headers={"X-Request-Id": "req-model"},
            )

    return asyncio.run(send())


def test_model_api_uses_channel_scope_and_camel_case(
    model_api: tuple[FastAPI, Mock, Mock],
) -> None:
    app, repos, driver = model_api
    response = request(app)
    assert response.status_code == 200
    assert response.json() == {
        "sessionId": "thread",
        "provider": "provider",
        "currentModel": "gpt/model",
        "currentModelDisplayName": "GPT display",
        "currentReasoningEffort": None,
        "currentModelReasoningEfforts": ["low", "high"],
        "models": [
            {
                "id": "catalog-id",
                "model": "gpt/model",
                "displayName": "GPT display",
                "description": "Tip",
                "defaultReasoningEffort": None,
                "supportedReasoningEfforts": ["low", "high"],
            }
        ],
    }
    repos.members.list_members.assert_called_once_with("room", "channel")
    driver.model_catalog.assert_called_once_with("thread")
    assert request(app, "PATCH", body={"sessionId": "thread", "model": "model"}).status_code == 200
    driver.update_model.assert_called_once_with(
        "thread", UpdateSessionModel(session_id="thread", model="model")
    )


def test_member_model_filter_preserves_current_metadata_and_explicit_updates(
    model_api: tuple[FastAPI, Mock, Mock],
) -> None:
    app, repos, driver = model_api
    repos.members.session_runtime.return_value = "antigravity"
    allowed_models = Mock(return_value=("retired-model",))
    app.state.http_dependencies.allowed_models_provider = allowed_models

    for method, body in (
        ("GET", None),
        ("PATCH", {"sessionId": "thread", "model": "gpt/model", "reasoningEffort": "high"}),
    ):
        response = request(app, method, body=body)
        assert response.status_code == 200
        catalog = response.json()
        assert catalog["models"] == []
        assert catalog["currentModel"] == "gpt/model"
        assert catalog["currentModelDisplayName"] == "GPT display"
        assert catalog["currentModelReasoningEfforts"] == ["low", "high"]

    assert [call.args for call in allowed_models.call_args_list] == [("antigravity",)] * 2
    driver.update_model.assert_called_once_with(
        "thread",
        UpdateSessionModel(session_id="thread", model="gpt/model", reasoning_effort="high"),
    )


@pytest.mark.parametrize("failure", ["missing", "rejected", "unknown", "validation", "rebound"])
def test_model_api_errors_follow_safe_contract(
    model_api: tuple[FastAPI, Mock, Mock], failure: str
) -> None:
    app, _, driver = model_api
    if failure == "rejected":
        driver.update_model.side_effect = SessionModelRejectedError(
            "模型切换请求未被接受", code="session_model_update_rejected"
        )
    elif failure == "unknown":
        driver.update_model.side_effect = SessionUnavailableError(
            "private diagnostic", code="session_model_update_unknown"
        )
    body: dict[str, str] = {
        "sessionId": "other" if failure == "rebound" else "thread",
        "model": "model",
    }
    if failure == "validation":
        body["unexpected"] = "private"
    response = request(app, "PATCH", "absent" if failure == "missing" else "member", body)
    assert (
        response.status_code
        == {"missing": 404, "rejected": 409, "unknown": 503, "validation": 422, "rebound": 409}[
            failure
        ]
    )
    result = response.json()
    assert result["requestId"] == response.headers["X-Request-Id"] == "req-model"
    assert "private" not in result["error"]
    assert (
        result["code"]
        == {
            "missing": "member_not_found",
            "rejected": "session_model_update_rejected",
            "unknown": "session_model_update_unknown",
            "validation": "validation_error",
            "rebound": "session_binding_changed",
        }[failure]
    )
