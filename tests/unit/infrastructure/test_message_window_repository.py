from collections.abc import Iterator
from contextlib import contextmanager
from datetime import UTC, datetime, timedelta

import pytest
from sqlalchemy.engine import URL
from sqlalchemy.orm import Session

from conflua.application.dto.messages import MessageSearchFilter
from conflua.infrastructure.persistence.orm.base import Base
from conflua.infrastructure.persistence.orm.dialect import create_sqlite_engine
from conflua.infrastructure.persistence.repositories import SQLAlchemyRepositories
from conflua.infrastructure.persistence.repositories.messages import SQLAlchemyMessageRepository
from conflua.infrastructure.persistence.schema.models import (
    ChannelRecord,
    MemberGroupRecord,
    MemberRecord,
    MessageGroupMentionRecord,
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
    group_mentions: dict[int, list[tuple[str, str]]] | None = None,
    replies: dict[int, int] | None = None,
    created_ats: dict[int, datetime] | None = None,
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
            seen_groups: dict[str, str] = {}
            for pairs in (group_mentions or {}).values():
                for group_id, group_name in pairs:
                    seen_groups.setdefault(group_id, group_name)
            for group_id, group_name in seen_groups.items():
                session.add(
                    MemberGroupRecord(
                        room_id=ROOM_ID,
                        channel_id=CHANNEL_ID,
                        id=group_id,
                        name=group_name,
                        parent_group_id=None,
                    )
                )
            session.flush()
            for seq in seqs or []:
                message_id = f"msg-{seq}"
                is_deleted = seq in (deleted_seqs or set())
                reply_target = (replies or {}).get(seq)
                session.add(
                    MessageRecord(
                        room_id=ROOM_ID,
                        channel_id=CHANNEL_ID,
                        id=message_id,
                        seq=seq,
                        publisher_id=(publishers or {}).get(seq, "alice"),
                        content=(contents or {}).get(seq, f"Message {seq}"),
                        reply_to_message_id=f"msg-{reply_target}" if reply_target else None,
                        created_at=(created_ats or {}).get(seq, NOW),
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
            for seq, pairs in (group_mentions or {}).items():
                for position, (group_id, group_name) in enumerate(pairs):
                    session.add(
                        MessageGroupMentionRecord(
                            room_id=ROOM_ID,
                            channel_id=CHANNEL_ID,
                            message_id=f"msg-{seq}",
                            group_id=group_id,
                            group_name=group_name,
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


def test_select_window_structured_search_filters() -> None:
    day1 = datetime(2026, 12, 20, 8, 0, tzinfo=UTC)
    day2 = datetime(2026, 12, 21, 8, 0, tzinfo=UTC)
    day3 = datetime(2026, 12, 22, 8, 0, tzinfo=UTC)
    with _message_repo(
        [1, 2, 3, 4, 5, 6],
        publishers={1: "alice", 2: "bob", 3: "carol", 4: "alice", 5: "bob", 6: "alice"},
        recipients={1: ["bob"], 2: ["carol"], 3: ["alice"], 4: ["bob", "carol"], 5: ["alice"]},
        group_mentions={
            2: [("grp-dev", "DevTeam")],
            5: [("grp-qa", "QA小组")],
        },
        replies={2: 1, 5: 3},
        created_ats={
            1: day1,
            2: day1 + timedelta(hours=2),
            3: day2,
            4: day2 + timedelta(hours=3),
            5: day3,
            6: day3 + timedelta(hours=1),
        },
        contents={
            1: "Deploy FAILED with 100%_error",
            2: "Reply with code\n```py\nprint('ok')\n```",
            3: "Plain note with image ![shot](/api/channel/ch-1/image/img-1)",
            4: "deploy retry succeeded",
            5: "QA check deploy failed again",
            6: "Status update only",
        },
    ) as repo:
        # Sender OR + exclude sender
        rows, _, _ = repo.select_window(
            ROOM_ID,
            CHANNEL_ID,
            search_filter=MessageSearchFilter(sender_ids=("alice", "carol")),
            limit=10,
        )
        assert [m.seq for m in rows] == [1, 3, 4, 6]

        rows, _, _ = repo.select_window(
            ROOM_ID,
            CHANNEL_ID,
            search_filter=MessageSearchFilter(exclude_sender_ids=("alice",)),
            limit=10,
        )
        assert [m.seq for m in rows] == [2, 3, 5]

        # Recipient OR group name (case-insensitive) + exclusions
        rows, _, _ = repo.select_window(
            ROOM_ID,
            CHANNEL_ID,
            search_filter=MessageSearchFilter(
                recipient_ids=("alice",),
                group_names=("devteam",),
            ),
            limit=10,
        )
        assert [m.seq for m in rows] == [2, 3, 5]

        rows, _, _ = repo.select_window(
            ROOM_ID,
            CHANNEL_ID,
            search_filter=MessageSearchFilter(
                exclude_recipient_ids=("bob",),
                exclude_group_names=("qa小组",),
            ),
            limit=10,
        )
        assert [m.seq for m in rows] == [2, 3, 6]

        # Multi-term AND (case-insensitive) + literal %/_ safety + exclude term
        rows, _, _ = repo.select_window(
            ROOM_ID,
            CHANNEL_ID,
            search_filter=MessageSearchFilter(
                terms=("deploy", "failed"),
                exclude_terms=("again",),
            ),
            limit=10,
        )
        assert [m.seq for m in rows] == [1]

        rows, _, _ = repo.select_window(
            ROOM_ID,
            CHANNEL_ID,
            search_filter=MessageSearchFilter(terms=("100%_ERROR",)),
            limit=10,
        )
        assert [m.seq for m in rows] == [1]

        # Date boundaries [after, before) + seq range
        rows, _, _ = repo.select_window(
            ROOM_ID,
            CHANNEL_ID,
            search_filter=MessageSearchFilter(created_after=day2, created_before=day3),
            limit=10,
        )
        assert [m.seq for m in rows] == [3, 4]

        rows, _, _ = repo.select_window(
            ROOM_ID,
            CHANNEL_ID,
            search_filter=MessageSearchFilter(seq_min=2, seq_max=4),
            limit=10,
        )
        assert [m.seq for m in rows] == [2, 3, 4]

        # Content flags (reply / code / image) positive and negative
        rows, _, _ = repo.select_window(
            ROOM_ID,
            CHANNEL_ID,
            search_filter=MessageSearchFilter(has_reply=True, has_code=True),
            limit=10,
        )
        assert [m.seq for m in rows] == [2]

        rows, _, _ = repo.select_window(
            ROOM_ID,
            CHANNEL_ID,
            search_filter=MessageSearchFilter(has_image=True),
            limit=10,
        )
        assert [m.seq for m in rows] == [3]

        rows, _, _ = repo.select_window(
            ROOM_ID,
            CHANNEL_ID,
            search_filter=MessageSearchFilter(has_reply=False, has_image=False, has_code=False),
            limit=10,
        )
        assert [m.seq for m in rows] == [1, 4, 6]

        # Pagination with search_filter + legacy keyword unchanged
        page1, has_more, _ = repo.select_window(
            ROOM_ID,
            CHANNEL_ID,
            search_filter=MessageSearchFilter(sender_ids=("alice",)),
            limit=2,
        )
        assert [m.seq for m in page1] == [4, 6]
        assert has_more is True

        page2, has_more, has_newer = repo.select_window(
            ROOM_ID,
            CHANNEL_ID,
            search_filter=MessageSearchFilter(sender_ids=("alice",)),
            before_seq=4,
            limit=2,
        )
        assert [m.seq for m in page2] == [1]
        assert has_more is False
        assert has_newer is True

        # Legacy keyword stays literal substring (case-sensitive)
        legacy_exact, _, _ = repo.select_window(ROOM_ID, CHANNEL_ID, keyword="FAILED", limit=10)
        assert [m.seq for m in legacy_exact] == [1]
        legacy_lower, _, _ = repo.select_window(ROOM_ID, CHANNEL_ID, keyword="failed", limit=10)
        assert [m.seq for m in legacy_lower] == [5]
