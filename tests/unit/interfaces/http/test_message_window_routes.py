import logging
from collections.abc import Iterator
from contextlib import contextmanager
from datetime import UTC, datetime, timedelta
from pathlib import Path
from unittest.mock import Mock

from fastapi import FastAPI
from fastapi.testclient import TestClient
from sqlalchemy.engine import URL
from sqlalchemy.orm import Session

from conflua.application.channels.ports import WorktreeDriver
from conflua.application.channels.service import ChannelService
from conflua.application.persistence import Repositories
from conflua.application.rooms.queries import RoomReader
from conflua.application.transactions import OperationGuard, RepositoryScope
from conflua.infrastructure.persistence.orm.base import Base
from conflua.infrastructure.persistence.orm.dialect import create_sqlite_engine
from conflua.infrastructure.persistence.repositories import SQLAlchemyRepositories
from conflua.infrastructure.persistence.schema.models import (
    ChannelRecord,
    MemberGroupRecord,
    MemberRecord,
    MessageGroupMentionRecord,
    MessageRecipientRecord,
    MessageRecord,
    RoomRecord,
)
from conflua.interfaces.http.channels.dependencies import get_channel_queries
from conflua.interfaces.http.channels.routes import router as channel_router
from conflua.interfaces.http.exception_handlers import register_exception_handlers
from conflua.interfaces.http.messages.routes import router as message_router
from conflua.interfaces.http.persistence import (
    get_request_management_room_id,
    get_request_room_id,
)
from conflua.interfaces.http.rooms.dependencies import (
    get_management_room_queries,
    get_room_queries,
)

ROOM_ID = "0SF45S15802YH"
CHANNEL_ID = "0SF45S15802YK"
NOW = datetime(2026, 12, 14, 15, 0, tzinfo=UTC)


class _EngineScope(RepositoryScope[Repositories]):
    def __init__(self, session: Session) -> None:
        self._session = session

    @contextmanager
    def read(self) -> Iterator[Repositories]:
        yield SQLAlchemyRepositories(self._session)

    @contextmanager
    def write(self) -> Iterator[Repositories]:
        yield SQLAlchemyRepositories(self._session)


def _create_test_client() -> Iterator[TestClient]:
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
            session.add(
                ChannelRecord(
                    room_id=ROOM_ID,
                    id=CHANNEL_ID,
                    name="默认",
                    is_default=True,
                    status="active",
                    workspace_kind="existing",
                )
            )
            session.flush()
            session.add(
                MemberRecord(
                    room_id=ROOM_ID,
                    channel_id=CHANNEL_ID,
                    id="user-1",
                    kind="human",
                    name="用户",
                    initials="用户",
                    presence="available",
                    activity="",
                    activity_source="human",
                )
            )
            session.flush()
            session.add_all(
                MessageRecord(
                    room_id=ROOM_ID,
                    channel_id=CHANNEL_ID,
                    id=f"msg-{seq}",
                    seq=seq,
                    publisher_id="user-1",
                    content=f"Message {seq}",
                    created_at=NOW,
                )
                for seq in range(1, 11)
            )
            session.flush()

            scope = _EngineScope(session)
            reader = RoomReader(scope, channel_id=CHANNEL_ID)
            channel_service = ChannelService(
                scope,
                Mock(spec=OperationGuard),
                Mock(spec=WorktreeDriver),
                Path("d:/project"),
            )

            app = FastAPI()
            app.state.logger = logging.getLogger(__name__)
            app.include_router(message_router, prefix="/api")
            app.include_router(channel_router, prefix="/api")
            register_exception_handlers(app)
            app.dependency_overrides[get_request_management_room_id] = lambda: ROOM_ID
            app.dependency_overrides[get_request_room_id] = lambda: ROOM_ID
            app.dependency_overrides[get_management_room_queries] = lambda: reader
            app.dependency_overrides[get_room_queries] = lambda: reader
            app.dependency_overrides[get_channel_queries] = lambda: channel_service
            with TestClient(app) as client:
                yield client
    finally:
        engine.dispose()


