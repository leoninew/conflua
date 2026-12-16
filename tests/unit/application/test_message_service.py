from datetime import UTC, datetime
from unittest.mock import ANY, MagicMock, Mock, call

import pytest

from conflua.application.delivery.ports import QueueDriver
from conflua.application.dto.messages import CodexQueueTarget, CreateMessage
from conflua.application.messages.service import MessageService
from conflua.domain.rooms.errors import RoomConflictError, RoomInputError, RoomNotFoundError
from conflua.domain.rooms.models import Channel, Message, RoomState


@pytest.fixture
def message() -> Message:
    return Message(
        id="message-one",
        publication_id="publication-one",
        seq=7,
        sender_id="frontend-worker",
        sender_name="frontend-worker",
        content="Message",
        mentioned_member_ids=["test-worker"],
        recipient_ids=["test-worker"],
        created_at=datetime.now(UTC),
        deliveries=[],
    )


def test_publication_normalizes_targets_and_saves_the_domain_result(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    message: Message,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    build = Mock(return_value=message)
    monkeypatch.setattr("conflua.application.messages.service.build_message", build)
    repositories.messages.next_seq.return_value = message.seq
    request = CreateMessage(
        publication_id="publication-one",
        content=message.content,
        mentioned_member_ids=["test-worker", "test-worker"],
    )

    result = MessageService(room_scope).post_message(
        "conflua", request, member_id="frontend-worker"
    )

    build.assert_called_once_with(
        room_state,
        content=request.content,
        mentioned_member_ids=["test-worker"],
        mentioned_group_ids=[],
        groups=None,
        sender_id="frontend-worker",
        sender_name="frontend-worker",
        created_at=ANY,
        reply_to_message_id=None,
        publication_id=request.publication_id,
        seq=message.seq,
        capabilities=request.capabilities,
    )
    repositories.messages.insert.assert_called_once_with("conflua", "channel-default", message)
    assert result == message and result is not message


def test_domain_rejection_does_not_save_a_partial_publication(
    room_scope: MagicMock, repositories: Mock, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(
        "conflua.application.messages.service.build_message",
        Mock(side_effect=RoomInputError("无接收人")),
    )

    with pytest.raises(RoomInputError, match="无接收人"):
        MessageService(room_scope).post_message(
            "conflua",
            CreateMessage(
                publication_id="invalid",
                content="Message",
                mentioned_member_ids=["frontend-worker"],
            ),
        )

    repositories.messages.insert.assert_not_called()


def test_publication_replay_returns_saved_facts_without_routing_or_writing_again(
    room_scope: MagicMock, repositories: Mock, message: Message, monkeypatch: pytest.MonkeyPatch
) -> None:
    validate_replay = Mock()
    monkeypatch.setattr(
        "conflua.application.messages.service.validate_publication_replay", validate_replay
    )
    repositories.messages.publication.return_value = message
    repositories.messages.message_exists.return_value = True
    request = CreateMessage(
        publication_id="publication-one",
        content=message.content,
        mentioned_member_ids=message.mentioned_member_ids,
    )

    service = MessageService(room_scope)
    assert service.post_message("conflua", request, member_id="frontend-worker") == message
    assert service.publication("conflua", request.publication_id) == message
    validate_replay.assert_called_once_with(
        message,
        content=request.content,
        mentions=request.mentioned_member_ids,
        group_ids=[],
        reply_to_message_id=request.reply_to_message_id,
        capabilities=request.capabilities,
    )
    repositories.members.list_sessions.assert_not_called()
    repositories.messages.next_seq.assert_not_called()
    repositories.messages.insert.assert_not_called()


def test_cleared_publication_cannot_be_replayed_or_found_by_publication_id(
    room_scope: MagicMock, repositories: Mock, message: Message
) -> None:
    repositories.messages.publication.return_value = message
    repositories.messages.message_exists.return_value = False
    service = MessageService(room_scope)
    request = CreateMessage(
        publication_id="cleared", content="Message", mentioned_member_ids=["frontend-worker"]
    )

    with pytest.raises(RoomConflictError, match="该发布记录已清空"):
        service.post_message("conflua", request)
    with pytest.raises(RoomNotFoundError, match="发布记录不存在"):
        service.publication("conflua", request.publication_id)

    repositories.messages.insert.assert_not_called()


@pytest.mark.parametrize("changed", [[], [("delivery-one", "message-one")]])
def test_queue_message_deletion_targets_only_the_requested_message(
    room_scope: MagicMock, repositories: Mock, changed: list[tuple[str, str]]
) -> None:
    repositories.messages.message_exists.return_value = True
    repositories.messages.visible_message_ids.return_value = ["message-one"]
    repositories.deliveries.soft_delete_active.return_value = changed

    result = MessageService(room_scope).delete_queue_message("conflua", "message-one")

    repositories.messages.message_exists.assert_called_once_with(
        "conflua", "channel-default", "message-one"
    )
    repositories.deliveries.soft_delete_active.assert_called_once_with(
        "conflua", "channel-default", message_ids=["message-one"], deleted_at=ANY
    )
    assert result.removed_messages == len(changed)
    assert result.codex_queue is None


def test_queue_message_deletion_rejects_a_missing_message_without_clearing_the_queue(
    room_scope: MagicMock, repositories: Mock
) -> None:
    repositories.messages.message_exists.return_value = False

    with pytest.raises(RoomNotFoundError, match="消息不存在"):
        MessageService(room_scope).delete_queue_message("conflua", "missing")

    repositories.deliveries.soft_delete_active.assert_not_called()


def test_queue_clear_releases_the_store_before_deleting_remote_items(
    room_scope: MagicMock,
    repositories: Mock,
) -> None:
    driver = Mock(spec=QueueDriver)

    def delete(thread_id: str, queued_submission_id: str) -> bool:
        room_scope.write.return_value.__exit__.assert_called_once_with(None, None, None)
        return thread_id == "session-alpha"

    driver.delete.side_effect = delete
    targets = [
        CodexQueueTarget("session-alpha", "queue-alpha"),
        CodexQueueTarget("session-beta", "queue-beta"),
        CodexQueueTarget("session-gamma", None),
    ]
    repositories.messages.visible_message_ids.return_value = ["message-1", "message-2"]
    repositories.deliveries.soft_delete_active.return_value = [
        ("delivery-1", "message-1"),
        ("delivery-2", "message-2"),
    ]
    repositories.deliveries.codex_queue_targets.return_value = targets
    result = MessageService(room_scope).clear_queue_with_codex(
        "conflua", driver, member_id="test-worker"
    )
    repositories.deliveries.soft_delete_active.assert_called_once_with(
        "conflua",
        "channel-default",
        message_ids=["message-1", "message-2"],
        deleted_at=ANY,
    )
    repositories.deliveries.codex_queue_targets.assert_called_once_with(
        "conflua", "channel-default", message_ids=["message-1", "message-2"]
    )
    assert driver.delete.call_args_list == [
        call("session-alpha", "queue-alpha"),
        call("session-beta", "queue-beta"),
    ]
    assert result.removed_messages == 2
    assert result.codex_queue is not None
    assert result.codex_queue.deleted == result.codex_queue.not_found == 1
    assert result.codex_queue.without_receipt == 1


def test_publication_resolves_reply_to_message_seq_and_rejects_missing_seq(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    message: Message,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    build = Mock(return_value=message)
    monkeypatch.setattr("conflua.application.messages.service.build_message", build)
    repositories.messages.next_seq.return_value = message.seq
    repositories.messages.message_exists.return_value = True
    repositories.messages.message_id_by_seq.return_value = "message-seq-5"

    request = CreateMessage(
        publication_id="publication-reply-seq",
        content="Reply by seq",
        mentioned_member_ids=["test-worker"],
        reply_to_message_seq=5,
    )
    MessageService(room_scope).post_message("conflua", request, member_id="frontend-worker")

    repositories.messages.message_id_by_seq.assert_called_once_with("conflua", "channel-default", 5)
    assert build.call_args.kwargs["reply_to_message_id"] == "message-seq-5"

    repositories.messages.message_id_by_seq.return_value = None
    with pytest.raises(RoomInputError, match="引用的消息不存在"):
        MessageService(room_scope).post_message(
            "conflua",
            CreateMessage(
                publication_id="publication-missing-seq",
                content="Reply missing",
                mentioned_member_ids=["test-worker"],
                reply_to_message_seq=999,
            ),
            member_id="frontend-worker",
        )


def test_delete_message_soft_deletes_message_deliveries_and_appends_event(
    room_scope: MagicMock, repositories: Mock
) -> None:
    repositories.messages.mark_deleted.return_value = True
    repositories.deliveries.soft_delete_by_message.return_value = 2

    MessageService(room_scope).delete_message("conflua", "message-one")

    repositories.messages.mark_deleted.assert_called_once_with(
        "conflua", "channel-default", "message-one", ANY
    )
    deleted_at = repositories.messages.mark_deleted.call_args.args[3]
    repositories.deliveries.soft_delete_by_message.assert_called_once_with(
        "conflua", "channel-default", "message-one", deleted_at
    )
    repositories.events.append.assert_called_once_with(
        "conflua",
        "channel-default",
        "message_deleted",
        "message-one",
        message_id="message-one",
    )


def test_delete_message_rejects_missing_message_without_deleting_deliveries_or_events(
    room_scope: MagicMock, repositories: Mock
) -> None:
    repositories.messages.mark_deleted.return_value = False

    with pytest.raises(RoomNotFoundError, match="消息不存在") as exc_info:
        MessageService(room_scope).delete_message("conflua", "missing")

    assert exc_info.value.code == "message_not_found"
    repositories.deliveries.soft_delete_by_message.assert_not_called()
    repositories.events.append.assert_not_called()


def test_delete_message_rejects_archived_channel(room_scope: MagicMock, repositories: Mock) -> None:
    repositories.channels.channel.side_effect = None
    repositories.channels.channel.return_value = Channel(
        id="channel-archived",
        room_id="conflua",
        name="归档频道",
        description="",
        working_path="d:/project",
        is_default=False,
        status="archived",
        workspace_kind="existing",
        archived_at=datetime.now(UTC),
    )

    with pytest.raises(RoomConflictError) as exc_info:
        MessageService(room_scope, channel_id="channel-archived").delete_message(
            "conflua", "message-one"
        )

    assert exc_info.value.code == "channel_archived"
    repositories.messages.mark_deleted.assert_not_called()
    repositories.deliveries.soft_delete_by_message.assert_not_called()
    repositories.events.append.assert_not_called()
