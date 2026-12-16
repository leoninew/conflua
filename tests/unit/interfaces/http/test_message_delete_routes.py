import logging
from collections.abc import Iterator
from contextlib import contextmanager
from datetime import UTC, datetime

from fastapi import FastAPI
from fastapi.testclient import TestClient
from sqlalchemy.engine import URL
from sqlalchemy.orm import Session

from conflua.application.dto.messages import CreateMessage
from conflua.application.messages.service import MessageService
from conflua.application.persistence import Repositories
from conflua.application.transactions import RepositoryScope
from conflua.infrastructure.persistence.orm.base import Base
from conflua.infrastructure.persistence.orm.dialect import create_sqlite_engine
from conflua.infrastructure.persistence.repositories import SQLAlchemyRepositories
from conflua.infrastructure.persistence.schema.models import (
    ChannelRecord,
    MemberRecord,
    RoomRecord,
    SessionRecord,
)
from conflua.interfaces.http.channels.routes import router as channel_router
from conflua.interfaces.http.exception_handlers import register_exception_handlers
from conflua.interfaces.http.messages.routes import router as message_router
from conflua.interfaces.http.persistence import (
    get_request_management_scope,
    get_request_scope,
)
from conflua.interfaces.http.queues.routes import router as queue_router

ROOM_ID = "0SF45S15802YH"
ACTIVE_CHANNEL_ID = "0SF45S15802YK"
ARCHIVED_CHANNEL_ID = "0SF45S15802YM"
NOW = datetime(2026, 12, 16, 16, 0, tzinfo=UTC)


class _EngineScope(RepositoryScope[Repositories]):
    def __init__(self, session: Session) -> None:
        self._session = session

    @contextmanager
    def read(self) -> Iterator[Repositories]:
        yield SQLAlchemyRepositories(self._session)

    @contextmanager
    def write(self) -> Iterator[Repositories]:
        yield SQLAlchemyRepositories(self._session)


@contextmanager
def _create_test_env() -> Iterator[tuple[TestClient, RepositoryScope[Repositories]]]:
    engine = create_sqlite_engine(URL.create("sqlite", database=":memory:"))
    Base.metadata.create_all(engine)
    try:
        with Session(engine) as session:
            session.add(
                RoomRecord(
                    id=ROOM_ID,
                    name="Room 1",
                    description="",
                    workspace_path="d:/project",
                    raw_workspace_path="d:/project",
                )
            )
            session.flush()
            session.add_all(
                [
                    ChannelRecord(
                        room_id=ROOM_ID,
                        id=ACTIVE_CHANNEL_ID,
                        name="默认",
                        is_default=True,
                        status="active",
                        workspace_kind="existing",
                    ),
                    ChannelRecord(
                        room_id=ROOM_ID,
                        id=ARCHIVED_CHANNEL_ID,
                        name="归档",
                        is_default=False,
                        status="archived",
                        workspace_kind="existing",
                        archived_at=NOW,
                    ),
                ]
            )
            session.flush()
            session.add(
                SessionRecord(
                    room_id=ROOM_ID,
                    id="sess-agent-1",
                    name="后端开发",
                    provider="codex",
                    runtime="codex",
                    presence="available",
                )
            )
            session.flush()
            for channel_id in (ACTIVE_CHANNEL_ID, ARCHIVED_CHANNEL_ID):
                session.add_all(
                    [
                        MemberRecord(
                            room_id=ROOM_ID,
                            channel_id=channel_id,
                            id=f"user-{channel_id}",
                            kind="human",
                            name="用户",
                            initials="用户",
                            presence="available",
                            activity="",
                            activity_source="human",
                        ),
                        MemberRecord(
                            room_id=ROOM_ID,
                            channel_id=channel_id,
                            id=f"agent-{channel_id}",
                            kind="agent",
                            session_id="sess-agent-1",
                            name="后端开发",
                            initials="后端",
                            presence="available",
                            activity="",
                            activity_source="codex",
                        ),
                    ]
                )
            session.flush()

            scope = _EngineScope(session)
            app = FastAPI()
            app.state.logger = logging.getLogger(__name__)
            app.include_router(message_router, prefix="/api")
            app.include_router(channel_router, prefix="/api")
            app.include_router(queue_router, prefix="/api")
            register_exception_handlers(app)
            app.dependency_overrides[get_request_scope] = lambda: scope
            app.dependency_overrides[get_request_management_scope] = lambda: scope
            with TestClient(app) as client:
                yield client, scope
    finally:
        engine.dispose()


