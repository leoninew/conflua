import logging
from dataclasses import replace
from datetime import UTC, datetime
from pathlib import Path
from unittest.mock import MagicMock, Mock, call

import pytest

from conflua.application.channels.ports import ChannelRepository
from conflua.application.delivery.ports import DeliveryDriver, DeliveryRepository
from conflua.application.delivery.service import DeliveryService
from conflua.application.dto.delivery import (
    ActivationWork,
    ClaimedDelivery,
    DirectReceipt,
    InputPage,
    QueuedInput,
    QueueHead,
    QueuePage,
    QueueReceipt,
    ReceivedInput,
    SteerReceipt,
)
from conflua.application.errors.delivery import (
    ActivationRejectedError,
    InputHistoryUnavailableError,
    SubmissionDeferredError,
    SubmissionRejectedError,
    SubmissionUnknownError,
)
from conflua.application.persistence import Repositories
from conflua.application.rooms.ports import EventRepository, RoomRepository
from conflua.application.transactions import RepositoryScope
from conflua.domain.rooms.models import Channel, Delivery, Message, Room, SkillReference


@pytest.fixture
def work() -> ClaimedDelivery:
    now = datetime.now(UTC)
    delivery = Delivery(
        id="delivery",
        target_member_id="target",
        target_session_id="original-session",
        client_message_id="client",
        status="submitting",
        updated_at=now,
    )
    message = Message(
        id="message",
        seq=1,
        sender_id="user",
        sender_name="用户",
        content="Work",
        mentioned_member_ids=["target"],
        recipient_ids=["target"],
        created_at=now,
        deliveries=[delivery],
    )
    room = Room(
        id="room",
        name="Room",
        workspace_path="d:/project",
        raw_workspace_path="d:/project",
        description="",
    )
    return ClaimedDelivery(
        room.id, room, message, delivery, "channel-default", room.workspace_path, "接收成员"
    )


@pytest.fixture
def delivery_repo() -> Mock:
    repo = Mock(spec=DeliveryRepository)
    changed = [("room", "channel-default", "delivery", "message")]
    repo.finish_delivery.return_value = changed
    repo.claim_activation.return_value = changed
    repo.defer_delivery.return_value = changed
    repo.delivery_note.return_value = changed
    repo.interrupt_submitting.return_value = []
    repo.soft_delete_pending_by_publication_prefix.return_value = []
    repo.confirm_input.return_value = []
    repo.confirm_queue.return_value = []
    return repo


@pytest.fixture
def delivery_channels(work: ClaimedDelivery) -> Mock:
    channels = Mock(spec=ChannelRepository)
    channels.find_channel.return_value = Channel(
        id="channel-default",
        room_id=work.room.id,
        name="默认",
        description="",
        working_path=work.room.workspace_path,
        is_default=True,
        workspace_kind="existing",
    )
    return channels


@pytest.fixture
def delivery_scope(
    work: ClaimedDelivery, delivery_repo: Mock, delivery_channels: Mock
) -> MagicMock:
    rooms = Mock(spec=RoomRepository)
    rooms.find_room.return_value = work.room
    events = Mock(spec=EventRepository)
    bundle = Mock(spec=Repositories)
    bundle.rooms = rooms
    bundle.channels = delivery_channels
    bundle.deliveries = delivery_repo
    bundle.events = events
    scope = MagicMock(spec=RepositoryScope)
    scope.read.return_value.__enter__.return_value = bundle
    scope.write.return_value.__enter__.return_value = bundle
    return scope


@pytest.fixture
def queue_driver() -> Mock:
    driver = Mock(spec=DeliveryDriver)
    driver.submit.return_value = QueueReceipt("queued", {"id": "queued"})
    driver.activation_candidate.return_value = None
    driver.read_queue_page.return_value = QueuePage((), None)
    return driver


def test_temporary_unsent_failure_is_deferred_with_original_identity(
    work: ClaimedDelivery,
    delivery_scope: MagicMock,
    delivery_repo: Mock,
    queue_driver: Mock,
) -> None:
    queue_driver.submit.side_effect = SubmissionDeferredError("temporarily disconnected")
    DeliveryService(delivery_scope, queue_driver, logging.getLogger("tests.delivery")).submit(work)
    deferred_work, reason, next_attempt_at = delivery_repo.defer_delivery.call_args.args
    assert deferred_work is work and reason == "temporarily disconnected"
    assert next_attempt_at > datetime.now(UTC)
    delivery_repo.finish_delivery.assert_not_called()
    queue_driver.submit.assert_called_once()


