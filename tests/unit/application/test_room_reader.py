from datetime import UTC, datetime
from unittest.mock import MagicMock, Mock

import pytest

from conflua.application.context.queries import ContextReader
from conflua.application.dto.messages import MessageSearchFilter
from conflua.application.dto.rooms import RoomActivity, RoomSummary
from conflua.application.rooms.queries import RoomReader
from conflua.application.tasks.ports import TaskRepository
from conflua.application.tasks.service import TaskService
from conflua.domain.rooms.errors import RoomInputError, RoomNotFoundError
from conflua.domain.rooms.models import Channel, Message


def test_snapshot_reads_metadata_and_filtered_messages_in_one_repository_scope(
    room_scope: MagicMock, repositories: Mock
) -> None:
    repositories.messages.select_window.return_value = ([], False, False)

    snapshot = RoomReader(room_scope).snapshot(
        "conflua", member_id="user", keyword="接口", before_seq=163, limit=20
    )

    assert snapshot.room.id == "conflua" and snapshot.messages == []
    room_scope.read.assert_called_once_with()
    repositories.messages.select_window.assert_called_once_with(
        "conflua",
        "channel-default",
        visible_to_member_id="user",
        keyword="接口",
        before_seq=163,
        forward=False,
        limit=20,
    )
    room_scope.write.assert_not_called()
    room_scope.read.return_value.__exit__.assert_called_once_with(None, None, None)


def test_activity_combines_channel_message_counts_and_event_cursor(
    room_scope: MagicMock, repositories: Mock
) -> None:
    repositories.messages.count.return_value = 7
    repositories.deliveries.status_counts.return_value = {"queued": 2, "received": 3}
    repositories.events.latest_event_id.return_value = 42

    activity = RoomReader(room_scope).activity("conflua")

    assert activity == RoomActivity(
        event_id=42,
        summary=RoomSummary(total_messages=7, queued_count=2, received_count=3),
    )
    repositories.messages.count.assert_called_once_with("conflua", "channel-default")
    repositories.deliveries.status_counts.assert_called_once_with("conflua", "channel-default")
    repositories.events.latest_event_id.assert_called_once_with("conflua", "channel-default")


def test_missing_room_does_not_expose_a_message_from_another_scope(
    room_scope: MagicMock, repositories: Mock
) -> None:
    repositories.rooms.room.side_effect = RoomNotFoundError("聊天室不存在")

    with pytest.raises(RoomNotFoundError):
        RoomReader(room_scope).message("missing", "message")

    repositories.messages.message.assert_not_called()


def test_each_event_poll_releases_its_repository_scope(
    room_scope: MagicMock, repositories: Mock
) -> None:
    reader = RoomReader(room_scope)

    reader.events("conflua", 160)
    reader.events("conflua", 163)

    assert room_scope.read.call_count == 2
    assert room_scope.read.return_value.__exit__.call_count == 2
    assert repositories.events.events.call_count == 2
    room_scope.write.assert_not_called()


def test_channel_message_heads_summary_reports_active_agent_session_flag(
    room_scope: MagicMock, repositories: Mock
) -> None:
    from conflua.domain.rooms.models import Channel

    repositories.channels.list_active_for_rooms.return_value = [
        Channel(
            id="channel-default",
            room_id="conflua",
            name="默认",
            description="",
            working_path="D:/Work",
            is_default=True,
            status="active",
        )
    ]
    repositories.members.human_member_ids.return_value = {("conflua", "channel-default"): "user"}
    repositories.messages.latest_seqs_excluding_publishers.return_value = {
        ("conflua", "channel-default"): 5
    }
    repositories.members.has_active_agent_sessions.return_value = False

    heads, has_active = RoomReader(room_scope).channel_message_heads_summary()
    assert len(heads) == 1 and heads[0].latest_seq == 5
    assert has_active is False

    repositories.members.has_active_agent_sessions.return_value = True
    _heads, has_active_after = RoomReader(room_scope).channel_message_heads_summary()
    assert has_active_after is True


