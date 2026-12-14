from datetime import UTC, datetime
from unittest.mock import MagicMock, Mock

import pytest

from conflua.application.context.service import ContextService
from conflua.application.dto.context import ContextMessage, ContextQuery
from conflua.domain.rooms.models import RoomState


def message(seq: int) -> ContextMessage:
    return ContextMessage(
        id=f"message-{seq}",
        seq=seq,
        sender_id="sender",
        sender_name="Sender",
        content="Context",
        mentioned_member_ids=[],
        reply_to_message_id=None,
        created_at=datetime.now(UTC),
    )


@pytest.mark.parametrize("forward", [False, True])
def test_provision_records_returned_messages_and_builds_the_requested_cursor(
    forward: bool,
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
) -> None:
    raw = [
        item.model_copy(
            update={
                "id": f"message-{seq}",
                "seq": seq,
                "sender_id": "sender",
                "sender_name": "Sender",
                "content": "Context",
                "mentioned_member_ids": [],
                "reply_to_message_id": None,
            }
        )
        for seq in (3, 7)
        for item in [
            ContextMessage(
                id="tmp",
                seq=1,
                sender_id="sender",
                sender_name="Sender",
                content="Context",
                mentioned_member_ids=[],
                reply_to_message_id=None,
                created_at=datetime.now(UTC),
            )
        ]
    ]
    from conflua.domain.rooms.models import Message

    domain_messages = [
        Message(
            id=item.id,
            seq=item.seq,
            sender_id=item.sender_id,
            sender_name=item.sender_name,
            content=item.content,
            mentioned_member_ids=[],
            recipient_ids=[],
            reply_to_message_id=None,
            created_at=item.created_at,
            deliveries=[],
        )
        for item in raw
    ]
    repositories.messages.select_window.return_value = (
        (domain_messages, False, True) if forward else (domain_messages, True, False)
    )
    repositories.members.member_names.return_value = {"sender": "Sender"}
    request = ContextQuery(after_seq=0) if forward else ContextQuery()
    before = datetime.now(UTC)

    result = ContextService(room_scope, "channel-default").provide(
        room_state.room.id, "frontend-worker", request
    )

    repositories.messages.select_window.assert_called_once_with(
        "conflua",
        "channel-default",
        visible_to_member_id="frontend-worker",
        message_id=request.message_id,
        keyword=request.keyword,
        before_seq=request.before_seq,
        after_seq=request.after_seq,
        forward=forward,
        limit=request.limit,
    )
    repositories.context.record_provision.assert_called_once()
    (
        room_id,
        channel_id,
        member_id,
        recorded_request,
        recorded,
        query_id,
        provided_at,
    ) = repositories.context.record_provision.call_args.args
    assert (room_id, channel_id, member_id, recorded_request) == (
        "conflua",
        "channel-default",
        "frontend-worker",
        request,
    )
    assert [m.id for m in recorded] == ["message-3", "message-7"]
    assert query_id == result.query_id and query_id is not None
    assert before <= provided_at <= datetime.now(UTC)
    assert [m.id for m in result.messages] == ["message-3", "message-7"] and result.has_more
    assert result.next_before_seq == (None if forward else 3)
    assert result.next_after_seq == (7 if forward else None)
    room_scope.write.return_value.__exit__.assert_called_once_with(None, None, None)


def test_empty_provision_does_not_create_audit(room_scope: MagicMock, repositories: Mock) -> None:
    result = ContextService(room_scope, "channel-default").provide(
        "conflua", "frontend-worker", ContextQuery()
    )

    assert result.query_id is None and result.messages == []
    assert result.next_before_seq is None and result.next_after_seq is None
    repositories.context.record_provision.assert_not_called()
