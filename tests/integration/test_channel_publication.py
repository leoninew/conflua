import asyncio
from pathlib import Path
from unittest.mock import Mock

import httpx2
import pytest
from fastapi import FastAPI
from sqlalchemy import select

from conflua.application.dto.members import SessionInfo
from conflua.bootstrap.http import create_app
from conflua.infrastructure.persistence.orm.database import Database
from conflua.infrastructure.persistence.schema.models import MemberRecord

pytestmark = pytest.mark.integration


def request(app: FastAPI, method: str, path: str, body: object = None) -> httpx2.Response:
    async def send() -> httpx2.Response:
        async with httpx2.AsyncClient(
            transport=httpx2.ASGITransport(app=app), base_url="http://test"
        ) as client:
            return await client.request(method, path, json=body)

    return asyncio.run(send())


def default_channel(app: FastAPI, room: str) -> tuple[str, str]:
    response = request(app, "GET", f"{room}/channel")
    assert response.status_code == 200
    channels = response.json()
    defaults = [channel for channel in channels if channel["isDefault"]]
    assert len(defaults) == 1
    channel_id = defaults[0]["id"]
    return f"{room}/channel/{channel_id}", channel_id


@pytest.fixture
def binding_api(tmp_path: Path, database: Database) -> tuple[FastAPI, Database, str]:
    driver = Mock()
    driver.inspect.side_effect = lambda session_id: SessionInfo(
        id=session_id, provider="codex", name=session_id, status="active", cwd=str(tmp_path)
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
    room = request(app, "POST", "/api/room", {"name": "Test", "workspacePath": str(tmp_path)})
    assert room.status_code == 201
    return app, database, f"/api/room/{room.json()['id']}"


def test_issued_channel_and_direct_message_use_discovered_ids(
    binding_api: tuple[FastAPI, Database, str],
) -> None:
    app, database, room = binding_api
    default_path, default_id = default_channel(app, room)
    issued = request(app, "POST", f"{room}/channel/issue-id")
    assert issued.status_code == 200
    channel_id = issued.json()["channelId"]
    assert [item["id"] for item in request(app, "GET", f"{room}/channel").json()] == [default_id]

    created_channel = request(
        app, "POST", f"{room}/channel", {"name": "Other", "channelId": channel_id}
    )
    assert created_channel.status_code == 201
    other_path = f"{room}/channel/{channel_id}"
    member = request(
        app,
        "POST",
        f"{default_path}/member",
        {"name": "Worker"},
    )
    assert member.status_code == 201
    binding = request(
        app,
        "POST",
        f"{default_path}/member/{member.json()['id']}/bind",
        {"sessionId": "00000000-0000-4000-8000-000000000001"},
    )
    assert binding.status_code == 201

    assert request(app, "GET", f"{default_path}/message").json()["messages"] == []
    sent = request(
        app,
        "POST",
        f"{default_path}/message",
        {
            "publicationId": "review",
            "content": "Review",
            "mentionedMemberIds": [member.json()["id"]],
        },
    )
    assert sent.status_code == 201
    message = sent.json()
    with database.read() as session:
        human_id = session.scalar(
            select(MemberRecord.id).where(
                MemberRecord.room_id == room.rsplit("/", maxsplit=1)[-1],
                MemberRecord.channel_id == default_id,
                MemberRecord.kind == "human",
            )
        )
        other_human_id = session.scalar(
            select(MemberRecord.id).where(
                MemberRecord.room_id == room.rsplit("/", maxsplit=1)[-1],
                MemberRecord.channel_id == channel_id,
                MemberRecord.kind == "human",
            )
        )
    assert human_id is not None and message["senderId"] == human_id
    assert other_human_id is not None and other_human_id != human_id
    assert message["content"] == "Review"
    assert message["mentionedMemberIds"] == [member.json()["id"]]
    assert message["recipientIds"] == [member.json()["id"]]
    assert request(app, "GET", f"{other_path}/message").json()["messages"] == []

    cleared = request(app, "DELETE", f"{default_path}/queue?topic_id=removed")
    assert cleared.status_code == 422
    queue = request(app, "GET", f"{default_path}/queue")
    assert queue.status_code == 200
    assert [item["id"] for item in queue.json()["messages"]] == [message["id"]]

    lookup = request(app, "GET", f"/api/channel/{channel_id}")
    assert lookup.status_code == 200
    assert lookup.json() == {
        "roomId": room.rsplit("/", maxsplit=1)[-1],
        "channelId": channel_id,
    }

    by_seq = request(app, "GET", f"{default_path}/message/by-seq/1")
    assert by_seq.status_code == 200
    assert by_seq.json()["id"] == message["id"]

    reply = request(
        app,
        "POST",
        f"{default_path}/message",
        {
            "publicationId": "review-reply",
            "content": "Follow up",
            "mentionedMemberIds": [member.json()["id"]],
            "replyToMessageSeq": 1,
        },
    )
    assert reply.status_code == 201
    assert reply.json()["seq"] == 2
    assert reply.json()["replyToMessageId"] == message["id"]

    other_member = request(app, "POST", f"{other_path}/member", {"name": "OtherWorker"})
    assert other_member.status_code == 201
    other_binding = request(
        app,
        "POST",
        f"{other_path}/member/{other_member.json()['id']}/bind",
        {"sessionId": "00000000-0000-4000-8000-000000000001"},
    )
    assert other_binding.status_code == 201
    other_msg = request(
        app,
        "POST",
        f"{other_path}/message",
        {
            "publicationId": "other-first",
            "content": "Independent sequence",
            "mentionedMemberIds": [other_member.json()["id"]],
        },
    )
    assert other_msg.status_code == 201
    assert other_msg.json()["seq"] == 1

    context = request(
        app,
        "POST",
        f"{default_path}/member/{member.json()['id']}/context",
        {"messageSeq": 1},
    )
    assert context.status_code == 200
    assert [item["id"] for item in context.json()["messages"]] == [message["id"]]
