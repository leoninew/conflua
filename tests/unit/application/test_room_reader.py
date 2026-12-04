from datetime import UTC, datetime
from unittest.mock import MagicMock, Mock

import pytest

from conflua.application.context.queries import ContextReader
from conflua.application.dto.rooms import RoomActivity, RoomSummary
from conflua.application.rooms.queries import RoomReader
from conflua.application.tasks.ports import TaskRepository
from conflua.application.tasks.service import TaskService
from conflua.domain.rooms.errors import RoomNotFoundError
from conflua.domain.rooms.models import Channel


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
