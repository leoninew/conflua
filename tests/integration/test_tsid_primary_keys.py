from pathlib import Path
from unittest.mock import Mock

import pytest

from conflua.application.dto.members import BindMember, CreateMember, SessionInfo
from conflua.application.dto.messages import CreateMessage
from conflua.application.dto.rooms import CreateRoom
from conflua.application.members.service import MemberService
from conflua.application.members.sessions import SessionDriver
from conflua.application.messages.service import MessageService
from conflua.application.rooms.queries import RoomReader
from conflua.application.rooms.service import RoomService
from conflua.domain.identifiers import is_tsid, new_tsid
from conflua.domain.rooms import rules
from conflua.infrastructure.persistence.dependencies import (
    create_operation_guard,
    create_repository_scope,
)
from conflua.infrastructure.persistence.orm.database import Database

pytestmark = pytest.mark.integration


def test_publication_persists_tsids_and_paginates_by_sequence(
    database: Database,
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    scope = create_repository_scope(database)
    guard = create_operation_guard(database)
    rooms = RoomService(scope, guard)
    queries = RoomReader(scope)
    room = rooms.create_room(CreateRoom(name="TSID", workspace_path=str(tmp_path)))
    driver = Mock(spec=SessionDriver)
    driver.inspect.return_value = SessionInfo(
        id="00000000-0000-4000-8000-000000000001",
        provider="codex",
        name="Test agent",
        status="idle",
        cwd=str(tmp_path),
    )
    members = MemberService(scope, guard, driver)
    member = members.create_member(room.id, CreateMember(name="Test agent"))
    members.bind(room.id, member.id, BindMember(session_id=driver.inspect.return_value.id))

    service = MessageService(scope)
    initial = CreateMessage(
        publication_id="first", content="First", mentioned_member_ids=[member.id]
    )
    first = service.post_message(room.id, initial)
    (delivery,) = first.deliveries
    assert is_tsid(first.id) and is_tsid(delivery.id)
    assert service.post_message(room.id, initial).id == first.id

    (saved,) = queries.page(room.id).messages
    assert saved.id == first.id and saved.content == initial.content
    assert [item.id for item in saved.deliveries] == [delivery.id]
    followup = CreateMessage(
        publication_id="second",
        content="Second",
        mentioned_member_ids=[member.id],
        reply_to_message_id=first.id,
    )

    # Put the next message before the first in TSID order, but after it in business order.
    with monkeypatch.context() as patch:
        patch.setattr(rules, "new_tsid", Mock(side_effect=["0000000000000", new_tsid()]))
        second = service.post_message(room.id, followup)
    assert second.id < first.id and second.seq == first.seq + 1
    assert [item.id for item in queries.page(room.id).messages] == [first.id, second.id]
    earlier = queries.page(room.id, before_seq=second.seq, limit=1)
    assert [item.id for item in earlier.messages] == [first.id]
