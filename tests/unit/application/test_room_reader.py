from unittest.mock import MagicMock, Mock

import pytest

from conflua.application.rooms.queries import RoomReader
from conflua.domain.rooms.errors import RoomNotFoundError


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
