import asyncio
import json
import logging
from collections.abc import Iterator, Mapping
from contextlib import contextmanager
from datetime import UTC, datetime
from pathlib import Path
from typing import Any
from unittest.mock import MagicMock, Mock

import pytest
from click.testing import CliRunner
from fastapi import FastAPI
from fastapi.testclient import TestClient
from mcp.shared.exceptions import MCPError
from mcp.types import CallToolResult
from sqlalchemy.engine import URL, Engine
from sqlalchemy.orm import Session as SqlSession

from conflua.application.errors.members import SessionRenameRejectedError
from conflua.application.members.service import MemberService
from conflua.application.members.sessions import SessionDriver
from conflua.application.persistence import Repositories
from conflua.application.transactions import OperationGuard, RepositoryScope
from conflua.infrastructure.persistence.orm.base import Base
from conflua.infrastructure.persistence.orm.dialect import create_sqlite_engine
from conflua.infrastructure.persistence.repositories import SQLAlchemyRepositories
from conflua.infrastructure.persistence.schema.models import (
    ChannelRecord,
    MemberGroupRecord,
    MemberRecord,
    RoomRecord,
    SessionRecord,
)
from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.cmds.member import member_commands
from conflua.interfaces.dto import ApiResult
from conflua.interfaces.errors import ConfluaClientError
from conflua.interfaces.http.exception_handlers import register_exception_handlers
from conflua.interfaces.http.members.dependencies import get_member_service
from conflua.interfaces.http.members.routes import router as member_router
from conflua.interfaces.http.persistence import get_independent_management_room_id
from conflua.interfaces.mcp import create_mcp_server
from conflua.interfaces.timeouts import HttpTimeoutProfile

NOW = datetime(2026, 12, 11, 6, 30, tzinfo=UTC)
ROOM_ID = "room-1"
SOURCE_CH = "ch-source"
TARGET_CH = "ch-target"
ARCHIVED_CH = "ch-archived"
WORKTREE_CH = "ch-worktree"
SESSION_ID = "00000000-0000-4000-8000-000000000033"


class _SQLiteScope(RepositoryScope[Repositories]):
    def __init__(self, engine: Engine) -> None:
        self._engine = engine

    @contextmanager
    def read(self) -> Iterator[Repositories]:
        with SqlSession(self._engine) as session:
            yield SQLAlchemyRepositories(session)

    @contextmanager
    def write(self) -> Iterator[Repositories]:
        with SqlSession(self._engine) as session, session.begin():
            yield SQLAlchemyRepositories(session)


def _create_http_client(
    tmp_path: Path,
) -> Iterator[tuple[TestClient, Mock]]:
    main_dir = tmp_path / "main"
    wt_dir = tmp_path / "wt"
    main_dir.mkdir()
    wt_dir.mkdir()
    engine = create_sqlite_engine(URL.create("sqlite", database=str(tmp_path / "http.db")))
    Base.metadata.create_all(engine)
    driver = Mock(spec=SessionDriver)
    guard = MagicMock(spec=OperationGuard)
    guard.session.return_value.__enter__.return_value = None
    guard.session.return_value.__exit__.return_value = None

    with SqlSession(engine) as db:
        db.add(
            RoomRecord(
                id=ROOM_ID,
                name="Room 1",
                description="",
                workspace_path=main_dir.as_posix(),
                raw_workspace_path=main_dir.as_posix(),
            )
        )
        db.flush()
        db.add_all(
            [
                ChannelRecord(
                    room_id=ROOM_ID,
                    id=SOURCE_CH,
                    name="默认",
                    is_default=True,
                    status="active",
                    workspace_kind="existing",
                ),
                ChannelRecord(
                    room_id=ROOM_ID,
                    id=TARGET_CH,
                    name="目标",
                    is_default=False,
                    status="active",
                    workspace_kind="existing",
                ),
                ChannelRecord(
                    room_id=ROOM_ID,
                    id=ARCHIVED_CH,
                    name="已归档",
                    is_default=False,
                    status="archived",
                    workspace_kind="existing",
                    archived_at=NOW,
                ),
                ChannelRecord(
                    room_id=ROOM_ID,
                    id=WORKTREE_CH,
                    name="独立目录",
                    is_default=False,
                    status="active",
                    workspace_kind="worktree",
                    worktree_path=wt_dir.as_posix(),
                ),
            ]
        )
        db.flush()
        db.add(
            SessionRecord(
                room_id=ROOM_ID,
                id=SESSION_ID,
                name="会话A",
                provider="codex",
                runtime="codex",
                presence="available",
                observed_at=NOW,
            )
        )
        db.flush()
        db.add(
            MemberGroupRecord(
                room_id=ROOM_ID,
                channel_id=SOURCE_CH,
                id="grp-1",
                name="开发组",
            )
        )
        db.flush()
        db.add_all(
            [
                MemberRecord(
                    room_id=ROOM_ID,
                    channel_id=SOURCE_CH,
                    id="human-1",
                    kind="human",
                    session_id=None,
                    group_id=None,
                    name="用户",
                    initials="用户",
                    presence="available",
                    activity="",
                    activity_source="human",
                    observed_at=NOW,
                ),
                MemberRecord(
                    room_id=ROOM_ID,
                    channel_id=SOURCE_CH,
                    id="member-1",
                    kind="agent",
                    session_id=SESSION_ID,
                    group_id="grp-1",
                    name="后端开发",
                    initials="后端",
                    presence="available",
                    activity="共享 Codex 会话空闲",
                    activity_source="codex",
                    observed_at=NOW,
                ),
            ]
        )
        db.commit()

        scope = _SQLiteScope(engine)
        app = FastAPI()
        app.state.logger = logging.getLogger(__name__)
        app.include_router(member_router, prefix="/api")
        register_exception_handlers(app)
        app.dependency_overrides[get_independent_management_room_id] = lambda: ROOM_ID
        app.dependency_overrides[get_member_service] = lambda channel_id: MemberService(
            scope, guard, driver, channel_id=channel_id
        )
        with TestClient(app) as client:
            yield client, driver
    engine.dispose()


