import hashlib
from collections.abc import Iterator
from contextlib import contextmanager
from datetime import UTC, datetime
from logging import getLogger
from pathlib import Path
from unittest.mock import MagicMock, Mock

from pytest import LogCaptureFixture
from sqlalchemy import select

from conflua.application.desktop.ports import (
    DesktopActiveSessionQueries,
    DesktopExitNotificationQueries,
)
from conflua.application.desktop.queries import DesktopActiveSessionReader
from conflua.application.desktop.service import (
    OFFLINE_MESSAGE,
    DesktopExitNotificationService,
    DesktopExitSessionService,
)
from conflua.application.dto.desktop import DesktopExitSessionFailure, ShutdownNotificationTarget
from conflua.application.dto.members import ClosedSession
from conflua.application.errors.members import SessionCloseRejectedError, SessionCloseUnknownError
from conflua.application.members.sessions import SessionDriver
from conflua.application.messages.service import MessageService
from conflua.application.transactions import OperationGuard, RepositoryScope
from conflua.infrastructure.persistence.dependencies import create_database, create_repository_scope
from conflua.infrastructure.persistence.schema.models import (
    ChannelRecord,
    MemberRecord,
    RoomRecord,
    SessionRecord,
)


def test_active_sessions_close_once_and_refresh_only_live_bindings(
    tmp_path: Path, caplog: LogCaptureFixture
) -> None:
    database = create_database(tmp_path / "desktop-exit.db")
    room = "0000000000200"
    deleted_room = "0000000000201"
    primary = "0000000000202"
    secondary = "0000000000203"
    archived = "0000000000204"
    deleted_channel = "0000000000205"
    closed_id = "00000000-0000-0000-0000-000000000001"
    absent_id = "00000000-0000-0000-0000-000000000002"
    offline_id = "00000000-0000-0000-0000-000000000003"
    excluded_id = "00000000-0000-0000-0000-000000000004"
    managed_id = "00000000-0000-0000-0000-000000000005"
    now = datetime.now(UTC)
    bindings = [
        (room, primary, closed_id, "busy", "agent", False),
        (room, secondary, closed_id, "available", "agent", False),
        (room, primary, absent_id, "available", "agent", False),
        (room, primary, offline_id, "offline", "agent", False),
        (room, primary, excluded_id, "available", "agent", True),
        (room, primary, None, "available", "agent", False),
        (room, secondary, excluded_id, "available", "human", False),
        (room, archived, closed_id, "available", "agent", False),
        (room, archived, excluded_id, "busy", "agent", False),
        (deleted_room, deleted_channel, closed_id, "busy", "agent", False),
        (deleted_room, deleted_channel, excluded_id, "busy", "agent", False),
    ]
    with database.write() as session:
        for room_id, deleted in ((room, False), (deleted_room, True)):
            session.add(
                RoomRecord(
                    id=room_id,
                    workspace_path=f"/project/{room_id}",
                    raw_workspace_path=f"/project/{room_id}",
                    name=room_id,
                    description="",
                    is_deleted=deleted,
                    deleted_at=now if deleted else None,
                )
            )
        session.flush()
        for room_id, channel_id in (
            (room, primary),
            (room, secondary),
            (room, archived),
            (deleted_room, deleted_channel),
        ):
            session.add(
                ChannelRecord(
                    id=channel_id,
                    room_id=room_id,
                    name=channel_id,
                    is_default=channel_id in (primary, deleted_channel),
                    workspace_kind="existing",
                    status="archived" if channel_id == archived else "active",
                )
            )
        for room_id, bound_session_id in {
            (room_id, session_id)
            for room_id, _, session_id, *_ in bindings
            if session_id is not None
        }:
            session.add(
                SessionRecord(
                    id=bound_session_id,
                    room_id=room_id,
                    name=bound_session_id,
                    provider="openai",
                    presence="available",
                )
            )
        session.flush()
        for index, (room_id, channel_id, session_id, presence, kind, deleted) in enumerate(
            bindings
        ):
            member_id = f"00000000003{index:02}"
            session.add(
                MemberRecord(
                    id=member_id,
                    name=member_id,
                    room_id=room_id,
                    channel_id=channel_id,
                    session_id=session_id,
                    kind=kind,
                    initials="M",
                    presence=presence,
                    activity="",
                    activity_source="codex",
                    is_deleted=deleted,
                    deleted_at=now if deleted else None,
                )
            )

    scope = create_repository_scope(database)
    reader = DesktopActiveSessionReader(scope)
    assert reader.active_session_ids() == [closed_id, absent_id]
    driver = Mock(spec=SessionDriver)
    guard = Mock(spec=OperationGuard)
    guarded: set[str] = set()

    @contextmanager
    def hold_session(session_id: str) -> Iterator[None]:
        guarded.add(session_id)
        try:
            yield
        finally:
            guarded.remove(session_id)

    def close_session(session_id: str) -> ClosedSession:
        assert guarded == {session_id}
        with database.write():
            pass
        if session_id == absent_id:
            raise SessionCloseRejectedError("gone", session_id=session_id, code="session_not_found")
        return ClosedSession(session_id=session_id, status="closed")

    guard.session.side_effect = hold_session
    driver.close_session.side_effect = close_session
    service = DesktopExitSessionService(
        reader,
        scope,
        guard,
        driver,
        getLogger("tests.desktop-exit"),
        lambda: [closed_id, managed_id],
    )
    assert service.active_session_ids() == [closed_id, absent_id, managed_id]
    assert service.close_active_sessions() == []
    assert [item.args[0] for item in driver.close_session.call_args_list] == [
        closed_id,
        absent_id,
        managed_id,
    ]
    assert absent_id in caplog.text
    assert reader.active_session_ids() == []
    with database.read() as session:
        members = session.scalars(select(MemberRecord).order_by(MemberRecord.id)).all()
        assert [member.presence for member in members] == [
            "offline" if index < 3 else binding[3] for index, binding in enumerate(bindings)
        ]
        closed = session.get(SessionRecord, (room, closed_id))
        assert closed is not None and closed.presence == "offline"
    database.close()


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
