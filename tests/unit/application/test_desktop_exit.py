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
from conflua.application.desktop.queries import (
    DesktopActiveSessionReader,
    DesktopExitNotificationReader,
)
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
from conflua.bootstrap.desktop_messages import native_message
from conflua.infrastructure.persistence.dependencies import create_database, create_repository_scope
from conflua.infrastructure.persistence.schema.models import (
    ChannelRecord,
    MemberRecord,
    MessageRecord,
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


def test_exit_notification_reader_targets_only_busy_bound_agents(tmp_path: Path) -> None:
    database = create_database(tmp_path / "desktop-offline-targets.db")
    room = "0000000000210"
    active_channel = "0000000000211"
    idle_channel = "0000000000212"
    archived_channel = "0000000000213"
    quiet_channel = "0000000000214"
    started_at = datetime(2026, 11, 30, 15, 0, tzinfo=UTC)
    before_start = datetime(2026, 11, 30, 14, 59, tzinfo=UTC)
    after_start = datetime(2026, 11, 30, 15, 1, tzinfo=UTC)
    busy_member = "0000000000301"
    members = [
        (active_channel, "0000000000300", None, "available", "human", False),
        (
            active_channel,
            busy_member,
            "00000000-0000-0000-0000-000000000101",
            "busy",
            "agent",
            False,
        ),
        (
            active_channel,
            "0000000000302",
            "00000000-0000-0000-0000-000000000102",
            "available",
            "agent",
            False,
        ),
        (
            active_channel,
            "0000000000303",
            "00000000-0000-0000-0000-000000000103",
            "offline",
            "agent",
            False,
        ),
        (
            active_channel,
            "0000000000304",
            "00000000-0000-0000-0000-000000000104",
            "unknown",
            "agent",
            False,
        ),
        (active_channel, "0000000000305", None, "busy", "agent", False),
        (
            active_channel,
            "0000000000306",
            "00000000-0000-0000-0000-000000000105",
            "busy",
            "agent",
            True,
        ),
        (idle_channel, "0000000000310", None, "available", "human", False),
        (
            idle_channel,
            "0000000000311",
            "00000000-0000-0000-0000-000000000106",
            "available",
            "agent",
            False,
        ),
        (archived_channel, "0000000000320", None, "available", "human", False),
        (
            archived_channel,
            "0000000000321",
            "00000000-0000-0000-0000-000000000107",
            "busy",
            "agent",
            False,
        ),
        (quiet_channel, "0000000000330", None, "available", "human", False),
        (
            quiet_channel,
            "0000000000331",
            "00000000-0000-0000-0000-000000000108",
            "busy",
            "agent",
            False,
        ),
    ]
    with database.write() as session:
        session.add(
            RoomRecord(
                id=room,
                workspace_path="/project/offline",
                raw_workspace_path="/project/offline",
                name="Offline",
                description="",
            )
        )
        session.flush()
        for channel_id, is_default, status in (
            (active_channel, True, "active"),
            (idle_channel, False, "active"),
            (archived_channel, False, "archived"),
            (quiet_channel, False, "active"),
        ):
            session.add(
                ChannelRecord(
                    id=channel_id,
                    room_id=room,
                    name=channel_id,
                    is_default=is_default,
                    workspace_kind="existing",
                    status=status,
                )
            )
        for _, _, session_id, presence, _, _ in members:
            if session_id is not None:
                session.add(
                    SessionRecord(
                        id=session_id,
                        room_id=room,
                        name=session_id,
                        provider="codex",
                        presence=presence,
                    )
                )
        session.flush()
        for channel_id, member_id, session_id, presence, kind, deleted in members:
            session.add(
                MemberRecord(
                    id=member_id,
                    name=member_id,
                    room_id=room,
                    channel_id=channel_id,
                    session_id=session_id,
                    kind=kind,
                    initials="M",
                    presence=presence,
                    activity="",
                    activity_source="user" if kind == "human" else "codex",
                    is_deleted=deleted,
                    deleted_at=started_at if deleted else None,
                )
            )
        session.flush()
        for index, (channel_id, sender_id, created_at) in enumerate(
            (
                (active_channel, "0000000000300", after_start),
                (idle_channel, "0000000000310", after_start),
                (archived_channel, "0000000000320", after_start),
                (quiet_channel, "0000000000330", before_start),
            ),
            start=1,
        ):
            session.add(
                MessageRecord(
                    id=f"000000000040{index}",
                    room_id=room,
                    channel_id=channel_id,
                    seq=index,
                    publisher_id=sender_id,
                    content="hello",
                    created_at=created_at,
                )
            )

    reader = DesktopExitNotificationReader(create_repository_scope(database))
    assert reader.notification_targets(started_at) == [
        ShutdownNotificationTarget(room, (busy_member,), active_channel)
    ]
    database.close()


def test_discard_pending_exit_notifications_removes_pending_only_and_cleans_orphans(
    tmp_path: Path,
) -> None:
    from conflua.application.rooms.queries import RoomReader
    from conflua.infrastructure.persistence.schema.models import DeliveryRecord

    database = create_database(tmp_path / "desktop-offline-discard.db")
    room = "0000000000220"
    channel = "0000000000221"
    other_channel = "0000000000222"
    started_at = datetime(2026, 12, 1, 10, 0, tzinfo=UTC)
    after_start = datetime(2026, 12, 1, 10, 1, tzinfo=UTC)
    with database.write() as session:
        session.add(
            RoomRecord(
                id=room,
                workspace_path="/project/discard",
                raw_workspace_path="/project/discard",
                name="Discard",
                description="",
            )
        )
        session.flush()
        for ch_id, is_default in ((channel, True), (other_channel, False)):
            session.add(
                ChannelRecord(
                    id=ch_id,
                    room_id=room,
                    name=ch_id,
                    is_default=is_default,
                    workspace_kind="existing",
                    status="active",
                )
            )
        for idx, (ch_id, sess_id, kind) in enumerate(
            [
                (channel, None, "human"),
                (channel, "00000000-0000-0000-0000-000000000201", "agent"),
                (other_channel, None, "human"),
                (other_channel, "00000000-0000-0000-0000-000000000202", "agent"),
                (other_channel, "00000000-0000-0000-0000-000000000203", "agent"),
            ]
        ):
            if sess_id is not None:
                session.add(
                    SessionRecord(
                        id=sess_id,
                        room_id=room,
                        name=sess_id,
                        provider="grok",
                        presence="busy",
                    )
                )
            session.flush()
            session.add(
                MemberRecord(
                    id=f"00000000004{idx:02}",
                    name=f"m{idx}",
                    room_id=room,
                    channel_id=ch_id,
                    session_id=sess_id,
                    kind=kind,
                    initials="M",
                    presence="busy" if kind == "agent" else "available",
                    activity="",
                    activity_source="user" if kind == "human" else "grok",
                )
            )
        session.flush()
        for idx, (ch_id, pub_id) in enumerate(
            ((channel, "0000000000400"), (other_channel, "0000000000402")), start=1
        ):
            session.add(
                MessageRecord(
                    id=f"000000000050{idx}",
                    room_id=room,
                    channel_id=ch_id,
                    seq=idx,
                    publisher_id=pub_id,
                    content="go",
                    created_at=after_start,
                )
            )

    scope = create_repository_scope(database)
    service = DesktopExitNotificationService(
        DesktopExitNotificationReader(scope),
        MessageService(scope),
        getLogger("tests.desktop-exit"),
    )
    published = service.publish(started_at=started_at, run_id="run-discard")
    assert len(published) == 2

    # Mark one delivery on other_channel as received while leaving the other pending
    other_item = next(item for item in published if item.channel_id == other_channel)
    other_msg = other_item.message
    with database.write() as session:
        first_delivery = session.scalars(
            select(DeliveryRecord)
            .where(DeliveryRecord.message_id == other_msg.id)
            .order_by(DeliveryRecord.id)
        ).first()
        assert first_delivery is not None
        first_delivery.status = "received"

    discarded = service.discard_pending(published)
    assert discarded == 2

    reader = RoomReader(scope)
    assert reader.for_channel(channel).snapshot(room).messages[0].id == "0000000000501"
    assert len(reader.for_channel(channel).snapshot(room).messages) == 1
    assert [m.id for m in reader.for_channel(other_channel).snapshot(room).messages] == [
        "0000000000502",
        other_msg.id,
    ]
    with scope.read() as repos:
        assert repos.deliveries.pending_candidates(frozenset(), datetime.now(UTC)) == []
    database.close()
