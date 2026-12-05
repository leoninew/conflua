from collections.abc import Sequence
from datetime import UTC, datetime, timedelta
from pathlib import Path
from unittest.mock import ANY, MagicMock, Mock, call

import pytest

from conflua.application.channels.ports import WorktreeDriver
from conflua.application.channels.service import ChannelService
from conflua.application.dto.members import RemoveMemberRequest
from conflua.application.dto.tasks import CreateTask, UpdateTask
from conflua.application.members.groups import MemberGroupService
from conflua.application.members.service import MemberService
from conflua.application.members.sessions import SessionDriver
from conflua.application.rooms.service import RoomService
from conflua.application.tasks import service as task_service
from conflua.application.tasks.ports import TaskRepository
from conflua.application.tasks.service import TaskService
from conflua.domain.rooms.models import MemberGroup, RoomState
from conflua.domain.rooms.models.tasks import Task, TaskStatus

ROOM = "conflua"
CHANNEL = "channel-default"


@pytest.fixture
def service(room_scope: MagicMock, operation_guard: MagicMock, repositories: Mock) -> TaskService:
    saved: dict[str, Task] = {}
    tasks = repositories.tasks = Mock(spec=TaskRepository)
    tasks.list_tasks.side_effect = lambda *args: list(saved.values())
    tasks.next_seq.side_effect = lambda *args: len(saved) + 1
    tasks.save.side_effect = lambda task: saved.update({task.id: task})
    return TaskService(room_scope, operation_guard, channel_id=CHANNEL)


def test_status_updates_and_partial_edits_emit_only_task_events(
    service: TaskService, repositories: Mock, operation_guard: MagicMock
) -> None:
    root = service.create(ROOM, CreateTask(title="Plan"))
    task = service.create(
        ROOM,
        CreateTask(
            title="Implement",
            parent_task_id=root.id,
            depends_on_task_ids=[root.id],
            assignee_member_id="backend-worker",
            source_message_seq=12,
        ),
        created_by_member_id="user",
    )
    assert (task.seq, task.status, task.created_by_member_id) == (2, "todo", "user")
    statuses: tuple[TaskStatus, ...] = ("done", "blocked", "cancelled", "in_progress", "todo")
    for status in statuses:
        updated = service.update(ROOM, task.id, UpdateTask(status=status))
        assert updated.status == status
        assert (updated.parent_task_id, updated.depends_on_task_ids) == (root.id, [root.id])
        assert (updated.assignee_member_id, updated.source_message_seq) == ("backend-worker", 12)
    detached = service.update(
        ROOM, task.id, UpdateTask(clear_parent=True, clear_assignee=True, depends_on_task_ids=[])
    )
    assert (detached.parent_task_id, detached.assignee_member_id, detached.depends_on_task_ids) == (
        None,
        None,
        [],
    )
    assert service.get(ROOM, task.id) == service.by_seq(ROOM, 2) == detached
    service.delete(ROOM, task.id)
    repositories.tasks.delete.assert_called_once_with(ROOM, CHANNEL, {task.id}, ANY)
    assert repositories.events.append.call_args_list == [
        call(ROOM, CHANNEL, "task", root.id),
        *[call(ROOM, CHANNEL, "task", task.id)] * (len(statuses) + 3),
    ]
    assert repositories.messages.mock_calls == repositories.deliveries.mock_calls == []
    operation_guard.room.assert_not_called()


def test_task_timing_starts_once_and_records_each_closure(
    service: TaskService, monkeypatch: pytest.MonkeyPatch
) -> None:
    created_at = datetime(2026, 12, 3, tzinfo=UTC)
    started_at = created_at + timedelta(hours=1)
    finished_at = started_at + timedelta(minutes=40)
    reopened_at = finished_at + timedelta(hours=1)
    reclosed_at = reopened_at + timedelta(minutes=20)
    clock = Mock()
    clock.now.side_effect = [
        created_at,
        started_at,
        started_at + timedelta(minutes=10),
        finished_at,
        finished_at + timedelta(minutes=5),
        finished_at + timedelta(minutes=10),
        reopened_at,
        reclosed_at,
    ]
    monkeypatch.setattr(task_service, "datetime", clock)

    task = service.create(ROOM, CreateTask(title="Implement"))
    assert task.started_at is None and task.finished_at is None
    started = service.update(ROOM, task.id, UpdateTask(status="in_progress"))
    assert started.started_at == started_at and started.finished_at is None
    blocked = service.update(ROOM, task.id, UpdateTask(status="blocked"))
    assert blocked.started_at == started_at and blocked.finished_at is None

    closed = service.update(ROOM, task.id, UpdateTask(status="done"))
    edited = service.update(ROOM, task.id, UpdateTask(note="Confirmed"))
    cancelled = service.update(ROOM, task.id, UpdateTask(status="cancelled"))
    for ended in (closed, edited, cancelled):
        assert ended.started_at == started_at and ended.finished_at == finished_at

    reopened = service.update(ROOM, task.id, UpdateTask(status="in_progress"))
    assert reopened.started_at == started_at and reopened.finished_at is None
    reclosed = service.update(ROOM, task.id, UpdateTask(status="cancelled"))
    assert reclosed.started_at == started_at and reclosed.finished_at == reclosed_at