def test_message_and_snapshot_routes_support_around_seq_after_seq_and_before_seq() -> None:
    for client in _create_test_client():
        around_resp = client.get(
            f"/api/channel/{CHANNEL_ID}/message",
            params={"around_seq": 5, "limit": 4},
        )
        assert around_resp.status_code == 200
        around_body = around_resp.json()
        assert [item["seq"] for item in around_body["messages"]] == [4, 5, 6, 7]
        assert around_body["hasMore"] is True
        assert around_body["nextBeforeSeq"] == 4
        assert around_body["hasNewer"] is True
        assert around_body["nextAfterSeq"] == 7

        snapshot_around = client.get(
            f"/api/channel/{CHANNEL_ID}/snapshot",
            params={"around_seq": 2, "limit": 4},
        )
        assert snapshot_around.status_code == 200
        snap_body = snapshot_around.json()
        assert [item["seq"] for item in snap_body["messages"]] == [1, 2, 3, 4]
        assert snap_body["hasMore"] is False
        assert snap_body["nextBeforeSeq"] is None
        assert snap_body["hasNewer"] is True
        assert snap_body["nextAfterSeq"] == 4

        after_resp = client.get(
            f"/api/channel/{CHANNEL_ID}/message",
            params={"after_seq": 7, "limit": 2},
        )
        assert after_resp.status_code == 200
        after_body = after_resp.json()
        assert [item["seq"] for item in after_body["messages"]] == [8, 9]
        assert after_body["hasMore"] is True
        assert after_body["nextBeforeSeq"] == 8
        assert after_body["hasNewer"] is True
        assert after_body["nextAfterSeq"] == 9

        tail_resp = client.get(
            f"/api/channel/{CHANNEL_ID}/message",
            params={"after_seq": 9, "limit": 5},
        )
        assert tail_resp.status_code == 200
        tail_body = tail_resp.json()
        assert [item["seq"] for item in tail_body["messages"]] == [10]
        assert tail_body["hasMore"] is True
        assert tail_body["nextBeforeSeq"] == 10
        assert tail_body["hasNewer"] is False
        assert tail_body["nextAfterSeq"] is None

        before_resp = client.get(
            f"/api/channel/{CHANNEL_ID}/message",
            params={"before_seq": 6, "limit": 3},
        )
        assert before_resp.status_code == 200
        before_body = before_resp.json()
        assert [item["seq"] for item in before_body["messages"]] == [3, 4, 5]
        assert before_body["hasMore"] is True
        assert before_body["nextBeforeSeq"] == 3
        assert before_body["hasNewer"] is True
        assert before_body["nextAfterSeq"] == 5


def test_message_and_snapshot_routes_reject_mutually_exclusive_cursors() -> None:
    for client in _create_test_client():
        for path in (
            f"/api/channel/{CHANNEL_ID}/message",
            f"/api/channel/{CHANNEL_ID}/snapshot",
        ):
            for params in (
                {"before_seq": 5, "after_seq": 2},
                {"before_seq": 5, "around_seq": 3},
                {"after_seq": 2, "around_seq": 3},
                {"before_seq": 5, "after_seq": 2, "around_seq": 3},
            ):
                resp = client.get(path, params=params)
                assert resp.status_code == 422
                body = resp.json()
                assert body["code"] == "validation_error"
                assert "只能指定一个" in body["error"]


