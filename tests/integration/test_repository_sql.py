from collections.abc import Iterator
from datetime import UTC, datetime, timedelta

import pytest
from sqlalchemy import select
from sqlalchemy.engine import URL, Engine
from sqlalchemy.orm import Session

from conflua.application.dto.delivery import ReceivedInput
from conflua.application.dto.messages import MessageUpdatesQuery
from conflua.domain.rooms.models import AgentRuntime, Member
from conflua.domain.rooms.models import Session as RoomSession
from conflua.domain.rooms.models.tasks import Task
from conflua.infrastructure.persistence.orm.base import Base
from conflua.infrastructure.persistence.orm.dialect import create_sqlite_engine
from conflua.infrastructure.persistence.repositories import SQLAlchemyRepositories
from conflua.infrastructure.persistence.schema.models import (
    ChannelRecord,
    DeliveryRecord,
    MemberRecord,
    MessageRecipientRecord,
    MessageRecord,
    RoomRecord,
    SessionRecord,
)

pytestmark = pytest.mark.integration
NOW = datetime(2026, 12, 1, 12, tzinfo=UTC)


@pytest.fixture(scope="module")
def seeded_engine() -> Iterator[Engine]:
    engine = create_sqlite_engine(URL.create("sqlite", database=":memory:"))
    try:
        Base.metadata.create_all(engine)
        with Session(engine) as session:
            session.add_all(
                RoomRecord(
                    id=room_id,
                    name=room_id,
                    description="",
                    workspace_path=f"/workspace/{room_id}",
                    raw_workspace_path=f"/workspace/{room_id}",
                )
                for room_id in ("room", "other-room")
            )
            session.flush()
            session.add_all(
                ChannelRecord(
                    room_id=room_id,
                    id=channel_id,
                    name=channel_id,
                    is_default=channel_id == "main",
                    status=status,
                    workspace_kind="existing",
                )
                for room_id, channel_id, status in (
                    ("room", "main", "active"),
                    ("room", "side", "active"),
                    ("room", "archive", "archived"),
                    ("other-room", "main", "active"),
                )
            )
            bindings = (
                ("room", "main", "worker", False),
                ("room", "main", "retired", True),
                ("room", "side", "side-worker", False),
                ("room", "archive", "archived-worker", False),
                ("other-room", "main", "worker", False),
            )
            session.add_all(
                SessionRecord(
                    room_id=room_id,
                    id=worker,
                    name=worker,
                    provider="codex",
                    presence="available",
                    model="existing-model",
                )
                for room_id, _, worker, _ in bindings
            )
            session.flush()
            session.add_all(
                MemberRecord(
                    id=worker,
                    room_id=room_id,
                    channel_id=channel_id,
                    session_id=worker,
                    name=worker,
                    kind="agent",
                    initials="W",
                    presence="available",
                    activity="",
                    activity_source="codex",
                    is_deleted=deleted,
                    deleted_at=NOW if deleted else None,
                )
                for room_id, channel_id, worker, deleted in bindings
            )
            session.commit()
        yield engine
    finally:
        engine.dispose()


@pytest.fixture
def session(seeded_engine: Engine) -> Iterator[Session]:
    with Session(seeded_engine) as session:
        yield session


def test_sessions_and_bindings_are_scoped(session: Session) -> None:
    repos = SQLAlchemyRepositories(session)
    assert [item.id for item in repos.members.list_sessions("room", "main")] == [
        "worker",
        "retired",
    ]
    assert [item.id for item in repos.members.list_sessions("room", "side")] == ["side-worker"]

    active_channels = repos.channels.active_channel_ids()
    assert {
        (session_id, channel_id, member_id)
        for session_id, channel_id, member_id in repos.members.active_bindings_in_room("room")
        if ("room", channel_id) in active_channels
    } == {("worker", "main", "worker"), ("side-worker", "side", "side-worker")}
    assert {
        (room_id, channel_id, member_id, name, session_id)
        for room_id, channel_id, member_id, name, session_id in repos.members.all_active_bindings()
        if (room_id, channel_id) in active_channels
    } == {
        ("room", "main", "worker", "worker", "worker"),
        ("room", "side", "side-worker", "side-worker", "side-worker"),
        ("other-room", "main", "worker", "worker", "worker"),
    }