def test_receipt_save_failure_retries_original_result_without_resubmitting(
    work: ClaimedDelivery,
    delivery_scope: MagicMock,
    delivery_repo: Mock,
    queue_driver: Mock,
) -> None:
    delivery_repo.finish_delivery.side_effect = [
        RuntimeError("database busy"),
        [("room", "channel-default", "delivery", "message")],
    ]
    service = DeliveryService(delivery_scope, queue_driver, logging.getLogger("tests.delivery"))
    outcome = service.submit(work)
    assert outcome is not None and outcome.delivery is not None
    assert outcome.delivery.status == "queued"
    queue_driver.activation_candidate.assert_not_called()
    assert service.complete(outcome) is None
    assert (
        delivery_repo.finish_delivery.call_args_list[0]
        == delivery_repo.finish_delivery.call_args_list[1]
    )
    queue_driver.submit.assert_called_once()
    queue_driver.activation_candidate.assert_called_once()


def test_unavailable_channel_is_rejected_before_external_submission(
    work: ClaimedDelivery,
    delivery_scope: MagicMock,
    delivery_repo: Mock,
    delivery_channels: Mock,
    queue_driver: Mock,
) -> None:
    delivery_channels.find_channel.return_value = None
    service = DeliveryService(delivery_scope, queue_driver, logging.getLogger("tests.delivery"))
    assert service.submit(work) is None
    assert delivery_repo.finish_delivery.call_args.args[2].status == "rejected"
    queue_driver.submit.assert_not_called()


@pytest.mark.parametrize("rejected", [False, True])
def test_submission_records_rejection_or_uncertainty_without_repeating_the_write(
    work: ClaimedDelivery,
    delivery_scope: MagicMock,
    delivery_repo: Mock,
    queue_driver: Mock,
    rejected: bool,
) -> None:
    queue_driver.submit.side_effect = (
        SubmissionRejectedError("rejected", "steer")
        if rejected
        else SubmissionUnknownError("unknown", "steer")
    )
    DeliveryService(delivery_scope, queue_driver, logging.getLogger("tests.delivery")).submit(work)
    delivery_repo.finish_delivery.assert_called_once()
    room_id, channel_id, saved = delivery_repo.finish_delivery.call_args.args
    assert room_id == work.room_id and channel_id == work.channel_id
    assert saved.status == ("rejected" if rejected else "unknown")
    assert saved.submission_method == "steer"
    queue_driver.submit.assert_called_once()
    queue_driver.activation_candidate.assert_not_called()
    queue_driver.activate.assert_not_called()


def test_activation_rejection_preserves_the_saved_queue_receipt(
    work: ClaimedDelivery,
    delivery_scope: MagicMock,
    delivery_repo: Mock,
    queue_driver: Mock,
) -> None:
    queue_driver.activation_candidate.return_value = QueueHead(
        "queued", work.delivery.client_message_id
    )
    queue_driver.activate.side_effect = ActivationRejectedError("already consumed")
    DeliveryService(delivery_scope, queue_driver, logging.getLogger("tests.delivery")).submit(work)
    saved = delivery_repo.finish_delivery.call_args.args[2]
    assert saved.status == "queued" and saved.queued_submission_id == "queued"
    assert saved.receipt == {"id": "queued"}
    queue_driver.submit.assert_called_once()
    queue_driver.activate.assert_called_once_with(work.delivery.target_session_id, "queued")
    assert saved.error is None
    assert "启动请求未被接受" in delivery_repo.delivery_note.call_args.args[2]


def test_submission_includes_stable_message_lookup_facts_and_capabilities(
    work: ClaimedDelivery,
    delivery_scope: MagicMock,
    queue_driver: Mock,
) -> None:
    references = (SkillReference(id="skill-example", name="Example"),)
    work = replace(work, message=work.message.model_copy(update={"capabilities": references}))
    DeliveryService(delivery_scope, queue_driver, logging.getLogger("tests.delivery")).submit(work)
    queue_driver.submit.assert_called_once()
    thread_id, client_id, request = queue_driver.submit.call_args.args
    assert thread_id == work.delivery.target_session_id
    assert client_id == work.delivery.client_message_id
    assert request.capabilities == references and request.workspace_path == work.room.workspace_path
    assert request.text == (
        f"{work.message.content}\n\n"
        f"channelId:{work.channel_id} messageSeq:{work.message.seq} "
        f"sender:{work.message.sender_name}（{work.message.sender_id}） "
        f"recipient:接收成员（{work.delivery.target_member_id}）"
    )


