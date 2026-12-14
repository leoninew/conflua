from collections.abc import Iterator
from contextlib import contextmanager
from datetime import UTC, datetime

import pytest
from sqlalchemy.engine import URL
from sqlalchemy.orm import Session

from conflua.infrastructure.persistence.orm.base import Base
from conflua.infrastructure.persistence.orm.dialect import create_sqlite_engine
from conflua.infrastructure.persistence.repositories import SQLAlchemyRepositories
from conflua.infrastructure.persistence.repositories.messages import SQLAlchemyMessageRepository
from conflua.infrastructure.persistence.schema.models import (
    ChannelRecord,
    MemberRecord,
    MessageRecipientRecord,
    MessageRecord,
    RoomRecord,
)

NOW = datetime(2026, 12, 14, 15, 0, tzinfo=UTC)
ROOM_ID = "room-1"
CHANNEL_ID = "ch-1"


@contextmanager
def _message_repo(
    seqs: list[int] | None = None,
    *,
    contents: dict[int, str] | None = None,
    publishers: dict[int, str] | None = None,
    recipients: dict[int, list[str]] | None = None,
    deleted_seqs: set[int] | None = None,
) -> Iterator[SQLAlchemyMessageRepository]:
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
            for member_id in ("alice", "bob", "carol"):
                session.add(
                    MemberRecord(
                        room_id=ROOM_ID,
                        channel_id=CHANNEL_ID,
                        id=member_id,
                        kind="agent",
                        name=member_id,
                        initials=member_id[:2],
                        presence="available",
                        activity="",
                        activity_source="codex",
                    )
                )
            session.flush()
            for seq in seqs or []:
                message_id = f"msg-{seq}"
                is_deleted = seq in (deleted_seqs or set())
                session.add(
                    MessageRecord(
                        room_id=ROOM_ID,
                        channel_id=CHANNEL_ID,
                        id=message_id,
                        seq=seq,
                        publisher_id=(publishers or {}).get(seq, "alice"),
                        content=(contents or {}).get(seq, f"Message {seq}"),
                        is_deleted=is_deleted,
                        deleted_at=NOW if is_deleted else None,
                    )
                )
            session.flush()
            for seq, member_ids in (recipients or {}).items():
                for position, member_id in enumerate(member_ids):
                    session.add(
                        MessageRecipientRecord(
                            room_id=ROOM_ID,
                            channel_id=CHANNEL_ID,
                            message_id=f"msg-{seq}",
                            member_id=member_id,
                            position=position,
                        )
                    )
            session.flush()
            yield SQLAlchemyRepositories(session).messages
    finally:
        engine.dispose()


def test_select_around_window_centered_and_boundary_backfill() -> None:
    with _message_repo(list(range(1, 13))) as repo:
        # Centered (limit=5 -> older_quota=3, newer_quota=2)
        centered, has_more, has_newer = repo.select_around_window(
            ROOM_ID, CHANNEL_ID, around_seq=6, limit=5
        )
        assert [m.seq for m in centered] == [4, 5, 6, 7, 8]
        assert has_more is True
        assert has_newer is True

        # Even limit (limit=6 -> older_quota=3, newer_quota=3)
        even_centered, has_more, has_newer = repo.select_around_window(
            ROOM_ID, CHANNEL_ID, around_seq=6, limit=6
        )
        assert [m.seq for m in even_centered] == [4, 5, 6, 7, 8, 9]
        assert has_more is True
        assert has_newer is True

        # Near-start boundary (around_seq=2, limit=6 -> older has 2, backfills 4 from newer)
        near_start, has_more, has_newer = repo.select_around_window(
            ROOM_ID, CHANNEL_ID, around_seq=2, limit=6
        )
        assert [m.seq for m in near_start] == [1, 2, 3, 4, 5, 6]
        assert has_more is False
        assert has_newer is True

        # Exact start boundary (around_seq=1, limit=5)
        at_start, has_more, has_newer = repo.select_around_window(
            ROOM_ID, CHANNEL_ID, around_seq=1, limit=5
        )
        assert [m.seq for m in at_start] == [1, 2, 3, 4, 5]
        assert has_more is False
        assert has_newer is True

        # Near-end boundary (around_seq=11, limit=6 -> newer has 1, backfills 5 from older)
        near_end, has_more, has_newer = repo.select_around_window(
            ROOM_ID, CHANNEL_ID, around_seq=11, limit=6
        )
        assert [m.seq for m in near_end] == [7, 8, 9, 10, 11, 12]
        assert has_more is True
        assert has_newer is False

        # Exact end boundary (around_seq=12, limit=5)
        at_end, has_more, has_newer = repo.select_around_window(
            ROOM_ID, CHANNEL_ID, around_seq=12, limit=5
        )
        assert [m.seq for m in at_end] == [8, 9, 10, 11, 12]
        assert has_more is True
        assert has_newer is False