def test_four_bound_runtimes_keep_distinct_routes_and_observations(session: Session) -> None:
    members = SQLAlchemyRepositories(session).members
    runtimes: tuple[AgentRuntime, ...] = ("codex", "antigravity", "grok", "claude")
    sessions = [
        RoomSession(
            id=f"session-{runtime}",
            name=runtime,
            provider=runtime,
            runtime=runtime,
            presence="available",
        )
        for runtime in runtimes
    ]
    bindings = [
        Member(
            id=item.runtime,
            session_id=item.id,
            name=item.name,
            initials="QA",
            presence="available",
            activity="idle",
            activity_source=item.runtime,
        )
        for item in sessions
    ]
    members.save_sessions("room", sessions, [])
    members.save_members("room", "main", bindings, [])
    routes = {item.id: item.runtime for item in sessions}
    assert members.session_runtimes(list(routes)) == routes
    assert {key: members.session_runtime(key) for key in routes} == routes

    members.save_observation(
        "room",
        "main",
        "claude",
        "session-claude",
        "busy",
        "working",
        NOW,
        None,
        refresh_cutoff=NOW,
        activity_source="claude",
    )
    observed = {
        item.id: (item.runtime, item.presence)
        for item in members.list_sessions("room", "main")
        if item.id in routes
    }
    assert observed == {
        key: (runtime, "busy" if runtime == "claude" else "available")
        for key, runtime in routes.items()
    }


