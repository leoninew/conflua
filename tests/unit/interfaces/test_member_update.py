import logging
from unittest.mock import Mock

import pytest
from fastapi import FastAPI
from fastapi.testclient import TestClient

from conflua.application.dto.members import ChangedMember, UpdateMember
from conflua.application.dto.rooms import RoomMetadata, RoomSummary
from conflua.application.errors.members import (
    CodexUnavailableError,
    MemberUpdatePartialError,
    SessionRenameRejectedError,
)
from conflua.application.members.service import MemberService
from conflua.domain.rooms.models import Room
from conflua.interfaces.http.exception_handlers import register_exception_handlers
from conflua.interfaces.http.members.dependencies import get_member_service
from conflua.interfaces.http.members.routes import router
from conflua.interfaces.http.persistence import get_independent_room_id

MEMBER = "/api/channel/channel/member/member"


@pytest.fixture
def member_api() -> tuple[TestClient, Mock, ChangedMember]:
    changed = ChangedMember(
        id="member",
        name="Renamed",
        initials="R",
        presence="available",
        activity="",
        session_id="thread",
        metadata=RoomMetadata(
            room=Room(
                id="room",
                name="Room",
                workspace_path="D:/project",
                raw_workspace_path="D:/project",
                description="",
            ),
            groups=[],
            members=[],
            sessions=[],
            summary=RoomSummary(total_messages=0, queued_count=0),
            event_id=0,
        ),
    )
    service = Mock(spec=MemberService)
    service.update_member.return_value = changed
    app = FastAPI()
    app.state.logger = logging.getLogger(__name__)
    app.include_router(router, prefix="/api")
    app.dependency_overrides[get_member_service] = lambda: service
    app.dependency_overrides[get_independent_room_id] = lambda: "room"
    register_exception_handlers(app)
    return TestClient(app), service, changed


def test_member_patch_passes_session_name_to_service(
    member_api: tuple[TestClient, Mock, ChangedMember],
) -> None:
    client, service, changed = member_api
    response = client.patch(MEMBER, json={"sessionName": "New title"})

    assert response.status_code == 200
    assert response.json() == changed.model_dump(mode="json", by_alias=True)
    service.update_member.assert_called_once_with(
        "room", "member", UpdateMember(session_name="New title")
    )


@pytest.mark.parametrize(
    ("cause", "code", "message"),
    [
        (SessionRenameRejectedError("会话已归档"), "session_rename_rejected", "会话已归档"),
        (
            CodexUnavailableError("private upstream detail"),
            "codex_daemon_unavailable",
            "会话服务暂不可用，请稍后重试",
        ),
        (RuntimeError("private upstream detail"), "internal_error", "无法修改会话名称"),
    ],
)
def test_member_patch_reports_saved_member_and_safe_rename_failure(
    member_api: tuple[TestClient, Mock, ChangedMember], cause: Exception, code: str, message: str
) -> None:
    client, service, changed = member_api
    service.update_member.side_effect = MemberUpdatePartialError(changed, cause)
    response = client.patch(
        MEMBER,
        json={"name": "Renamed", "sessionName": "New title"},
        headers={"X-Request-Id": "partial"},
    )

    assert response.status_code == 409
    assert response.headers["X-Request-Id"] == "partial"
    assert response.json() == {
        "code": "member_update_partial",
        "error": "成员信息已保存，但会话名称未能更新",
        "requestId": "partial",
        "outcome": "partial",
        "details": {
            "member": changed.model_dump(mode="json", by_alias=True),
            "sessionRenameError": {"code": code, "error": message},
        },
    }
