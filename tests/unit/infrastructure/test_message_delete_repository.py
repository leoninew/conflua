from collections.abc import Iterator
from contextlib import contextmanager
from datetime import UTC, datetime

from sqlalchemy.engine import URL
from sqlalchemy.orm import Session

from conflua.infrastructure.persistence.orm.base import Base
from conflua.infrastructure.persistence.orm.dialect import create_sqlite_engine
from conflua.infrastructure.persistence.repositories import SQLAlchemyRepositories
from conflua.infrastructure.persistence.schema.models import (
    ChannelRecord,
    DeliveryRecord,
    MemberRecord,
    MessageRecord,
    RoomRecord,
    SessionRecord,
)

NOW = datetime(2026, 12, 16, 16, 0, tzinfo=UTC)
DELETED_AT = datetime(2026, 12, 16, 16, 5, tzinfo=UTC)
ROOM_ID = "room-1"
CHANNEL_ID = "ch-1"


@contextmanager
def _repositories() -> Iterator[SQLAlchemyRepositories]:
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
                    SessionRecord(
                        room_id=ROOM_ID,
                        id="sess-alice",
                        name="alice",
                        provider="codex",
                        runtime="codex",
                        presence="available",
                    ),
                    SessionRecord(
                        room_id=ROOM_ID,
                        id="sess-bob",
                        name="bob",
                        provider="codex",
                        runtime="codex",
                        presence="available",
                    ),
                ]
            )
            session.flush()
            session.add_all(
                [
                    MemberRecord(
                        room_id=ROOM_ID,
                        channel_id=CHANNEL_ID,
                        id="user",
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
                        id="alice",
                        kind="agent",
                        session_id="sess-alice",
                        name="alice",
                        initials="al",
                        presence="available",
                        activity="",
                        activity_source="codex",
                    ),
                    MemberRecord(
                        room_id=ROOM_ID,
                        channel_id=CHANNEL_ID,
                        id="bob",
                        kind="agent",
                        session_id="sess-bob",
                        name="bob",
                        initials="bo",
                        presence="available",
                        activity="",
                        activity_source="codex",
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
                        publisher_id="user",
                        publication_id="pub-1",
                        content="First message",
                        created_at=NOW,
                    ),
                    MessageRecord(
                        room_id=ROOM_ID,
                        channel_id=CHANNEL_ID,
                        id="msg-2",
                        seq=2,
                        publisher_id="alice",
                        publication_id="pub-2",
                        content="Second message",
                        created_at=NOW,
                    ),
                ]
            )
            session.flush()
            session.add_all(
                [
                    DeliveryRecord(
                        room_id=ROOM_ID,
                        channel_id=CHANNEL_ID,
                        id="del-1",
                        message_id="msg-1",
                        target_member_id="alice",
                        target_session_id="sess-alice",
                        status="pending",
                        client_message_id="cm-1",
                        updated_at=NOW,
                    ),
                    DeliveryRecord(
                        room_id=ROOM_ID,
                        channel_id=CHANNEL_ID,
                        id="del-2",
                        message_id="msg-1",
                        target_member_id="bob",
                        target_session_id="sess-bob",
                        status="received",
                        client_message_id="cm-2",
                        updated_at=NOW,
                    ),
                    DeliveryRecord(
                        room_id=ROOM_ID,
                        channel_id=CHANNEL_ID,
                        id="del-3",
                        message_id="msg-2",
                        target_member_id="bob",
                        target_session_id="sess-bob",
                        status="queued",
                        client_message_id="cm-3",
                        updated_at=NOW,
                    ),
                ]
            )
            session.flush()
            yield SQLAlchemyRepositories(session)
    finally:
        engine.dispose()


def test_mark_deleted_and_soft_delete_by_message_isolate_target_and_preserve_seq() -> None:
    with _repositories() as repos:
        assert repos.messages.mark_deleted(ROOM_ID, CHANNEL_ID, "msg-1", DELETED_AT) is True
        assert repos.messages.mark_deleted(ROOM_ID, CHANNEL_ID, "msg-1", DELETED_AT) is False
        assert repos.messages.mark_deleted(ROOM_ID, CHANNEL_ID, "missing", DELETED_AT) is False

        assert repos.messages.message_exists(ROOM_ID, CHANNEL_ID, "msg-1") is False
        assert repos.messages.message(ROOM_ID, CHANNEL_ID, "msg-1") is None
        assert repos.messages.message_id_by_seq(ROOM_ID, CHANNEL_ID, 1) is None
        assert repos.messages.count(ROOM_ID, CHANNEL_ID) == 1
        assert repos.messages.next_seq(ROOM_ID, CHANNEL_ID) == 3

        # publication lookup still finds the soft-deleted record so replay sees publication_cleared
        deleted_pub = repos.messages.publication(ROOM_ID, CHANNEL_ID, "user", "pub-1")
        assert deleted_pub is not None
        assert deleted_pub.id == "msg-1"

        removed_deliveries = repos.deliveries.soft_delete_by_message(
            ROOM_ID, CHANNEL_ID, "msg-1", DELETED_AT
        )
        assert removed_deliveries == 2
        assert (
            repos.deliveries.soft_delete_by_message(ROOM_ID, CHANNEL_ID, "msg-1", DELETED_AT) == 0
        )

        # Active queue and summary status counts only retain msg-2's delivery
        assert repos.deliveries.active_message_ids(ROOM_ID, CHANNEL_ID) == ["msg-2"]
        assert repos.deliveries.status_counts(ROOM_ID, CHANNEL_ID) == {"queued": 1}

        # Deleting the latest message still keeps next_seq monotonic (does not reuse seq 2)
        assert repos.messages.mark_deleted(ROOM_ID, CHANNEL_ID, "msg-2", DELETED_AT) is True
        assert (
            repos.deliveries.soft_delete_by_message(ROOM_ID, CHANNEL_ID, "msg-2", DELETED_AT) == 1
        )
        assert repos.messages.count(ROOM_ID, CHANNEL_ID) == 0
        assert repos.messages.next_seq(ROOM_ID, CHANNEL_ID) == 3
        assert repos.deliveries.active_message_ids(ROOM_ID, CHANNEL_ID) == []
        assert repos.deliveries.status_counts(ROOM_ID, CHANNEL_ID) == {}