def test_observation_checkpoints_only_signal_resource_changes(session: Session) -> None:
    members = SQLAlchemyRepositories(session).members

    def observe(
        seconds: int, presence: str = "available", activity: str = "", model: str | None = None
    ) -> tuple[bool, bool]:
        observed_at = NOW + timedelta(seconds=seconds)
        return members.save_observation(
            "room",
            "main",
            "worker",
            "worker",
            presence,
            activity,
            observed_at,
            None,
            refresh_cutoff=observed_at - timedelta(seconds=30),
            session_model=model,
        )

    for seconds in range(0, 301, 5):
        assert observe(seconds) == (False, False)
        checkpoint = NOW + timedelta(seconds=seconds // 30 * 30)
        member = members.get_member("room", "main", "worker")
        worker = next(row for row in members.list_sessions("room", "main") if row.id == "worker")
        assert member is not None and member.observed_at == worker.observed_at == checkpoint

    assert observe(301, model="new-model") == (False, True)
    assert observe(302, activity="ready") == (True, False)
    assert observe(303, presence="busy") == (True, True)
    assert observe(299) == (False, False)
    assert observe(304, presence="busy") == (False, False)

    archived_at = NOW + timedelta(seconds=310)
    assert members.save_observation(
        "room",
        "archive",
        "archived-worker",
        "archived-worker",
        "offline",
        "共享 Codex 会话离线",
        archived_at,
        None,
        refresh_cutoff=archived_at - timedelta(seconds=30),
        activity_source="codex",
    ) == (True, True)
    archived_member = members.get_member("room", "archive", "archived-worker")
    archived_session = next(
        row for row in members.list_sessions("room", "archive") if row.id == "archived-worker"
    )
    assert archived_member is not None
    assert archived_member.presence == "offline"
    assert archived_member.activity == "共享 Codex 会话离线"
    assert archived_session.presence == "offline"


def test_message_heads_windows_and_updates_are_scoped(session: Session) -> None:
    rows = (
        ("room", "main", "sent", 1, "worker", "needle%_", False),
        ("room", "main", "received", 2, "retired", "needle%_", False),
        ("room", "main", "retained", 3, "worker", "needleXX", False),
        ("room", "main", "private", 4, "retired", "needle%_", False),
        ("room", "main", "hidden", 5, "worker", "needle%_", True),
        ("room", "side", "side-head", 8, "side-worker", "needle%_", False),
        ("other-room", "main", "received", 9, "worker", "needle%_", False),
    )
    session.add_all(
        MessageRecord(
            room_id=room_id,
            channel_id=channel_id,
            id=message_id,
            seq=seq,
            publisher_id=publisher,
            content=content,
            is_deleted=deleted,
            deleted_at=NOW if deleted else None,
        )
        for room_id, channel_id, message_id, seq, publisher, content, deleted in rows
    )
    session.flush()
    session.add(
        MessageRecipientRecord(
            room_id="room", channel_id="main", message_id="received", member_id="worker", position=0
        )
    )
    session.flush()
    messages = SQLAlchemyRepositories(session).messages

    assert messages.latest_seqs_excluding_publishers(
        [("room", "main", "retired"), ("room", "side", "")]
    ) == {("room", "main"): 3, ("room", "side"): 8}

    older, _, has_newer = messages.select_window(
        "room", "main", visible_to_member_id="worker", keyword="%_", before_seq=2
    )
    newer, _, _ = messages.select_window(
        "room", "main", visible_to_member_id="worker", keyword="%_", after_seq=1, forward=True
    )
    assert has_newer
    assert [message.id for message in older] == ["sent"]
    assert [(message.id, message.recipient_ids) for message in newer] == [("received", ["worker"])]

    updates = messages.list_updates(
        "room",
        "main",
        MessageUpdatesQuery(
            message_ids=[row[2] for row in rows[:-1]],
            retained_ids=["retained", "side-head", "hidden"],
            member_id="worker",
            keyword="%_",
        ),
    )
    assert [message.id for message in updates] == ["sent", "received", "retained"]


def test_delivery_and_observation_writes_return_persisted_rows(session: Session) -> None:
    delivery_ids = ("pending", "queued-second", "queued-first", "queued-later")
    session.add_all(
        MessageRecord(
            room_id="room",
            channel_id="main",
            id=delivery_id,
            seq=seq,
            publisher_id="retired",
            content=delivery_id,
        )
        for seq, delivery_id in enumerate(delivery_ids, start=1)
    )
    session.flush()
    pending = DeliveryRecord(
        id="pending",
        room_id="room",
        channel_id="main",
        message_id="pending",
        target_member_id="worker",
        target_session_id="worker",
        client_message_id="pending-input",
        status="pending",
    )
    session.add(pending)
    session.add_all(
        DeliveryRecord(
            id=delivery_id,
            room_id="room",
            channel_id="main",
            message_id=delivery_id,
            target_member_id="worker",
            target_session_id="worker",
            client_message_id=f"{delivery_id}-input",
            status="queued",
            attempt_count=1,
            queued_at=NOW,
            next_attempt_at=next_attempt,
            submission_method="queue",
            queued_submission_id=f"{delivery_id}-receipt",
            receipt_metadata={"source": "queue"},
        )
        for delivery_id, next_attempt in (
            ("queued-second", NOW),
            ("queued-first", NOW),
            ("queued-later", NOW + timedelta(minutes=1)),
        )
    )
    session.flush()
    repos = SQLAlchemyRepositories(session)
    claimed = repos.deliveries.claim_pending("room", "main", "pending", NOW)
    assert claimed is not None
    delivery, attempt_count, message_id = claimed
    assert (delivery.id, delivery.status, attempt_count, message_id) == (
        "pending",
        "submitting",
        1,
        "pending",
    )
    queued = delivery.model_copy(
        update={
            "status": "queued",
            "submission_method": "queue",
            "queued_submission_id": "pending-receipt",
            "queued_at": NOW,
            "receipt": {"id": "pending-receipt", "clientUserMessageId": "pending-input"},
        }
    )
    repos.deliveries.finish_delivery("room", "main", queued)
    assert repos.deliveries.confirm_input(
        "worker", ReceivedInput("pending-input", "input-item", "input-turn")
    ) == [("room", "main", "pending", "pending")]
    session.refresh(pending)
    assert (pending.status, pending.received_item_id, pending.received_turn_id) == (
        "received",
        "input-item",
        "input-turn",
    )
    candidates = repos.deliveries.queued_activation_candidates(frozenset(), NOW)
    assert [(room_id, channel_id, row.id) for room_id, channel_id, row in candidates] == [
        ("room", "main", "queued-second"),
        ("room", "main", "queued-first"),
    ]

    assert repos.members.save_observation(
        "room",
        "main",
        "worker",
        "worker",
        "busy",
        "working",
        NOW,
        "renamed",
        refresh_cutoff=NOW - timedelta(minutes=1),
    ) == (True, True)
    member = repos.members.get_member("room", "main", "worker")
    assert member is not None
    assert (member.presence, member.activity, member.observed_at) == ("busy", "working", NOW)
    worker, _ = repos.members.list_sessions("room", "main")
    assert (worker.name, worker.presence, worker.model) == ("renamed", "busy", "existing-model")


def test_event_cursor_pages_and_resyncs_after_clear(session: Session) -> None:
    events = SQLAlchemyRepositories(session).events
    events.append("room", "main", "member", "worker")
    events.append("room", "side", "member", "side-worker")
    events.append("room", "main", "session", "worker")

    first = events.events("room", "main", after_event_id=0, limit=1)
    assert [event.kind for event in first.events] == ["member"]
    assert first.has_more
    second = events.events("room", "main", after_event_id=first.next_event_id, limit=1)
    assert [event.kind for event in second.events] == ["session"]
    assert second.next_event_id > first.next_event_id

    events.append("room", "main", "clear", "main")
    resync = events.events("room", "main", after_event_id=second.next_event_id)
    assert resync.resync_required
    assert resync.next_event_id == events.latest_event_id("room", "main")
    assert resync.next_event_id > second.next_event_id
    assert resync.events == []


def _task(
    task_id: str,
    seq: int,
    *,
    parent: str | None = None,
    dependencies: tuple[str, ...] = (),
    room: str = "room",
    channel: str = "main",
) -> Task:
    return Task(
        id=task_id,
        room_id=room,
        channel_id=channel,
        seq=seq,
        title=task_id,
        parent_task_id=parent,
        depends_on_task_ids=list(dependencies),
        created_at=NOW,
        updated_at=NOW,
    )


def test_task_sequences_and_ordered_edges_are_scoped(session: Session) -> None:
    tasks = SQLAlchemyRepositories(session).tasks
    for room, channel in (("room", "main"), ("room", "side"), ("other-room", "main")):
        assert tasks.next_seq(room, channel) == 1
        for task_id, seq in (("design", 2), ("review", 1)):
            tasks.save(_task(task_id, seq, room=room, channel=channel))
        tasks.save(
            _task("release", 3, room=room, channel=channel, dependencies=("design", "review"))
        )

    release = _task("release", 3, dependencies=("review", "design"))
    tasks.save(release)
    tasks.save(_task("later", 7, channel="side"))
    session.expire_all()
    assert [item.id for item in tasks.list_tasks("room", "main")] == ["review", "design", "release"]
    assert tasks.list_tasks("room", "main")[-1].depends_on_task_ids == ["review", "design"]
    tasks.delete("room", "main", {"release"}, NOW)
    assert tasks.next_seq("room", "main") == 4
    assert tasks.next_seq("room", "side") == 8
    assert [item.id for item in tasks.list_tasks("room", "main")] == ["review", "design"]
    for room, channel in (("room", "side"), ("other-room", "main")):
        release = next(item for item in tasks.list_tasks(room, channel) if item.id == "release")
        assert release.depends_on_task_ids == ["design", "review"]


def test_task_delete_and_batch_clear_promote_to_nearest_surviving_ancestor(
    session: Session,
) -> None:
    tasks = SQLAlchemyRepositories(session).tasks
    for item in (
        _task("root", 1),
        _task("parent", 2, parent="root", dependencies=("root",)),
        _task("branch", 3, parent="parent"),
        _task("child", 4, parent="branch", dependencies=("branch", "root", "parent")),
        _task("leaf", 5, parent="child"),
    ):
        tasks.save(item)

    tasks.delete("room", "main", {"parent"}, NOW)
    _, branch, child, leaf = tasks.list_tasks("room", "main")
    assert (branch.parent_task_id, child.parent_task_id, leaf.parent_task_id) == (
        "root",
        "branch",
        "child",
    )
    assert child.depends_on_task_ids == ["branch", "root"]

    tasks.delete("room", "main", {"branch", "child"}, NOW)
    root, leaf = tasks.list_tasks("room", "main")
    assert (root.id, leaf.id, leaf.parent_task_id) == ("root", "leaf", "root")
    tasks.delete("room", "main", {"root"}, NOW)
    assert tasks.list_tasks("room", "main")[0].parent_task_id is None

    edges = Base.metadata.tables["task_dependencies"]
    assert session.execute(select(edges)).all() == []
    rows = Base.metadata.tables["tasks"]
    assert dict(session.execute(select(rows.c.id, rows.c.deleted_at)).tuples().all()) == {
        "root": NOW,
        "parent": NOW,
        "branch": NOW,
        "child": NOW,
        "leaf": None,
    }


def test_task_history_retains_member_references_when_scope_is_soft_deleted(
    session: Session,
) -> None:
    repos = SQLAlchemyRepositories(session)
    task = _task("handoff", 1).model_copy(
        update={
            "assignee_member_id": "worker",
            "created_by_member_id": "worker",
            "status": "done",
            "started_at": NOW,
            "finished_at": NOW + timedelta(minutes=40),
        }
    )
    repos.tasks.save(task)

    repos.members.mark_agents_deleted("room", channel_id="main", deleted_at=NOW)
    assert repos.members.get_member("room", "main", "worker") is None
    assert repos.tasks.list_tasks("room", "main") == [task]

    repos.channels.mark_deleted("room", "main", NOW)
    repos.rooms.mark_deleted("room", NOW)
    session.expire_all()
    assert repos.tasks.list_tasks("room", "main") == [task]


def test_channel_status_queries_ordering_soft_delete_and_unarchive(session: Session) -> None:
    repos = SQLAlchemyRepositories(session)
    session.add_all(
        [
            ChannelRecord(
                room_id="other-room",
                id="arch-older",
                name="arch-older",
                is_default=False,
                status="archived",
                workspace_kind="existing",
                archived_at=NOW,
            ),
            ChannelRecord(
                room_id="other-room",
                id="arch-tie-a",
                name="arch-tie-a",
                is_default=False,
                status="archived",
                workspace_kind="existing",
                archived_at=NOW + timedelta(minutes=5),
            ),
            ChannelRecord(
                room_id="other-room",
                id="arch-tie-z",
                name="arch-tie-z",
                is_default=False,
                status="archived",
                workspace_kind="existing",
                archived_at=NOW + timedelta(minutes=5),
            ),
            ChannelRecord(
                room_id="other-room",
                id="arch-chinese",
                name="1203 归档测试",
                is_default=False,
                status="archived",
                workspace_kind="existing",
                archived_at=NOW + timedelta(minutes=2),
            ),
            ChannelRecord(
                room_id="other-room",
                id="deleted-arch",
                name="deleted-arch",
                is_default=False,
                status="archived",
                workspace_kind="existing",
                archived_at=NOW + timedelta(minutes=10),
                is_deleted=True,
                deleted_at=NOW + timedelta(minutes=11),
            ),
        ]
    )
    session.flush()

    assert [
        ch.id
        for ch in repos.channels.list_active("other-room", workspace_path="/workspace/other-room")
    ] == ["main"]
    assert [
        ch.id
        for ch in repos.channels.list_archived("other-room", workspace_path="/workspace/other-room")
    ] == ["arch-tie-z", "arch-tie-a", "arch-chinese", "arch-older"]
    assert repos.channels.count_archived("other-room") == 4
    assert repos.channels.count_by_status("other-room", status="all") == 5
    assert [
        ch.id
        for ch in repos.channels.list_by_status(
            "other-room", workspace_path="/workspace/other-room", status="all", limit=1
        )
    ] == ["main"]
    assert [
        ch.id
        for ch in repos.channels.list_archived(
            "other-room", workspace_path="/workspace/other-room", limit=2
        )
    ] == ["arch-tie-z", "arch-tie-a"]
    assert [
        ch.id
        for ch in repos.channels.list_archived(
            "other-room", workspace_path="/workspace/other-room", limit=2, offset=2
        )
    ] == ["arch-chinese", "arch-older"]
    assert [
        ch.id
        for ch in repos.channels.list_archived(
            "other-room", workspace_path="/workspace/other-room", limit=2, offset=10
        )
    ] == []
    assert [
        ch.id
        for ch in repos.channels.list_archived(
            "other-room", workspace_path="/workspace/other-room", offset=2
        )
    ] == ["arch-chinese", "arch-older"]
    assert [
        ch.id
        for ch in repos.channels.list_archived(
            "other-room", workspace_path="/workspace/other-room", keyword="TIE", limit=5
        )
    ] == ["arch-tie-z", "arch-tie-a"]
    assert repos.channels.count_archived("other-room", keyword="TIE") == 2
    assert [
        ch.id
        for ch in repos.channels.list_archived(
            "other-room", workspace_path="/workspace/other-room", keyword="归档", limit=5
        )
    ] == ["arch-chinese"]
    assert repos.channels.count_archived("other-room", keyword="归档") == 1
    assert [
        ch.id
        for ch in repos.channels.list_by_status(
            "other-room",
            workspace_path="/workspace/other-room",
            status="all",
            keyword="  ARCH  ",
            limit=2,
        )
    ] == ["arch-tie-z", "arch-tie-a"]
    assert repos.channels.count_by_status("other-room", status="all", keyword="  ARCH  ") == 3
    assert [
        ch.id
        for ch in repos.channels.list_by_status(
            "other-room",
            workspace_path="/workspace/other-room",
            status="all",
            keyword="   ",
            limit=2,
        )
    ] == ["main", "arch-tie-z"]
    assert [
        ch.id
        for ch in repos.channels.list_by_status(
            "other-room", workspace_path="/workspace/other-room", status="all"
        )
    ] == ["main", "arch-tie-z", "arch-tie-a", "arch-chinese", "arch-older"]

    restored = repos.channels.channel(
        "other-room", "arch-tie-a", workspace_path="/workspace/other-room"
    ).model_copy(update={"status": "active", "archived_at": None})
    repos.channels.save(restored)
    repos.channels.mark_deleted("other-room", "arch-older", NOW + timedelta(minutes=20))
    session.expire_all()

    assert [
        ch.id
        for ch in repos.channels.list_active("other-room", workspace_path="/workspace/other-room")
    ] == [
        "main",
        "arch-tie-a",
    ]
    assert [
        ch.id
        for ch in repos.channels.list_archived("other-room", workspace_path="/workspace/other-room")
    ] == ["arch-tie-z", "arch-chinese"]
    assert [
        ch.id
        for ch in repos.channels.list_by_status(
            "other-room", workspace_path="/workspace/other-room", status="all"
        )
    ] == ["main", "arch-tie-a", "arch-tie-z", "arch-chinese"]


def test_delivery_channel_locators_and_sqlite_lock_noops(session: Session) -> None:
    session.add_all(
        [
            MessageRecord(
                room_id="room",
                channel_id="main",
                id="msg-submitting",
                seq=10,
                publisher_id="worker",
                content="submitting",
            ),
            MessageRecord(
                room_id="room",
                channel_id="side",
                id="msg-exit-prefix",
                seq=1,
                publisher_id="side-worker",
                publication_id="desktop-exit%_1",
                content="exit",
            ),
            MessageRecord(
                room_id="other-room",
                channel_id="main",
                id="msg-other-prefix",
                seq=1,
                publisher_id="worker",
                publication_id="desktop-exitXX1",
                content="other",
            ),
            MessageRecord(
                room_id="room",
                channel_id="main",
                id="msg-deleted-submitting",
                seq=11,
                publisher_id="worker",
                content="deleted",
            ),
        ]
    )
    session.flush()
    session.add_all(
        [
            DeliveryRecord(
                id="del-submitting",
                room_id="room",
                channel_id="main",
                message_id="msg-submitting",
                target_member_id="worker",
                target_session_id="worker",
                client_message_id="cid-main",
                status="submitting",
            ),
            DeliveryRecord(
                id="del-exit-pending",
                room_id="room",
                channel_id="side",
                message_id="msg-exit-prefix",
                target_member_id="side-worker",
                target_session_id="side-worker",
                client_message_id="cid-side",
                status="pending",
            ),
            DeliveryRecord(
                id="del-other-pending",
                room_id="other-room",
                channel_id="main",
                message_id="msg-other-prefix",
                target_member_id="worker",
                target_session_id="worker",
                client_message_id="cid-other",
                status="pending",
            ),
            DeliveryRecord(
                id="del-deleted-submitting",
                room_id="room",
                channel_id="main",
                message_id="msg-deleted-submitting",
                target_member_id="worker",
                target_session_id="side-worker",
                client_message_id="cid-deleted",
                status="submitting",
                is_deleted=True,
                deleted_at=NOW,
            ),
        ]
    )
    session.flush()

    repos = SQLAlchemyRepositories(session)
    assert repos.deliveries.has_submitting_for_session("worker") is True
    assert repos.deliveries.has_submitting_for_session("side-worker") is False

    assert repos.deliveries.channels_by_client_messages("worker", []) == []
    assert repos.deliveries.channels_by_client_messages(
        "worker", ["cid-main", "cid-other", "cid-main", "missing"]
    ) == [("other-room", "main"), ("room", "main")]
    assert repos.deliveries.channels_by_client_messages("side-worker", ["cid-deleted"]) == []

    assert repos.deliveries.recovery_channels("") == [("room", "main")]
    assert repos.deliveries.recovery_channels("desktop-exit%_") == [
        ("room", "main"),
        ("room", "side"),
    ]

    # Lock primitives are safe no-ops on SQLite.
    repos.rooms.lock("room")
    repos.rooms.lock_workspace("/workspace/room")
    repos.channels.lock("room", "main")
    repos.channels.lock_many([("room", "side"), ("room", "main")])
    repos.channels.lock_room_channels("room")

    # bump_activation_attempt enforces queued/unattempted/active SQL guards.
    session.add(
        MessageRecord(
            room_id="room",
            channel_id="main",
            id="msg-queued-act",
            seq=12,
            publisher_id="worker",
            content="queued",
        )
    )
    session.flush()
    queued_record = DeliveryRecord(
        id="del-queued-act",
        room_id="room",
        channel_id="main",
        message_id="msg-queued-act",
        target_member_id="worker",
        target_session_id="worker",
        client_message_id="cid-queued-act",
        status="queued",
        submission_method="queue",
        attempt_count=1,
        queued_submission_id="sub-1",
        receipt_metadata={"queue": "ok"},
        next_attempt_at=NOW,
    )
    session.add(queued_record)
    session.flush()

    bumped = repos.deliveries.bump_activation_attempt(
        "room", "main", "del-queued-act", NOW + timedelta(seconds=2)
    )
    assert bumped is not None
    assert bumped.queued_submission_id == "sub-1"
    queued_record.status = "received"
    session.flush()
    assert (
        repos.deliveries.bump_activation_attempt(
            "room", "main", "del-queued-act", NOW + timedelta(seconds=4)
        )
        is None
    )