def test_task_timing_respects_status_on_creation(service: TaskService) -> None:
    active = service.create(ROOM, CreateTask(title="Started", status="in_progress"))
    assert active.started_at == active.created_at and active.finished_at is None
    closed = service.create(ROOM, CreateTask(title="Cancelled", status="cancelled"))
    assert closed.started_at is None and closed.finished_at == closed.created_at


@pytest.mark.parametrize(
    "statuses, expected", [(None, ["done", "cancelled"]), (["blocked"], ["blocked"])]
)
def test_filters_and_clear_select_only_matching_tasks(
    service: TaskService,
    repositories: Mock,
    statuses: Sequence[TaskStatus] | None,
    expected: list[TaskStatus],
) -> None:
    root = service.create(ROOM, CreateTask(title="Plan"))
    by_status: dict[TaskStatus, Task] = {}
    child_statuses: tuple[TaskStatus, ...] = ("blocked", "done", "cancelled")
    for status in child_statuses:
        by_status[status] = service.create(
            ROOM,
            CreateTask(
                title=status,
                status=status,
                parent_task_id=root.id,
                assignee_member_id="test-worker",
            ),
        )
    assert service.list_tasks(ROOM, include_closed=False) == [root, by_status["blocked"]]
    assert service.list_tasks(ROOM, parent_task_id=root.id) == list(by_status.values())
    assert service.list_tasks(ROOM, assignee_member_id="test-worker") == list(by_status.values())
    assert service.list_tasks(ROOM, status="done") == [by_status["done"]]
    assert service.clear(ROOM, statuses) == len(expected)
    repositories.tasks.delete.assert_called_once_with(
        ROOM, CHANNEL, {by_status[status].id for status in expected}, ANY
    )
    assert repositories.events.append.call_args == call(ROOM, CHANNEL, "task", CHANNEL)


@pytest.mark.parametrize(
    "action",
    [
        "clear_channel",
        "archive_channel",
        "delete_channel",
        "delete_room",
        "remove_member",
        "delete_group",
    ],
)
def test_room_lifecycle_does_not_mutate_tasks(
    service: TaskService, repositories: Mock, room_state: RoomState, tmp_path: Path, action: str
) -> None:
    scope, guard = service.scope, service.guard
    driver = Mock(spec=SessionDriver)
    channel = "channel-side"
    worker = next(member for member in room_state.members if member.id == "backend-worker")
    TaskService(scope, guard, channel_id=channel).create(
        ROOM, CreateTask(title="Retain the handoff", status="done", assignee_member_id=worker.id)
    )
    repositories.tasks.reset_mock()

    match action:
        case "clear_channel":
            driver.connected_sessions.return_value = []
            rooms = RoomService(scope, guard, channel_id=channel)
            rooms.clear_room(ROOM, driver)
        case "archive_channel":
            channels = ChannelService(scope, guard, Mock(spec=WorktreeDriver), tmp_path)
            channels.archive(ROOM, channel, close_session=False)
        case "delete_channel":
            channels = ChannelService(scope, guard, Mock(spec=WorktreeDriver), tmp_path)
            channels.delete(ROOM, channel)
        case "delete_room":
            RoomService(scope, guard).delete_room(ROOM, close_session=False)
        case "remove_member":
            members = MemberService(scope, guard, driver, channel_id=channel)
            members.remove_member(ROOM, worker.id, RemoveMemberRequest(close_session=False))
        case "delete_group":
            group = MemberGroup(id="work", room_id=ROOM, channel_id=channel, name="Work")
            worker.group_id = group.id
            repositories.groups.list_groups.return_value = [group]
            MemberGroupService(scope, guard, channel_id=channel).delete(
                ROOM, group.id, confirm_contents=True
            )

    repositories.tasks.save.assert_not_called()
    repositories.tasks.delete.assert_not_called()


def test_blank_text_normalization_and_creator_fallback(
    service: TaskService, repositories: Mock, room_state: RoomState
) -> None:
    web_created = service.create(
        ROOM,
        CreateTask(title="Web task", description="", note="   \n\t  "),
    )
    assert (web_created.created_by_member_id, web_created.description, web_created.note) == (
        "user",
        None,
        None,
    )

    repositories.tasks.reset_mock()
    repositories.events.reset_mock()
    unchanged = service.update(ROOM, web_created.id, UpdateTask(description="   ", note=""))
    assert unchanged == web_created
    repositories.tasks.save.assert_not_called()
    repositories.events.append.assert_not_called()

    multiline_description = "  第一行\n\t第二行  "
    multiline_note = "  备注一\n备注二  "
    formatted = service.update(
        ROOM,
        web_created.id,
        UpdateTask(description=multiline_description, note=multiline_note),
    )
    assert (formatted.description, formatted.note) == (multiline_description, multiline_note)

    cleared = service.update(ROOM, web_created.id, UpdateTask(description="\n", note="  "))
    assert cleared.description is None and cleared.note is None

    explicit = service.create(
        ROOM,
        CreateTask(title="Agent task", description=multiline_description),
        created_by_member_id="backend-worker",
    )
    assert (explicit.created_by_member_id, explicit.description) == (
        "backend-worker",
        multiline_description,
    )

    room_state.members[:] = [member for member in room_state.members if member.kind != "human"]
    without_human = service.create(ROOM, CreateTask(title="No human task"))
    assert without_human.created_by_member_id is None