def test_message_route_supports_structured_search_query_params_and_validation() -> None:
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
            session.add(
                ChannelRecord(
                    room_id=ROOM_ID,
                    id=CHANNEL_ID,
                    name="默认",
                    is_default=True,
                    status="active",
                    workspace_kind="existing",
                )
            )
            session.flush()
            session.add_all(
                [
                    MemberRecord(
                        room_id=ROOM_ID,
                        channel_id=CHANNEL_ID,
                        id="user-1",
                        kind="human",
                        name="用户",
                        initials="用户",
                        presence="available",
                        activity="",
                        activity_source="human",
                    ),
                    MemberRecord(
                        room_id=ROOM_ID,
                        channel_id=CHANNEL_ID,
                        id="agent-1",
                        kind="agent",
                        name="开发",
                        initials="开发",
                        presence="available",
                        activity="",
                        activity_source="codex",
                    ),
                    MemberGroupRecord(
                        room_id=ROOM_ID,
                        channel_id=CHANNEL_ID,
                        id="grp-1",
                        name="核心组",
                        parent_group_id=None,
                    ),
                ]
            )
            session.flush()
            session.add_all(
                [
                    MessageRecord(
                        room_id=ROOM_ID,
                        channel_id=CHANNEL_ID,
                        id="msg-1",
                        seq=1,
                        publisher_id="user-1",
                        content="Deploy Alpha failed",
                        created_at=NOW,
                    ),
                    MessageRecord(
                        room_id=ROOM_ID,
                        channel_id=CHANNEL_ID,
                        id="msg-2",
                        seq=2,
                        publisher_id="agent-1",
                        reply_to_message_id="msg-1",
                        content="Fixed Alpha\n```ts\nconst x = 1;\n```",
                        created_at=NOW + timedelta(days=1),
                    ),
                    MessageRecord(
                        room_id=ROOM_ID,
                        channel_id=CHANNEL_ID,
                        id="msg-3",
                        seq=3,
                        publisher_id="agent-1",
                        content="Screenshot ![ui](/api/channel/0SF45S15802YK/image/img-1)",
                        created_at=NOW + timedelta(days=2),
                    ),
                ]
            )
            session.flush()
            session.add_all(
                [
                    MessageRecipientRecord(
                        room_id=ROOM_ID,
                        channel_id=CHANNEL_ID,
                        message_id="msg-1",
                        member_id="agent-1",
                        position=0,
                    ),
                    MessageGroupMentionRecord(
                        room_id=ROOM_ID,
                        channel_id=CHANNEL_ID,
                        message_id="msg-2",
                        group_id="grp-1",
                        group_name="核心组",
                        position=0,
                    ),
                ]
            )
            session.flush()

            scope = _EngineScope(session)
            reader = RoomReader(scope, channel_id=CHANNEL_ID)
            app = FastAPI()
            app.state.logger = logging.getLogger(__name__)
            app.include_router(message_router, prefix="/api")
            register_exception_handlers(app)
            app.dependency_overrides[get_request_management_room_id] = lambda: ROOM_ID
            app.dependency_overrides[get_management_room_queries] = lambda: reader

            with TestClient(app) as client:
                resp = client.get(
                    f"/api/channel/{CHANNEL_ID}/message",
                    params=[
                        ("sender_id", "agent-1"),
                        ("group_name", "核心组"),
                        ("term", "alpha"),
                        ("term", "fixed"),
                        ("has_reply", "true"),
                        ("has_code", "true"),
                    ],
                )
                assert resp.status_code == 200
                assert [item["seq"] for item in resp.json()["messages"]] == [2]

                date_resp = client.get(
                    f"/api/channel/{CHANNEL_ID}/message",
                    params={
                        "after": (NOW + timedelta(hours=12)).isoformat(),
                        "before": (NOW + timedelta(days=1, hours=12)).isoformat(),
                    },
                )
                assert date_resp.status_code == 200
                assert [item["seq"] for item in date_resp.json()["messages"]] == [2]

                img_resp = client.get(
                    f"/api/channel/{CHANNEL_ID}/message",
                    params={"has_image": "true", "seq_min": 2, "seq_max": 3},
                )
                assert img_resp.status_code == 200
                assert [item["seq"] for item in img_resp.json()["messages"]] == [3]

                bad_seq = client.get(
                    f"/api/channel/{CHANNEL_ID}/message",
                    params={"seq_min": 5, "seq_max": 2},
                )
                assert bad_seq.status_code == 422
                assert bad_seq.json()["code"] == "validation_error"

                bad_time = client.get(
                    f"/api/channel/{CHANNEL_ID}/message",
                    params={"after": NOW.isoformat(), "before": NOW.isoformat()},
                )
                assert bad_time.status_code == 422
                assert bad_time.json()["code"] == "validation_error"

                too_many = client.get(
                    f"/api/channel/{CHANNEL_ID}/message",
                    params=[("term", f"t{i}") for i in range(21)],
                )
                assert too_many.status_code == 422
                assert too_many.json()["code"] == "validation_error"
    finally:
        engine.dispose()