def test_select_around_window_small_total_and_missing_seq_and_filters() -> None:
    with _message_repo(
        [1, 2, 3, 8, 9, 10],
        contents={
            1: "hit 1",
            2: "other",
            3: "hit 3",
            8: "hit 8",
            9: "hit 9",
            10: "hit 10",
        },
        publishers={1: "alice", 2: "alice", 3: "carol", 8: "carol", 9: "alice", 10: "carol"},
        recipients={3: ["bob"], 8: ["carol"], 10: ["bob"]},
        deleted_seqs={9},
    ) as repo:
        # Missing around_seq=5 in the middle still yields surrounding records
        gap, has_more, has_newer = repo.select_around_window(
            ROOM_ID, CHANNEL_ID, around_seq=5, limit=4
        )
        assert [m.seq for m in gap] == [2, 3, 8, 10]
        assert has_more is True
        assert has_newer is False

        # Missing around_seq beyond max seq falls back to newest records
        after_max, has_more, has_newer = repo.select_around_window(
            ROOM_ID, CHANNEL_ID, around_seq=999, limit=3
        )
        assert [m.seq for m in after_max] == [3, 8, 10]
        assert has_more is True
        assert has_newer is False

        # Missing around_seq before min seq (e.g. seq 1 filtered out by visibility/keyword)
        filtered, has_more, has_newer = repo.select_around_window(
            ROOM_ID,
            CHANNEL_ID,
            around_seq=1,
            visible_to_member_id="bob",
            keyword="hit",
            limit=2,
        )
        assert [m.seq for m in filtered] == [3, 10]
        assert has_more is False
        assert has_newer is False

    with _message_repo([]) as empty_repo:
        empty, has_more, has_newer = empty_repo.select_around_window(
            ROOM_ID, CHANNEL_ID, around_seq=1, limit=10
        )
        assert empty == []
        assert has_more is False
        assert has_newer is False


@pytest.mark.parametrize("limit", [1, 2])
def test_select_around_window_handles_small_limits(limit: int) -> None:
    with _message_repo([1, 2, 3, 4, 5]) as repo:
        rows, has_more, has_newer = repo.select_around_window(
            ROOM_ID, CHANNEL_ID, around_seq=3, limit=limit
        )
        expected = [3] if limit == 1 else [3, 4]
        assert [m.seq for m in rows] == expected
        assert has_more is True
        assert has_newer is True


def test_select_window_after_seq_forward_and_before_seq_compatibility() -> None:
    with _message_repo(list(range(1, 8))) as repo:
        # Forward page in the middle -> both has_more and has_newer are True
        page1, has_more, has_newer = repo.select_window(
            ROOM_ID, CHANNEL_ID, after_seq=2, forward=True, limit=3
        )
        assert [m.seq for m in page1] == [3, 4, 5]
        assert has_more is True
        assert has_newer is True

        # Forward page reaching end -> has_more True, has_newer False
        page2, has_more, has_newer = repo.select_window(
            ROOM_ID, CHANNEL_ID, after_seq=5, forward=True, limit=3
        )
        assert [m.seq for m in page2] == [6, 7]
        assert has_more is True
        assert has_newer is False

        # Forward page past end -> empty, has_more True, has_newer False
        past_end, has_more, has_newer = repo.select_window(
            ROOM_ID, CHANNEL_ID, after_seq=7, forward=True, limit=3
        )
        assert past_end == []
        assert has_more is True
        assert has_newer is False

        # Backward compatibility: default latest page (before_seq=None, forward=False)
        latest, has_more, has_newer = repo.select_window(ROOM_ID, CHANNEL_ID, limit=3)
        assert [m.seq for m in latest] == [5, 6, 7]
        assert has_more is True
        assert has_newer is False

        # Backward compatibility: before_seq=5
        older, has_more, has_newer = repo.select_window(ROOM_ID, CHANNEL_ID, before_seq=5, limit=3)
        assert [m.seq for m in older] == [2, 3, 4]
        assert has_more is True
        assert has_newer is True