def test_delete_message_route_deletes_human_and_agent_messages_updates_views_and_emits_event() -> (
    None
):
    with _create_test_env() as (client, scope):
        agent_member_id = f"agent-{ACTIVE_CHANNEL_ID}"
        user_member_id = f"user-{ACTIVE_CHANNEL_ID}"

        # 1. Human posts a message mentioning agent (creates pending delivery)
        human_resp = client.post(
            f"/api/channel/{ACTIVE_CHANNEL_ID}/message",
            json={
                "publicationId": "pub-human-1",
                "content": "Human message",
                "mentionedMemberIds": [agent_member_id],
            },
        )
        assert human_resp.status_code == 201
        human_msg = human_resp.json()
        assert human_msg["seq"] == 1
        assert len(human_msg["deliveries"]) == 1

        # 2. Agent posts a message mentioning human
        agent_msg = MessageService(scope, channel_id=ACTIVE_CHANNEL_ID).post_message(
            ROOM_ID,
            CreateMessage(
                publication_id="pub-agent-2",
                content="Agent reply",
                mentioned_member_ids=[user_member_id],
            ),
            member_id=agent_member_id,
        )
        assert agent_msg.seq == 2

        activity_before = client.get(f"/api/channel/{ACTIVE_CHANNEL_ID}/activity").json()
        assert activity_before["summary"]["totalMessages"] == 2
        assert activity_before["summary"]["pendingCount"] == 1
        event_cursor = activity_before["eventId"]

        queue_before = client.get(f"/api/channel/{ACTIVE_CHANNEL_ID}/queue").json()
        assert queue_before["totalMessages"] == 1
        assert [item["id"] for item in queue_before["messages"]] == [human_msg["id"]]

        # 3. Delete human message -> 204
        delete_human = client.delete(f"/api/channel/{ACTIVE_CHANNEL_ID}/message/{human_msg['id']}")
        assert delete_human.status_code == 204
        assert delete_human.content == b""

        # Disappears from list, single get, by-seq, queue, and activity summary
        list_after_human = client.get(f"/api/channel/{ACTIVE_CHANNEL_ID}/message").json()
        assert [item["id"] for item in list_after_human["messages"]] == [agent_msg.id]

        get_deleted = client.get(f"/api/channel/{ACTIVE_CHANNEL_ID}/message/{human_msg['id']}")
        assert get_deleted.status_code == 404
        assert get_deleted.json()["code"] == "message_not_found"

        get_by_seq = client.get(f"/api/channel/{ACTIVE_CHANNEL_ID}/message/by-seq/1")
        assert get_by_seq.status_code == 404
        assert get_by_seq.json()["code"] == "message_not_found"

        queue_after = client.get(f"/api/channel/{ACTIVE_CHANNEL_ID}/queue").json()
        assert queue_after["totalMessages"] == 0
        assert queue_after["messages"] == []

        activity_after = client.get(f"/api/channel/{ACTIVE_CHANNEL_ID}/activity").json()
        assert activity_after["summary"]["totalMessages"] == 1
        assert activity_after["summary"]["pendingCount"] == 0

        # Emits message_deleted event without triggering resyncRequired
        events_resp = client.get(
            f"/api/channel/{ACTIVE_CHANNEL_ID}/event",
            params={"after_event_id": event_cursor},
        )
        assert events_resp.status_code == 200
        events_body = events_resp.json()
        assert events_body["resyncRequired"] is False
        assert [
            (item["kind"], item["entityId"], item["messageId"]) for item in events_body["events"]
        ] == [("message_deleted", human_msg["id"], human_msg["id"])]

        # 4. Duplicate delete returns 404 message_not_found
        dup_delete = client.delete(f"/api/channel/{ACTIVE_CHANNEL_ID}/message/{human_msg['id']}")
        assert dup_delete.status_code == 404
        assert dup_delete.json()["code"] == "message_not_found"

        # 5. Replaying deleted message's publication_id preserves publication_cleared semantics
        replay_resp = client.post(
            f"/api/channel/{ACTIVE_CHANNEL_ID}/message",
            json={
                "publicationId": "pub-human-1",
                "content": "Human message",
                "mentionedMemberIds": [agent_member_id],
            },
        )
        assert replay_resp.status_code == 409
        assert replay_resp.json()["code"] == "publication_cleared"

        pub_lookup = client.get(f"/api/channel/{ACTIVE_CHANNEL_ID}/publication/pub-human-1")
        assert pub_lookup.status_code == 404
        assert pub_lookup.json()["code"] == "publication_not_found"

        # 6. Delete agent message -> 204
        delete_agent = client.delete(f"/api/channel/{ACTIVE_CHANNEL_ID}/message/{agent_msg.id}")
        assert delete_agent.status_code == 204

        # 7. Next posted message uses seq=3 (does not reuse deleted seq 1 or 2)
        next_msg_resp = client.post(
            f"/api/channel/{ACTIVE_CHANNEL_ID}/message",
            json={
                "publicationId": "pub-human-3",
                "content": "Third message",
                "mentionedMemberIds": [agent_member_id],
            },
        )
        assert next_msg_resp.status_code == 201
        assert next_msg_resp.json()["seq"] == 3


def test_delete_message_route_rejects_missing_channel_and_archived_channel() -> None:
    with _create_test_env() as (client, scope):
        # Insert a message into archived channel before testing deletion
        with scope.write() as repos:
            from conflua.domain.rooms.models import Message

            repos.messages.insert(
                ROOM_ID,
                ARCHIVED_CHANNEL_ID,
                Message(
                    id="archived-msg-1",
                    publication_id="pub-archived-1",
                    seq=1,
                    sender_id=f"user-{ARCHIVED_CHANNEL_ID}",
                    sender_name="用户",
                    content="Archived message",
                    mentioned_member_ids=[f"agent-{ARCHIVED_CHANNEL_ID}"],
                    recipient_ids=[f"agent-{ARCHIVED_CHANNEL_ID}"],
                    created_at=NOW,
                    deliveries=[],
                ),
            )

        # Archived channel -> 409 channel_archived
        archived_resp = client.delete(f"/api/channel/{ARCHIVED_CHANNEL_ID}/message/archived-msg-1")
        assert archived_resp.status_code == 409
        assert archived_resp.json()["code"] == "channel_archived"

        # Message remains readable in archived channel
        still_there = client.get(f"/api/channel/{ARCHIVED_CHANNEL_ID}/message/archived-msg-1")
        assert still_there.status_code == 200
        assert still_there.json()["id"] == "archived-msg-1"

        # Missing channel -> 404 channel_not_found
        missing_channel = client.delete("/api/channel/nonexistent-channel/message/msg-1")
        assert missing_channel.status_code == 404
        assert missing_channel.json()["code"] == "channel_not_found"
