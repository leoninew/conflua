import asyncio
import logging
from types import SimpleNamespace
from unittest.mock import MagicMock, Mock

import httpx2
import pytest
from fastapi import FastAPI

from conflua.application.channels.ports import ChannelRepository
from conflua.application.dto.members import SessionInfo
from conflua.application.errors.members import SessionResumeRejectedError, SessionUnavailableError
from conflua.application.members.ports import GroupRepository, MemberRepository
from conflua.application.persistence import Repositories
from conflua.application.rooms.ports import EventRepository, RoomRepository
from conflua.application.transactions import OperationGuard, RepositoryScope
from conflua.domain.rooms.models import Channel, Member, Room, RoomState, Session
from conflua.interfaces.http.exception_handlers import register_exception_handlers
from conflua.interfaces.http.members.routes import router as member_router


@pytest.fixture
def resume_api() -> tuple[FastAPI, Mock, Mock]:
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
        sessions=[
            Session(
                id="thread",
                name="Worker",
                provider="antigravity",
                runtime="antigravity",
                presence="offline",
            )
        ],
        members=[
            Member(
                id="member",
                session_id="thread",
                name="Worker",
                initials="W",
                activity="Antigravity 会话离线",
                presence="offline",
                activity_source="antigravity",
            )
        ],
    )
    repos = Mock(spec=Repositories)
    repos.rooms = Mock(spec=RoomRepository)
    repos.rooms.room.return_value = state.room
    repos.rooms.rooms.return_value = [state.room]
    repos.channels = Mock(spec=ChannelRepository)
    repos.channels.room_id_for_channel.return_value = "room"
    repos.channels.working_path.return_value = "D:/worktree"
    repos.channels.active_channel_ids.return_value = {("room", "channel")}
    repos.channels.channel.return_value = Channel(
        id="channel",
        room_id="room",
        name="Channel",
        description="",
        working_path="D:/worktree",
        is_default=False,
        workspace_kind="worktree",
    )
    repos.groups = Mock(spec=GroupRepository)
    repos.groups.list_groups.return_value = []
    repos.members = Mock(spec=MemberRepository)
    repos.members.list_members.side_effect = lambda *_args, **_kwargs: list(state.members)
    repos.members.list_sessions.side_effect = lambda *_args, **_kwargs: list(state.sessions)
    repos.members.all_active_bindings.return_value = [
        ("room", "channel", "member", "Worker", "thread")
    ]

    def _save_observation(*_args: object, **_kwargs: object) -> tuple[bool, bool]:
        state.members[0].presence = "available"
        state.sessions[0].presence = "available"
        return True, True

    repos.members.save_observation.side_effect = _save_observation
    repos.messages = Mock()
    repos.messages.count.return_value = 0
    repos.events = Mock(spec=EventRepository)
    repos.events.latest_event_id.return_value = 3
    repos.deliveries = Mock()
    repos.deliveries.status_counts.return_value = {}

    scope = MagicMock(spec=RepositoryScope)
    scope.read.return_value.__enter__.return_value = repos
    scope.write.return_value.__enter__.return_value = repos
    guard = MagicMock(spec=OperationGuard)
    driver = Mock()
    driver.resume_session.return_value = SessionInfo(
        id="thread",
        provider="antigravity",
        runtime="antigravity",
        name="Worker",
        status="idle",
        model="gemini-4-neon",
        cwd="D:/worktree",
    )
    app = FastAPI()
    app.include_router(member_router, prefix="/api")
    app.state.http_dependencies = SimpleNamespace(scope=scope, guard=guard, session_driver=driver)
    app.state.logger = logging.getLogger(__name__)
    register_exception_handlers(app)
    return app, repos, driver


def request(
    app: FastAPI, member_id: str = "member", request_id: str = "req-resume"
) -> httpx2.Response:
    async def post() -> httpx2.Response:
        async with httpx2.AsyncClient(
            transport=httpx2.ASGITransport(app=app), base_url="http://test"
        ) as client:
            return await client.post(
                f"/api/channel/channel/member/{member_id}/resume",
                headers={"X-Request-Id": request_id},
            )

    return asyncio.run(post())


def test_http_resume_updates_member_and_returns_changed_member(
    resume_api: tuple[FastAPI, Mock, Mock],
) -> None:
    app, repos, driver = resume_api
    response = request(app)
    assert response.status_code == 200
    body = response.json()
    assert body["id"] == "member"
    assert body["presence"] == "available"
    assert body["metadata"]["room"]["id"] == "room"
    driver.resume_session.assert_called_once_with("thread", cwd="D:/worktree")
    repos.members.save_observation.assert_called_once()


@pytest.mark.parametrize("failure", ["missing", "not_found", "archived", "unavailable"])
def test_http_resume_errors_keep_safe_contract(
    resume_api: tuple[FastAPI, Mock, Mock], failure: str
) -> None:
    app, _, driver = resume_api
    if failure == "not_found":
        driver.resume_session.side_effect = SessionResumeRejectedError(
            "会话不存在", code="session_not_found"
        )
    elif failure == "archived":
        driver.resume_session.side_effect = SessionResumeRejectedError(
            "会话已归档", code="session_archived"
        )
    elif failure == "unavailable":
        driver.resume_session.side_effect = SessionUnavailableError(
            "private diagnostic", code="session_resume_unavailable"
        )
    response = request(app, "absent" if failure == "missing" else "member")
    assert (
        response.status_code
        == {"missing": 404, "not_found": 409, "archived": 409, "unavailable": 503}[failure]
    )
    body = response.json()
    assert (
        body["code"]
        == {
            "missing": "member_not_found",
            "not_found": "session_not_found",
            "archived": "session_archived",
            "unavailable": "session_resume_unavailable",
        }[failure]
    )
    assert body["requestId"] == response.headers["X-Request-Id"] == "req-resume"
    assert "private" not in body["error"]
