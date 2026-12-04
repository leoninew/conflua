from collections.abc import Sequence
from datetime import UTC, datetime

from conflua.application.dto.tasks import CreateTask, UpdateTask
from conflua.application.persistence import (
    Repositories,
    resolve_active_channel,
    resolve_channel,
)
from conflua.application.transactions import OperationGuard, RepositoryScope
from conflua.domain.identifiers import new_tsid
from conflua.domain.rooms.errors import RoomNotFoundError
from conflua.domain.rooms.models.tasks import CLOSED_STATUSES, Task, TaskStatus
from conflua.domain.rooms.tasks import validate_task_graph


def require_task(tasks: Sequence[Task], task_id: str) -> Task:
    for task in tasks:
        if task.id == task_id:
            return task
    raise RoomNotFoundError("任务不存在", code="task_not_found")


def require_active_member(
    repos: Repositories, room_id: str, channel_id: str, member_id: str | None
) -> None:
    if member_id is not None and repos.members.get_member(room_id, channel_id, member_id) is None:
        raise RoomNotFoundError("频道成员不存在", code="member_not_found")


def resolve_creator_id(
    repos: Repositories, room_id: str, channel_id: str, created_by_member_id: str | None
) -> str | None:
    if created_by_member_id is not None:
        require_active_member(repos, room_id, channel_id, created_by_member_id)
        return created_by_member_id
    for member in repos.members.list_members(room_id, channel_id):
        if member.kind == "human" and member.deleted_at is None:
            return member.id
    return None


class TaskService:
    def __init__(
        self, scope: RepositoryScope[Repositories], guard: OperationGuard, *, channel_id: str
    ) -> None:
        self.scope = scope
        self.guard = guard
        self.channel_id = channel_id

    def _tasks(self, repos: Repositories, room_id: str, *, active_only: bool = False) -> list[Task]:
        if active_only:
            resolve_active_channel(repos, room_id, self.channel_id)
        else:
            resolve_channel(repos, room_id, self.channel_id)
        return repos.tasks.list_tasks(room_id, self.channel_id)

    def list_tasks(
        self,
        room_id: str,
        *,
        status: TaskStatus | None = None,
        assignee_member_id: str | None = None,
        parent_task_id: str | None = None,
        include_closed: bool = True,
    ) -> list[Task]:
        with self.scope.read() as repos:
            return [
                task
                for task in self._tasks(repos, room_id)
                if (status is None or task.status == status)
                and (assignee_member_id is None or task.assignee_member_id == assignee_member_id)
                and (parent_task_id is None or task.parent_task_id == parent_task_id)
                and (include_closed or task.status not in CLOSED_STATUSES)
            ]

    def get(self, room_id: str, task_id: str) -> Task:
        with self.scope.read() as repos:
            return require_task(self._tasks(repos, room_id), task_id)

    def by_seq(self, room_id: str, seq: int) -> Task:
        with self.scope.read() as repos:
            for task in self._tasks(repos, room_id):
                if task.seq == seq:
                    return task
            raise RoomNotFoundError("任务不存在", code="task_not_found")

    def create(
        self, room_id: str, request: CreateTask, *, created_by_member_id: str | None = None
    ) -> Task:
        with self.guard.room(room_id), self.scope.write() as repos:
            tasks = self._tasks(repos, room_id, active_only=True)
            require_active_member(repos, room_id, self.channel_id, request.assignee_member_id)
            creator_id = resolve_creator_id(repos, room_id, self.channel_id, created_by_member_id)
            now = datetime.now(UTC)
            task = Task(
                id=new_tsid(),
                room_id=room_id,
                channel_id=self.channel_id,
                seq=repos.tasks.next_seq(room_id, self.channel_id),
                created_by_member_id=creator_id,
                created_at=now,
                updated_at=now,
                started_at=now if request.status == "in_progress" else None,
                finished_at=now if request.status in CLOSED_STATUSES else None,
                **request.model_dump(),
            )
            validate_task_graph(tasks, task)
            repos.tasks.save(task)
            repos.events.append(room_id, self.channel_id, "task", task.id)
            return task

    def update(self, room_id: str, task_id: str, request: UpdateTask) -> Task:
        with self.guard.room(room_id), self.scope.write() as repos:
            tasks = self._tasks(repos, room_id, active_only=True)
            original = require_task(tasks, task_id)
            changes = request.model_dump(
                exclude_unset=True, exclude={"clear_parent", "clear_assignee"}
            )
            if request.clear_parent:
                changes["parent_task_id"] = None
            if request.clear_assignee:
                changes["assignee_member_id"] = None
            if "assignee_member_id" in changes:
                require_active_member(repos, room_id, self.channel_id, request.assignee_member_id)
            task = original.model_copy(update=changes)
            if task != original:
                validate_task_graph(tasks, task)
                now = datetime.now(UTC)
                task.updated_at = now
                if task.status != original.status:
                    if task.status == "in_progress" and task.started_at is None:
                        task.started_at = now
                    if original.status in CLOSED_STATUSES and task.status not in CLOSED_STATUSES:
                        task.finished_at = None
                    elif original.status not in CLOSED_STATUSES and task.status in CLOSED_STATUSES:
                        task.finished_at = now
                repos.tasks.save(task)
                repos.events.append(room_id, self.channel_id, "task", task_id)
            return task

    def delete(self, room_id: str, task_id: str) -> None:
        with self.guard.room(room_id), self.scope.write() as repos:
            require_task(self._tasks(repos, room_id, active_only=True), task_id)
            repos.tasks.delete(room_id, self.channel_id, {task_id}, datetime.now(UTC))
            repos.events.append(room_id, self.channel_id, "task", task_id)

    def clear(self, room_id: str, statuses: Sequence[TaskStatus] | None = None) -> int:
        selected = set(CLOSED_STATUSES if statuses is None else statuses)
        with self.guard.room(room_id), self.scope.write() as repos:
            ids = {
                task.id
                for task in self._tasks(repos, room_id, active_only=True)
                if task.status in selected
            }
            if ids:
                repos.tasks.delete(room_id, self.channel_id, ids, datetime.now(UTC))
                repos.events.append(room_id, self.channel_id, "task", self.channel_id)
            return len(ids)