def test_http_patch_member_migration_contract_and_errors(tmp_path: Path) -> None:
    for client, driver in _create_http_client(tmp_path):
        # Non-null groupId with targetChannelId is rejected.
        resp = client.patch(
            f"/api/channel/{SOURCE_CH}/member/member-1",
            json={"groupId": "grp-1", "targetChannelId": TARGET_CH},
        )
        assert resp.status_code == 422
        assert resp.json()["code"] == "member_migrate_group_forbidden"

        # Directory mismatch returns 409.
        resp = client.patch(
            f"/api/channel/{SOURCE_CH}/member/member-1",
            json={"targetChannelId": WORKTREE_CH},
        )
        assert resp.status_code == 409
        assert resp.json()["code"] == "channel_directory_mismatch"

        # Archived channel returns 409.
        resp = client.patch(
            f"/api/channel/{SOURCE_CH}/member/member-1",
            json={"targetChannelId": ARCHIVED_CH},
        )
        assert resp.status_code == 409
        assert resp.json()["code"] == "channel_archived"

        # Human member rejected.
        resp = client.patch(
            f"/api/channel/{SOURCE_CH}/member/human-1",
            json={"targetChannelId": TARGET_CH},
        )
        assert resp.status_code == 422
        assert resp.json()["code"] == "human_member_edit_forbidden"

        # Migration + failed session rename returns 409 partial with migrated channelId.
        driver.rename_session.side_effect = SessionRenameRejectedError("会话已归档")
        resp = client.patch(
            f"/api/channel/{SOURCE_CH}/member/member-1",
            json={"name": "新后端", "targetChannelId": TARGET_CH, "sessionName": "新会话"},
        )
        assert resp.status_code == 409
        body = resp.json()
        assert body["code"] == "member_update_partial"
        assert body["outcome"] == "partial"
        migrated = body["details"]["member"]
        assert migrated["channelId"] == TARGET_CH
        assert migrated["name"] == "新后端"
        assert migrated["groupId"] is None
        assert migrated["sessionId"] == SESSION_ID
        source_member = next(m for m in migrated["metadata"]["members"] if m["id"] == "member-1")
        assert source_member["deletedAt"] is not None

        # Migrate back without session rename succeeds with 200 and channelId set.
        resp = client.patch(
            f"/api/channel/{TARGET_CH}/member/{migrated['id']}",
            json={"targetChannelId": SOURCE_CH},
        )
        assert resp.status_code == 200
        returned = resp.json()
        assert returned["channelId"] == SOURCE_CH
        assert returned["groupId"] is None
        assert returned["sessionId"] == SESSION_ID


