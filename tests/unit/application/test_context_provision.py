from datetime import UTC, datetime
from unittest.mock import MagicMock, Mock

import pytest

from conflua.application.context.ports import ContextRepository
from conflua.application.context.service import ContextService
from conflua.application.dto.context import ContextMessage, ContextQuery
from conflua.application.transactions import RepositoryScope


@pytest.fixture
def repository() -> Mock:
    repository = Mock(spec=ContextRepository)
    repository.select_messages.return_value = ([], False)
    return repository


@pytest.fixture
def scope(repository: Mock) -> MagicMock:
    scope = MagicMock(spec=RepositoryScope)
    scope.write.return_value.__enter__.return_value = repository
    return scope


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
    forward: bool, repository: Mock, scope: MagicMock
) -> None:
    messages = [message(3), message(7)]
    repository.select_messages.return_value = (messages, True)
    request = ContextQuery(after_seq=0) if forward else ContextQuery()
    before = datetime.now(UTC)

    result = ContextService(scope).provide("room", "member", request)

    repository.select_messages.assert_called_once_with("room", request, "member")
    repository.record_provision.assert_called_once()
    room_id, member_id, recorded_request, recorded, query_id, provided_at = (
        repository.record_provision.call_args.args
    )
    assert (room_id, member_id, recorded_request, recorded) == ("room", "member", request, messages)
    assert query_id == result.query_id and query_id is not None
    assert before <= provided_at <= datetime.now(UTC)
    assert result.messages == messages and result.has_more
    assert result.next_before_seq == (None if forward else 3)
    assert result.next_after_seq == (7 if forward else None)
    scope.write.return_value.__exit__.assert_called_once_with(None, None, None)


def test_empty_provision_does_not_create_audit(repository: Mock, scope: MagicMock) -> None:
    result = ContextService(scope).provide("room", "member", ContextQuery())

    assert result.query_id is None and result.messages == []
    assert result.next_before_seq is None and result.next_after_seq is None
    repository.record_provision.assert_not_called()