def test_submission_converts_inline_references_without_changing_saved_content(
    work: ClaimedDelivery,
    delivery_scope: MagicMock,
    queue_driver: Mock,
) -> None:
    content = "请用 [Example](skill:skill-example) 检查"
    references = (SkillReference(id="skill-example", name="dev-check"),)
    work = replace(
        work,
        message=work.message.model_copy(update={"content": content, "capabilities": references}),
    )
    DeliveryService(delivery_scope, queue_driver, logging.getLogger("tests.delivery")).submit(work)
    request = queue_driver.submit.call_args.args[2]
    assert request.text.startswith("请用 $dev-check 检查\n\nchannelId:")
    assert request.capabilities == references
    assert work.message.content == content


def test_submission_appends_reference_to_metadata_when_message_replies_to_another(
    work: ClaimedDelivery,
    delivery_scope: MagicMock,
    queue_driver: Mock,
) -> None:
    work = replace(
        work,
        message=work.message.model_copy(update={"reply_to_message_id": "message-0278"}),
        reply_to_message_seq=278,
    )
    DeliveryService(delivery_scope, queue_driver, logging.getLogger("tests.delivery")).submit(work)
    request = queue_driver.submit.call_args.args[2]
    assert request.text == (
        f"{work.message.content}\n\n"
        f"channelId:{work.channel_id} messageSeq:{work.message.seq} "
        f"sender:{work.message.sender_name}（{work.message.sender_id}） "
        f"recipient:接收成员（{work.delivery.target_member_id}） referMessageSeq:278"
    )


def test_empty_submission_is_a_single_metadata_line_with_truncated_references(
    work: ClaimedDelivery, delivery_scope: MagicMock, queue_driver: Mock
) -> None:
    work = replace(
        work,
        message=work.message.model_copy(update={"content": "", "sender_name": "开 发\n者"}),
        target_member_name="🧪" * 41,
    )
    DeliveryService(delivery_scope, queue_driver, logging.getLogger("tests.delivery")).submit(work)
    request = queue_driver.submit.call_args.args[2]
    assert request.text == (
        f"channelId:{work.channel_id} messageSeq:{work.message.seq} "
        f"sender:开发者（{work.message.sender_id}） "
        f"recipient:{'🧪' * 40}…（{work.delivery.target_member_id}）"
    )


def test_delivery_reference_truncation_uses_configured_name_max_length(
    work: ClaimedDelivery, delivery_scope: MagicMock, queue_driver: Mock
) -> None:
    work = replace(
        work,
        message=work.message.model_copy(update={"content": "正文", "sender_name": "发件人长名称"}),
        target_member_name="收件人长名称",
    )
    DeliveryService(
        delivery_scope,
        queue_driver,
        logging.getLogger("tests.delivery"),
        name_max_length=3,
    ).submit(work)
    request = queue_driver.submit.call_args.args[2]
    assert request.text == (
        "正文\n\n"
        f"channelId:{work.channel_id} messageSeq:{work.message.seq} "
        f"sender:发件人…（{work.message.sender_id}） "
        f"recipient:收件人…（{work.delivery.target_member_id}）"
    )


def test_unsaved_receipt_does_not_trigger_activation(
    work: ClaimedDelivery,
    delivery_scope: MagicMock,
    delivery_repo: Mock,
    queue_driver: Mock,
) -> None:
    delivery_repo.finish_delivery.return_value = []
    queue_driver.activation_candidate.return_value = QueueHead(
        "queued", work.delivery.client_message_id
    )
    DeliveryService(delivery_scope, queue_driver, logging.getLogger("tests.delivery")).submit(work)
    queue_driver.submit.assert_called_once()
    delivery_repo.finish_delivery.assert_called_once()
    queue_driver.activation_candidate.assert_not_called()
    queue_driver.activate.assert_not_called()