def test_archived_worktree_reads_do_not_check_working_path_directory(
    room_scope: MagicMock, repositories: Mock
) -> None:
    archived = Channel(
        id="channel-archived",
        room_id="conflua",
        name="Archived Worktree",
        description="",
        working_path="d:/missing-worktree-dir",
        is_default=False,
        status="archived",
        workspace_kind="worktree",
        archived_at=datetime(2026, 12, 4, tzinfo=UTC),
    )
    repositories.channels.channel.side_effect = None
    repositories.channels.channel.return_value = archived
    repositories.tasks = Mock(spec=TaskRepository)
    repositories.tasks.list_tasks.return_value = []
    repositories.deliveries.active_message_ids.return_value = []

    reader = RoomReader(room_scope, channel_id="channel-archived")
    assert reader.snapshot("conflua").room.id == "conflua"
    assert reader.metadata("conflua").room.id == "conflua"
    assert reader.activity("conflua").event_id == 0
    assert reader.member_tree("conflua").groups == []
    assert reader.events("conflua", 0).events == []
    assert reader.queue("conflua").messages == []
    assert reader.page("conflua").messages == []
    assert (
        ContextReader(room_scope, "channel-archived").catalog("conflua", "user").working_path
        == "d:/missing-worktree-dir"
    )
    assert (
        TaskService(room_scope, MagicMock(), channel_id="channel-archived").list_tasks("conflua")
        == []
    )
    repositories.channels.working_path.assert_not_called()


def _message(seq: int) -> Message:
    return Message(
        id=f"msg-{seq}",
        seq=seq,
        sender_id="user",
        sender_name="",
        content=f"Body {seq}",
        mentioned_member_ids=[],
        recipient_ids=[],
        created_at=datetime(2026, 12, 14, 15, 0, tzinfo=UTC),
        deliveries=[],
    )


def test_page_and_snapshot_support_after_seq_and_around_seq_with_next_after_seq(
    room_scope: MagicMock, repositories: Mock
) -> None:
    repositories.messages.select_window.return_value = ([_message(6), _message(7)], True, True)
    page = RoomReader(room_scope).page("conflua", after_seq=5, limit=2)

    repositories.messages.select_window.assert_called_once_with(
        "conflua",
        "channel-default",
        visible_to_member_id=None,
        keyword=None,
        after_seq=5,
        forward=True,
        limit=2,
    )
    assert page.has_more is True
    assert page.next_before_seq == 6
    assert page.has_newer is True
    assert page.next_after_seq == 7
    assert page.model_dump(by_alias=True)["nextAfterSeq"] == 7

    repositories.messages.select_around_window.return_value = (
        [_message(4), _message(5), _message(6)],
        True,
        False,
    )
    snapshot = RoomReader(room_scope).snapshot("conflua", around_seq=5, limit=3)

    repositories.messages.select_around_window.assert_called_once_with(
        "conflua",
        "channel-default",
        around_seq=5,
        visible_to_member_id=None,
        keyword=None,
        limit=3,
    )
    assert snapshot.has_more is True
    assert snapshot.next_before_seq == 4
    assert snapshot.has_newer is False
    assert snapshot.next_after_seq is None
    assert snapshot.model_dump(by_alias=True)["nextAfterSeq"] is None


def test_page_handles_empty_result_with_has_more_without_index_error(
    room_scope: MagicMock, repositories: Mock
) -> None:
    repositories.messages.select_window.return_value = ([], True, True)
    page = RoomReader(room_scope).page("conflua", after_seq=99, limit=10)

    assert page.messages == []
    assert page.has_more is True
    assert page.next_before_seq is None
    assert page.has_newer is True
    assert page.next_after_seq is None


@pytest.mark.parametrize(
    ("before_seq", "after_seq", "around_seq"),
    [
        (10, 2, None),
        (10, None, 5),
        (None, 2, 5),
        (10, 2, 5),
    ],
)
def test_page_and_snapshot_reject_multiple_cursor_parameters(
    before_seq: int | None,
    after_seq: int | None,
    around_seq: int | None,
    room_scope: MagicMock,
    repositories: Mock,
) -> None:
    reader = RoomReader(room_scope)

    with pytest.raises(RoomInputError, match="只能指定一个") as page_exc:
        reader.page("conflua", before_seq=before_seq, after_seq=after_seq, around_seq=around_seq)
    assert page_exc.value.code == "validation_error"

    with pytest.raises(RoomInputError, match="只能指定一个") as snapshot_exc:
        reader.snapshot(
            "conflua", before_seq=before_seq, after_seq=after_seq, around_seq=around_seq
        )
    assert snapshot_exc.value.code == "validation_error"

    repositories.messages.select_window.assert_not_called()
    repositories.messages.select_around_window.assert_not_called()


