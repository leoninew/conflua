import asyncio
import logging
from pathlib import Path
from unittest.mock import Mock

import httpx2
import pytest
from sqlalchemy import select

from conflua.application.dto.members import SessionInfo
from conflua.application.errors.members import SessionCloseRejectedError, SessionCloseUnknownError
from conflua.application.members.sessions import SessionDriver
from conflua.bootstrap.http import create_app
from conflua.infrastructure.persistence.orm.database import Database
from conflua.infrastructure.persistence.schema.models import (
    ChannelRecord,
    DeliveryRecord,
    MemberRecord,
    RoomRecord,
)

pytestmark = pytest.mark.integration
SESSION_ID = "00000000-0000-4000-8000-000000000001"
REQUEST_ID = "lifecycle-partial"


@pytest.mark.parametrize("action", ["room_delete", "channel_archive"])
@pytest.mark.parametrize(
    ("failure_type", "status", "close_status"),
    [(SessionCloseRejectedError, 409, "rejected"), (SessionCloseUnknownError, 503, "unknown")],
)
def test_partial_lifecycle_writes_commit_before_session_close_and_survive_error_response(
    file_database: Database,
    tmp_path: Path,
    action: str,
    failure_type: type[SessionCloseRejectedError | SessionCloseUnknownError],
    status: int,
    close_status: str,
) -> None:
    driver = Mock(spec=SessionDriver)
    driver.inspect.return_value = SessionInfo(
        id=SESSION_ID, provider="codex", name="Worker", status="active", cwd=str(tmp_path)
    )
    app = create_app(
        logging.getLogger(__name__),
        database=file_database,
        static_directory=tmp_path,
        session_driver=driver,
        queue_driver=Mock(),
        capability_driver=Mock(),
        preferences_service=Mock(),
    )
    failure = failure_type("private runtime diagnostic", session_id=SESSION_ID)

    async def exercise() -> None:
        async with httpx2.AsyncClient(
            transport=httpx2.ASGITransport(app=app), base_url="http://test"
        ) as client:
            created = await client.post(
                "/api/room", json={"name": "Test", "workspacePath": str(tmp_path)}
            )
            assert created.status_code == 201
            room_id = created.json()["id"]
            room_path = f"/api/room/{room_id}"
            issued = await client.post(f"{room_path}/channel/issue-id")
            assert issued.status_code == 200
            channel_id = issued.json()["channelId"]
            channel_path = f"/api/channel/{channel_id}"
            channel = await client.post(
                f"{room_path}/channel", json={"name": "Work", "channelId": channel_id}
            )
            assert channel.status_code == 201
            member = await client.post(f"{channel_path}/member", json={"name": "Worker"})
            assert member.status_code == 201
            member_id = member.json()["id"]
            bound = await client.post(
                f"{channel_path}/member/{member_id}/bind", json={"sessionId": SESSION_ID}
            )
            assert bound.status_code == 201
            sent = await client.post(
                f"{channel_path}/message",
                json={
                    "publicationId": "pending",
                    "content": "Work",
                    "mentionedMemberIds": [member_id],
                },
            )
            assert sent.status_code == 201

            def check_database() -> None:
                with file_database.write() as session:
                    room_record = session.get(RoomRecord, room_id)
                    channel_record = session.get(ChannelRecord, (room_id, channel_id))
                    member_record = session.get(MemberRecord, (room_id, member_id, channel_id))
                    delivery = session.scalars(
                        select(DeliveryRecord).where(DeliveryRecord.room_id == room_id)
                    ).one()
                    assert room_record is not None and channel_record is not None
                    assert member_record is not None and delivery.status == "pending"
                    if action == "room_delete":
                        assert room_record.is_deleted and channel_record.is_deleted
                        assert member_record.is_deleted and delivery.is_deleted
                    else:
                        assert channel_record.status == "archived"
                        assert channel_record.name == "Finished" and channel_record.archived_at

            checked_before_close = False

            def close_session(_session_id: str) -> None:
                nonlocal checked_before_close
                check_database()
                checked_before_close = True
                raise failure

            driver.close_session.side_effect = close_session
            headers = {"X-Request-Id": REQUEST_ID}
            if action == "room_delete":
                response = await client.delete(room_path, headers=headers)
            else:
                response = await client.post(
                    f"{channel_path}/archive", headers=headers, json={"name": "Finished"}
                )

            assert response.status_code == status, response.text
            assert response.headers["X-Request-Id"] == REQUEST_ID
            driver.close_session.assert_called_once_with(SESSION_ID)
            assert checked_before_close
            check_database()
            body = response.json()
            assert body["code"] == f"{action}_partial" and body["outcome"] == "partial"
            assert body["requestId"] == REQUEST_ID
            assert "private runtime diagnostic" not in response.text
            assert body["sessionCloseFailures"] == [
                {
                    "sessionId": SESSION_ID,
                    "code": failure.code,
                    "status": close_status,
                    "bindings": [],
                }
            ]
            if action == "room_delete":
                assert body["roomId"] == room_id
                assert body["error"] == "聊天室已删除，但部分关联会话未能确认关闭"
            else:
                assert body["channelId"] == channel_id
                assert body["channel"]["status"] == "archived"

    asyncio.run(exercise())