def test_recovery_does_not_attempt_external_resubmission(
    delivery_scope: MagicMock,
    delivery_repo: Mock,
    queue_driver: Mock,
) -> None:
    DeliveryService(delivery_scope, queue_driver, logging.getLogger("tests.delivery")).recover()
    delivery_repo.interrupt_submitting.assert_called_once()
    delivery_repo.soft_delete_pending_by_publication_prefix.assert_called_once()
    assert queue_driver.mock_calls == []


def test_recovery_discards_stale_desktop_offline_pending_deliveries(tmp_path: Path) -> None:
    from conflua.infrastructure.persistence.dependencies import (
        create_database,
        create_repository_scope,
    )
    from conflua.infrastructure.persistence.schema.models import (
        ChannelRecord,
        DeliveryRecord,
        MemberRecord,
        MessageRecord,
        RoomRecord,
        SessionRecord,
    )

    database = create_database(tmp_path / "recover-offline.db")
    room = "0000000000230"
    channel = "0000000000231"
    session_id = "00000000-0000-0000-0000-000000000232"
    now = datetime.now(UTC)
    with database.write() as session:
        session.add(
            RoomRecord(
                id=room,
                workspace_path="/project/recover",
                raw_workspace_path="/project/recover",
                name="Recover",
                description="",
            )
        )
        session.flush()
        session.add(
            ChannelRecord(
                id=channel,
                room_id=room,
                name="default",
                is_default=True,
                workspace_kind="existing",
                status="active",
            )
        )
        session.add(
            SessionRecord(
                id=session_id,
                room_id=room,
                name="grok",
                provider="grok",
                presence="busy",
            )
        )
        session.flush()
        session.add(
            MemberRecord(
                id="human-1",
                name="用户",
                room_id=room,
                channel_id=channel,
                session_id=None,
                kind="human",
                initials="用",
                presence="available",
                activity="",
                activity_source="user",
            )
        )
        session.add(
            MemberRecord(
                id="agent-1",
                name="Grok",
                room_id=room,
                channel_id=channel,
                session_id=session_id,
                kind="agent",
                initials="G",
                presence="busy",
                activity="",
                activity_source="grok",
            )
        )
        session.flush()
        for msg_id, seq, pub_id, d_id, client_id in (
            ("msg-normal", 1, "normal-pub-1", "del-normal", "client-normal"),
            ("msg-offline", 2, "desktop-offline-run1-abc", "del-offline", "client-offline"),
        ):
            session.add(
                MessageRecord(
                    id=msg_id,
                    room_id=room,
                    channel_id=channel,
                    seq=seq,
                    publisher_id="human-1",
                    publication_id=pub_id,
                    content=msg_id,
                    created_at=now,
                )
            )
            session.flush()
            session.add(
                DeliveryRecord(
                    id=d_id,
                    room_id=room,
                    channel_id=channel,
                    message_id=msg_id,
                    target_member_id="agent-1",
                    target_session_id=session_id,
                    client_message_id=client_id,
                    status="pending",
                )
            )

    scope = create_repository_scope(database)
    DeliveryService(scope, Mock(spec=DeliveryDriver), logging.getLogger("tests.delivery")).recover()

    with scope.read() as repos:
        pending = repos.deliveries.pending_candidates(frozenset(), now)
        assert [item[2].id for item in pending] == ["del-normal"]
        assert repos.messages.message(room, channel, "msg-normal") is not None
        assert repos.messages.message(room, channel, "msg-offline") is None
    database.close()


def test_receipt_observation_continues_to_an_older_page_without_resubmitting(
    work: ClaimedDelivery,
    delivery_scope: MagicMock,
    delivery_repo: Mock,
    queue_driver: Mock,
) -> None:
    received = ReceivedInput(work.delivery.client_message_id, "original-item", "original-turn")
    queue_driver.read_input_page.side_effect = [
        InputPage((), "older"),
        InputPage((), "older"),
        InputPage((received,), None),
    ]
    service = DeliveryService(delivery_scope, queue_driver, logging.getLogger("tests.delivery"))
    for _ in range(2):
        service.observe(work.delivery.target_session_id, {work.delivery.client_message_id})
    assert queue_driver.read_input_page.call_args_list == [
        call(work.delivery.target_session_id),
        call(work.delivery.target_session_id),
        call(work.delivery.target_session_id, "older"),
    ]
    delivery_repo.confirm_input.assert_called_once_with(work.delivery.target_session_id, received)
    queue_driver.submit.assert_not_called()
    queue_driver.activate.assert_not_called()


