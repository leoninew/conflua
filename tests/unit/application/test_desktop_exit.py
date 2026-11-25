import hashlib
from datetime import UTC, datetime
from logging import getLogger
from unittest.mock import Mock

from conflua.application.desktop.ports import DesktopExitNotificationQueries
from conflua.application.desktop.service import (
    OFFLINE_MESSAGE,
    DesktopExitNotificationService,
)
from conflua.application.dto.desktop import ShutdownNotificationTarget
from conflua.application.messages.service import MessageService


def test_exit_notifications_build_direct_requests_with_stable_publication_ids() -> None:
    queries = Mock(spec=DesktopExitNotificationQueries)
    queries.notification_targets.return_value = [
        ShutdownNotificationTarget("conflua", ("coordinator", "test-worker"), "channel-default"),
        ShutdownNotificationTarget("empty-room", (), "channel-default"),
    ]
    messages = Mock(spec=MessageService)
    messages.for_channel.return_value = messages
    service = DesktopExitNotificationService(queries, messages, getLogger("tests.desktop-exit"))
    started_at = datetime(2026, 11, 12, tzinfo=UTC)

    published = service.publish(started_at=started_at, run_id="run-2026-11-12")

    queries.notification_targets.assert_called_once_with(started_at)
    assert len(published) == 1
    assert published[0][0] == "conflua"
    messages.post_message.assert_called_once()
    room_id, request = messages.post_message.call_args.args
    assert room_id == "conflua"
    assert published[0][1] is messages.post_message.return_value
    assert request.content == OFFLINE_MESSAGE
    assert request.mentioned_member_ids == ["coordinator", "test-worker"]
    messages.for_channel.assert_called_once_with("channel-default")
    room_key = hashlib.sha256(b"conflua:channel-default").hexdigest()[:12]
    assert request.publication_id == f"desktop-offline-run-2026-11-12-{room_key}"
    service.publish(started_at=started_at, run_id="run-2026-11-12")
    assert messages.post_message.call_args.args[1].publication_id == request.publication_id


def test_exit_notification_failure_does_not_skip_other_rooms() -> None:
    queries = Mock(spec=DesktopExitNotificationQueries)
    queries.notification_targets.return_value = [
        ShutdownNotificationTarget("first-room", ("agent-one",), "channel-default"),
        ShutdownNotificationTarget("second-room", ("agent-two",), "channel-api"),
    ]
    messages = Mock(spec=MessageService)
    messages.for_channel.return_value = messages
    messages.post_message.side_effect = [RuntimeError("temporary failure"), Mock()]
    service = DesktopExitNotificationService(
        queries,
        messages,
        getLogger("tests.desktop-exit"),
    )

    published = service.publish(started_at=datetime(2026, 11, 12, tzinfo=UTC), run_id="run-1")

    assert len(published) == 1
    assert published[0][0] == "second-room"
    assert [call.args[0] for call in messages.post_message.call_args_list] == [
        "first-room",
        "second-room",
    ]


def test_exit_notification_accepts_localized_content() -> None:
    queries = Mock(spec=DesktopExitNotificationQueries)
    queries.notification_targets.return_value = [
        ShutdownNotificationTarget("conflua", ("coordinator",), "channel-default"),
    ]
    messages = Mock(spec=MessageService)
    messages.for_channel.return_value = messages
    service = DesktopExitNotificationService(queries, messages, getLogger("tests.desktop-exit"))

    service.publish(
        started_at=datetime(2026, 11, 12, tzinfo=UTC),
        run_id="run-1",
        content="The management app is offline.",
    )

    assert messages.post_message.call_args.args[1].content == "The management app is offline."