def test_metadata_includes_sorted_active_joined_channels_on_sessions(
    room_scope: MagicMock, repositories: Mock
) -> None:
    earlier = datetime(2026, 12, 1, 9, 0, tzinfo=UTC)
    later = datetime(2026, 12, 2, 9, 0, tzinfo=UTC)
    repositories.channels.list_active.side_effect = None
    repositories.channels.list_active.return_value = [
        Channel(
            id="channel-web",
            room_id="conflua",
            name="Web",
            description="",
            working_path="d:/project",
            is_default=False,
            workspace_kind="existing",
            created_at=later,
        ),
        Channel(
            id="channel-api",
            room_id="conflua",
            name="API",
            description="",
            working_path="d:/project",
            is_default=False,
            workspace_kind="existing",
            created_at=earlier,
        ),
        Channel(
            id="channel-default",
            room_id="conflua",
            name="默认",
            description="",
            working_path="d:/project",
            is_default=True,
            workspace_kind="existing",
            created_at=later,
        ),
        Channel(
            id="channel-wt",
            room_id="conflua",
            name="Feature WT",
            description="",
            working_path="d:/project-wt",
            is_default=False,
            workspace_kind="worktree",
            created_at=earlier,
        ),
    ]
    repositories.members.active_bindings_in_room.side_effect = None
    repositories.members.active_bindings_in_room.return_value = [
        ("frontend-worker-session", "channel-web", "m-web"),
        ("frontend-worker-session", "channel-default", "frontend-worker"),
        ("frontend-worker-session", "channel-api", "m-api"),
        ("frontend-worker-session", "channel-archived", "m-archived"),
        ("backend-worker-session", "channel-wt", "m-wt"),
    ]

    metadata = RoomReader(room_scope).metadata("conflua")
    sessions_by_id = {session.id: session for session in metadata.sessions}

    assert sessions_by_id["frontend-worker-session"].model_dump(by_alias=True)[
        "joinedChannels"
    ] == [
        {
            "id": "channel-default",
            "name": "默认",
            "isDefault": True,
            "workspaceKind": "existing",
        },
        {
            "id": "channel-api",
            "name": "API",
            "isDefault": False,
            "workspaceKind": "existing",
        },
        {
            "id": "channel-web",
            "name": "Web",
            "isDefault": False,
            "workspaceKind": "existing",
        },
    ]
    assert sessions_by_id["backend-worker-session"].model_dump(by_alias=True)["joinedChannels"] == [
        {
            "id": "channel-wt",
            "name": "Feature WT",
            "isDefault": False,
            "workspaceKind": "worktree",
        }
    ]
    assert sessions_by_id["coordinator-session"].joined_channels == []


def test_room_reader_injects_repository_key_in_rooms_metadata_and_snapshot(
    room_scope: MagicMock, repositories: Mock
) -> None:
    resolver = Mock()
    resolver.resolve.return_value = "github.com/preflite/conflua"
    reader = RoomReader(room_scope, repository_resolver=resolver)

    rooms = reader.rooms()
    assert len(rooms) == 1
    assert rooms[0].repository_key == "github.com/preflite/conflua"
    assert rooms[0].model_dump(by_alias=True)["repositoryKey"] == "github.com/preflite/conflua"

    metadata = reader.metadata("conflua")
    assert metadata.room.repository_key == "github.com/preflite/conflua"

    snapshot = reader.for_channel("channel-default").snapshot("conflua")
    assert snapshot.room.repository_key == "github.com/preflite/conflua"
    assert resolver.resolve.call_count == 3


def test_page_passes_validated_search_filter_and_rejects_invalid_bounds(
    room_scope: MagicMock, repositories: Mock
) -> None:
    repositories.messages.select_window.return_value = ([_message(4)], False, False)
    search_filter = MessageSearchFilter(
        sender_ids=(" user ", "user"),
        terms=("hello", "  "),
        seq_min=2,
        seq_max=6,
    )

    page = RoomReader(room_scope).page("conflua", search_filter=search_filter, limit=10)

    assert [m.seq for m in page.messages] == [4]
    repositories.messages.select_window.assert_called_once_with(
        "conflua",
        "channel-default",
        visible_to_member_id=None,
        keyword=None,
        search_filter=MessageSearchFilter(
            sender_ids=("user",),
            terms=("hello",),
            seq_min=2,
            seq_max=6,
        ),
        before_seq=None,
        forward=False,
        limit=10,
    )

    with pytest.raises(RoomInputError, match="seq_min") as seq_exc:
        RoomReader(room_scope).page(
            "conflua", search_filter=MessageSearchFilter(seq_min=10, seq_max=2)
        )
    assert seq_exc.value.code == "validation_error"

    with pytest.raises(RoomInputError, match="after") as time_exc:
        RoomReader(room_scope).page(
            "conflua",
            search_filter=MessageSearchFilter(
                created_after=datetime(2026, 12, 26, tzinfo=UTC),
                created_before=datetime(2026, 12, 26, tzinfo=UTC),
            ),
        )
    assert time_exc.value.code == "validation_error"