def test_steer_receipt_is_saved_without_queue_activation_or_false_history_confirmation(
    work: ClaimedDelivery,
    delivery_scope: MagicMock,
    delivery_repo: Mock,
    queue_driver: Mock,
) -> None:
    queue_driver.submit.return_value = SteerReceipt("active-turn")
    DeliveryService(delivery_scope, queue_driver, logging.getLogger("tests.delivery")).submit(work)
    room_id, channel_id, saved = delivery_repo.finish_delivery.call_args.args
    assert (room_id, channel_id) == (work.room_id, work.channel_id)
    assert saved.status == "queued" and saved.submission_method == "steer"
    assert saved.steered_turn_id == "active-turn"
    assert saved.received_at is None and saved.received_turn_id is None
    assert saved.queued_submission_id is None and saved.receipt is None
    queue_driver.activation_candidate.assert_not_called()
    queue_driver.activate.assert_not_called()
    delivery_repo.confirm_input.assert_not_called()


@pytest.mark.parametrize(
    ("confirmations", "expected"),
    [
        (
            [
                [("r", "c", "d1", "m1")],
                [("r", "c", "d2", "m2")],
            ],
            1,
        ),
        ([[], []], 0),
        (
            [
                [("r", "c", "d1", "m1")],
                RuntimeError("commit failed"),
            ],
            1,
        ),
    ],
)
def test_only_committed_receipts_request_presence_once_per_session(
    delivery_scope: MagicMock,
    delivery_repo: Mock,
    queue_driver: Mock,
    confirmations: list[object],
    expected: int,
) -> None:
    receipts = tuple(ReceivedInput(client, "item", "turn") for client in ("one", "two"))
    queue_driver.read_input_page.return_value = InputPage(receipts, None)
    delivery_repo.confirm_input.side_effect = confirmations
    notify = Mock()
    service = DeliveryService(
        delivery_scope, queue_driver, logging.getLogger("tests.delivery"), request_presence=notify
    )
    service.observe("target", {"one", "two"})
    assert notify.call_args_list == [call("target")] * expected


def test_queue_fallback_reason_survives_activation_note(
    work: ClaimedDelivery,
    delivery_scope: MagicMock,
    delivery_repo: Mock,
    queue_driver: Mock,
) -> None:
    queue_driver.submit.return_value = QueueReceipt("queued", {"id": "queued"}, "Fallback reason")
    DeliveryService(delivery_scope, queue_driver, logging.getLogger("tests.delivery")).submit(work)
    assert delivery_repo.finish_delivery.call_args.args[2].note == "Fallback reason"
    assert delivery_repo.delivery_note.call_args.args[2] == "Fallback reason"


def test_observation_failure_or_unrelated_input_never_confirms_or_resends(
    delivery_scope: MagicMock,
    delivery_repo: Mock,
    queue_driver: Mock,
) -> None:
    first_error = TimeoutError("Unavailable")
    queue_driver.read_input_page.side_effect = [
        first_error,
        TimeoutError("Still unavailable"),
        InputPage((ReceivedInput("other-client", "item", "turn"),), None),
    ]
    logger = Mock(spec=logging.Logger)
    service = DeliveryService(delivery_scope, queue_driver, logger)
    for _ in range(3):
        service.observe("original-session", {"client"})
    delivery_repo.confirm_input.assert_not_called()
    logger.warning.assert_called_once_with(
        "Input receipt observation unavailable session=%s reason=%s",
        "original-session",
        first_error,
    )
    logger.exception.assert_not_called()
    queue_driver.submit.assert_not_called()
    queue_driver.activate.assert_not_called()


