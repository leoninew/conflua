from pathlib import Path
from unittest.mock import Mock

import pytest
from sqlalchemy import select

from conflua.application.channels.ports import WorktreeDriver
from conflua.application.channels.service import ChannelService
from conflua.application.dto.channels import CreateChannel
from conflua.application.dto.rooms import CreateRoom
from conflua.application.rooms.service import RoomService
from conflua.infrastructure.persistence.dependencies import (
    create_operation_guard,
    create_repository_scope,
)
from conflua.infrastructure.persistence.orm.database import Database
from conflua.infrastructure.persistence.schema.models import ChannelRecord, MemberRecord, RoomRecord

pytestmark = pytest.mark.integration


def test_room_and_independent_channel_have_distinct_scoped_humans(
    file_database: Database, tmp_path: Path
) -> None:
    database = file_database
    guard = create_operation_guard(database)
    scope = create_repository_scope(database)
    room_input = CreateRoom(name="Room", workspace_path=tmp_path.as_posix())
    git = Mock(spec=WorktreeDriver)
    channels = ChannelService(scope, guard, git, tmp_path / "worktrees")
    room_transaction = database.request_transaction()
    try:
        room = RoomService(create_repository_scope(database, room_transaction), guard).create_room(
            room_input
        )
        with database.read() as session:
            assert session.get(RoomRecord, room.id) is None
        room_transaction.finish(commit=True)
    finally:
        room_transaction.finish(commit=False)

    (default,) = channels.channels(room.id)
    assert default.is_default and default.room_id == room.id
    issued = channels.issue_id(room.id)
    with database.read() as session:
        assert session.get(ChannelRecord, (room.id, issued.channel_id)) is None

    channel_transaction = database.request_transaction()
    try:
        service = ChannelService(
            create_repository_scope(database, channel_transaction),
            guard,
            git,
            tmp_path / "worktrees",
        )
        created = service.create(
            room.id, CreateChannel(name="Another", channel_id=issued.channel_id)
        )
        assert channels.channels(room.id) == [default]
        channel_transaction.finish(commit=True)
    finally:
        channel_transaction.finish(commit=False)

    assert created.id == issued.channel_id and not created.is_default
    assert channels.channels(room.id) == [default, created]
    human_ids: set[str] = set()
    for channel in (default, created):
        with database.read() as session:
            human_id = session.scalars(
                select(MemberRecord.id).where(
                    MemberRecord.room_id == room.id,
                    MemberRecord.channel_id == channel.id,
                    MemberRecord.kind == "human",
                )
            ).one()
        human_ids.add(human_id)
    assert len(human_ids) == 2