def test_client_member_update_supports_target_channel_id_and_rejects_group_conflict() -> None:
    captured: list[tuple[str, str, Mapping[str, object] | None, HttpTimeoutProfile]] = []
    client = ConfluaClient("http://localhost", channel_id=SOURCE_CH)

    def fake_request(
        method: str,
        path: str,
        *,
        params: Mapping[str, str | int | None] | None = None,
        body: Mapping[str, object] | None = None,
        timeout_profile: HttpTimeoutProfile = HttpTimeoutProfile.FAST,
        timeout: float | None = None,
    ) -> ApiResult:
        del params, timeout
        captured.append((method, path, body, timeout_profile))
        return ApiResult({"id": "new-member", "channelId": TARGET_CH}, "req-1")

    client.request = fake_request  # type: ignore[method-assign]

    result = client.member_update("member-1", target_channel_id=f" {TARGET_CH} ")
    assert result.data == {"id": "new-member", "channelId": TARGET_CH}
    assert captured[-1] == (
        "PATCH",
        f"/api/channel/{SOURCE_CH}/member/member-1",
        {"targetChannelId": TARGET_CH},
        HttpTimeoutProfile.FAST,
    )

    client.member_update(
        "member-1",
        name="新名",
        clear_group=True,
        session_name="新会话",
        target_channel_id=TARGET_CH,
    )
    assert captured[-1] == (
        "PATCH",
        f"/api/channel/{SOURCE_CH}/member/member-1",
        {
            "targetChannelId": TARGET_CH,
            "sessionName": "新会话",
            "name": "新名",
            "groupId": None,
        },
        HttpTimeoutProfile.RUNTIME,
    )

    with pytest.raises(ConfluaClientError) as conflict:
        client.member_update("member-1", group_id="grp-1", target_channel_id=TARGET_CH)
    assert conflict.value.error["code"] == "member_migrate_group_forbidden"

    with pytest.raises(ConfluaClientError) as blank:
        client.member_update("member-1", target_channel_id="   ")
    assert blank.value.error["code"] == "target_channel_invalid"


def test_cli_member_update_accepts_target_channel_id() -> None:
    client = Mock(spec=ConfluaClient)
    runner = CliRunner()

    result = runner.invoke(
        member_commands,
        ["update", "member-1", "--name", "新名", "--target-channel-id", TARGET_CH],
        obj=client,
    )
    assert result.exit_code == 0, result.exception
    client.member_update.assert_called_once_with(
        "member-1", "新名", None, False, target_channel_id=TARGET_CH
    )

    client.reset_mock()
    result = runner.invoke(
        member_commands,
        ["update", "member-1", "--name", "原签名"],
        obj=client,
    )
    assert result.exit_code == 0, result.exception
    client.member_update.assert_called_once_with("member-1", "原签名", None, False)


def test_mcp_member_update_exposes_and_validates_target_channel_id() -> None:
    captured: list[dict[str, object]] = []

    def fake_opener(request: Any, *, timeout: float) -> Any:
        del timeout
        captured.append(
            {
                "method": request.get_method(),
                "url": request.full_url,
                "body": json.loads(request.data.decode("utf-8")),
            }
        )
        response = Mock()
        response.status = 200
        response.headers = {"X-Request-Id": "req-mcp-1"}
        response.read.return_value = json.dumps(
            {"id": "new-member", "channelId": TARGET_CH}
        ).encode("utf-8")
        return response

    server = create_mcp_server(
        ConfluaClient("http://localhost", opener=fake_opener, session_id=SESSION_ID)
    )
    tools = {tool.name: tool.input_schema for tool in asyncio.run(server.list_tools())}
    props = tools["member_update"]["properties"]
    assert "target_channel_id" in props

    result = asyncio.run(
        server.call_tool(
            "member_update",
            {
                "channel_id": SOURCE_CH,
                "member_id": "member-1",
                "target_channel_id": TARGET_CH,
            },
        )
    )
    assert isinstance(result, CallToolResult)
    assert not result.is_error
    assert captured == [
        {
            "method": "PATCH",
            "url": f"http://localhost/api/channel/{SOURCE_CH}/member/member-1",
            "body": {"targetChannelId": TARGET_CH},
        }
    ]

    with pytest.raises(MCPError, match="Unknown member_update arguments"):
        asyncio.run(
            server.call_tool(
                "member_update",
                {
                    "channel_id": SOURCE_CH,
                    "member_id": "member-1",
                    "target_channel_id": TARGET_CH,
                    "unexpected": True,
                },
            )
        )