def test_unavailable_history_logs_once_and_observation_recovers_without_resubmission(
    delivery_scope: MagicMock,
    delivery_repo: Mock,
    queue_driver: Mock,
) -> None:
    received = ReceivedInput("client", "item", "turn")
    queue_driver.read_input_page.side_effect = [
        InputHistoryUnavailableError("Session is not loaded"),
        InputHistoryUnavailableError("Session is not loaded"),
        InputPage((received,), None),
        InputHistoryUnavailableError("Session is not loaded"),
    ]
    logger = Mock(spec=logging.Logger)
    service = DeliveryService(delivery_scope, queue_driver, logger)
    for _ in range(2):
        service.observe("original-session", {"client"})
    logger.info.assert_called_once()
    delivery_repo.confirm_input.assert_not_called()
    service.observe("original-session", {"client"})
    delivery_repo.confirm_input.assert_called_once_with("original-session", received)
    service.observe("original-session", {"client"})
    assert logger.info.call_count == 2
    logger.exception.assert_not_called()
    queue_driver.submit.assert_not_called()
    queue_driver.activate.assert_not_called()


def test_queue_observation_reconciles_original_item_on_older_page_without_starting(
    delivery_scope: MagicMock,
    delivery_repo: Mock,
    queue_driver: Mock,
) -> None:
    receipt = QueueReceipt("queued", {"id": "queued", "clientUserMessageId": "client"})
    queue_driver.read_queue_page.side_effect = [
        QueuePage((), "older"),
        QueuePage((), "older"),
        QueuePage((QueuedInput("client", receipt),), None),
    ]
    queue_driver.read_input_page.return_value = InputPage((), None)
    service = DeliveryService(delivery_scope, queue_driver, logging.getLogger("tests.delivery"))
    service.observe("original-session", {"client"})
    service.observe("original-session", {"client"})
    delivery_repo.confirm_queue.assert_called_once_with("original-session", "client", receipt)
    delivery_repo.confirm_input.assert_not_called()
    queue_driver.submit.assert_not_called()
    queue_driver.activate.assert_not_called()


@pytest.mark.parametrize("head", [None, QueueHead("other", "other-client")])
def test_first_activation_check_requires_original_idle_queue_head(
    delivery_scope: MagicMock,
    delivery_repo: Mock,
    queue_driver: Mock,
    head: QueueHead | None,
) -> None:
    queue_driver.activation_candidate.return_value = head
    service = DeliveryService(delivery_scope, queue_driver, logging.getLogger("tests.delivery"))
    service.check_activation(ActivationWork("session", "client", "queued"))
    delivery_repo.claim_activation.assert_not_called()
    queue_driver.activate.assert_not_called()


def test_conditional_save_false_does_not_retry_or_start(
    work: ClaimedDelivery,
    delivery_scope: MagicMock,
    delivery_repo: Mock,
    queue_driver: Mock,
) -> None:
    delivery_repo.finish_delivery.return_value = []
    service = DeliveryService(delivery_scope, queue_driver, logging.getLogger("tests.delivery"))
    assert service.submit(work) is None
    queue_driver.submit.assert_called_once()
    queue_driver.activate.assert_not_called()


def test_direct_prompt_receipt_marks_received_and_requests_presence(
    work: ClaimedDelivery,
    delivery_scope: MagicMock,
    delivery_repo: Mock,
    queue_driver: Mock,
) -> None:
    queue_driver.submit.return_value = DirectReceipt(item_id="client", turn_id="acp-turn-1")
    presence = Mock()
    service = DeliveryService(
        delivery_scope,
        queue_driver,
        logging.getLogger("tests.delivery"),
        request_presence=presence,
    )
    assert service.submit(work) is None
    saved_delivery = delivery_repo.finish_delivery.call_args.args[2]
    assert saved_delivery.status == "received"
    assert saved_delivery.submission_method == "prompt"
    assert saved_delivery.received_turn_id == "acp-turn-1"
    presence.assert_called_once_with("original-session")
    queue_driver.activation_candidate.assert_not_called()


def test_non_queue_runtime_skips_activation_and_external_observation(
    delivery_scope: MagicMock,
    delivery_repo: Mock,
    queue_driver: Mock,
) -> None:
    queue_driver.external_queue.return_value = None
    service = DeliveryService(delivery_scope, queue_driver, logging.getLogger("tests.delivery"))
    service.activate_after_submission("agy-session", "client")
    service.observe("agy-session", {"client"})
    queue_driver.activation_candidate.assert_not_called()
    queue_driver.read_queue_page.assert_not_called()
    queue_driver.read_input_page.assert_not_called()
    delivery_repo.confirm_input.assert_not_called()
