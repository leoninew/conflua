import hashlib
from datetime import UTC, datetime
from logging import getLogger
from unittest.mock import MagicMock, Mock

from conflua.application.desktop.ports import (
    DesktopActiveSessionQueries,
    DesktopExitNotificationQueries,
)
from conflua.application.desktop.service import (
    OFFLINE_MESSAGE,
    DesktopExitNotificationService,
    DesktopExitSessionService,
)
from conflua.application.dto.desktop import DesktopExitSessionFailure, ShutdownNotificationTarget
from conflua.application.errors.members import SessionCloseRejectedError, SessionCloseUnknownError
from conflua.application.members.sessions import SessionDriver
from conflua.application.messages.service import MessageService
from conflua.application.transactions import OperationGuard, RepositoryScope
from conflua.bootstrap.desktop.host.messages import native_message


def test_close_active_sessions_collects_driver_failures_and_continues() -> None:
    rejected, unknown, unexpected = [
        f"00000000-0000-0000-0000-00000000000{index}" for index in range(3)
    ]
    driver = Mock(spec=SessionDriver)
    driver.close_session.side_effect = [
        SessionCloseRejectedError("refused", code="close_refused"),
        SessionCloseUnknownError("disconnected", code="close_unverified"),
        OSError("unexpected"),
    ]
    guard = MagicMock(spec=OperationGuard)
    scope = Mock(spec=RepositoryScope)
    queries = Mock(spec=DesktopActiveSessionQueries)
    service = DesktopExitSessionService(
        queries, scope, guard, driver, getLogger("tests.desktop-exit")
    )

    assert service.close_active_sessions([rejected, unknown, unexpected]) == [
        DesktopExitSessionFailure(rejected, "close_refused", "rejected"),
        DesktopExitSessionFailure(unknown, "close_unverified", "unknown"),
        DesktopExitSessionFailure(unexpected, "session_close_unknown", "unknown"),
    ]
    scope.write.assert_not_called()
    queries.active_session_ids.assert_not_called()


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
    assert published[0].room_id == "conflua"
    assert published[0].channel_id == "channel-default"
    messages.post_message.assert_called_once()
    room_id, request = messages.post_message.call_args.args
    assert room_id == "conflua"
    assert published[0].message is messages.post_message.return_value
    assert request.content == OFFLINE_MESSAGE
    assert native_message("zh-CN", "offline") == OFFLINE_MESSAGE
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
    assert published[0].room_id == "second-room"
    assert published[0].channel_id == "channel-api"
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
    localized = native_message("en", "offline")

    service.publish(
        started_at=datetime(2026, 11, 12, tzinfo=UTC),
        run_id="run-1",
        content=localized,
    )

    assert messages.post_message.call_args.args[1].content == localized
    assert "Do not call Conflua MCP/CLI" in localized
