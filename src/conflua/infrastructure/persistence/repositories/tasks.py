from collections import defaultdict
from datetime import datetime

from sqlalchemy import delete, false, func, or_, select

from conflua.domain.rooms.models.tasks import Task
from conflua.infrastructure.persistence.orm.repository import SQLAlchemyRepository
from conflua.infrastructure.persistence.schema.models import TaskDependencyRecord, TaskRecord


class SQLAlchemyTaskRepository(SQLAlchemyRepository):
    def _active_tasks(self, room_id: str, channel_id: str) -> list[TaskRecord]:
        return self.scalars(
            select(TaskRecord)
            .where(
                TaskRecord.room_id == room_id,
                TaskRecord.channel_id == channel_id,
                TaskRecord.is_deleted == false(),
            )
            .order_by(TaskRecord.seq)
        )

    def list_tasks(self, room_id: str, channel_id: str) -> list[Task]:
        records = self._active_tasks(room_id, channel_id)
        dependencies: dict[str, list[str]] = defaultdict(list)
        for task_id, depends_on_id in self.tuples(
            select(TaskDependencyRecord.task_id, TaskDependencyRecord.depends_on_task_id)
            .where(
                TaskDependencyRecord.room_id == room_id,
                TaskDependencyRecord.channel_id == channel_id,
            )
            .order_by(TaskDependencyRecord.task_id, TaskDependencyRecord.position)
        ):
            dependencies[task_id].append(depends_on_id)
        return [
            Task.model_validate(
                {
                    "id": record.id,
                    "room_id": record.room_id,
                    "channel_id": record.channel_id,
                    "seq": record.seq,
                    "parent_task_id": record.parent_task_id,
                    "depends_on_task_ids": dependencies[record.id],
                    "title": record.title,
                    "description": record.description,
                    "status": record.status,
                    "assignee_member_id": record.assignee_member_id,
                    "created_by_member_id": record.created_by_member_id,
                    "note": record.note,
                    "source_message_seq": record.source_message_seq,
                    "created_at": record.created_at,
                    "updated_at": record.updated_at or record.created_at,
                    "started_at": record.started_at,
                    "finished_at": record.finished_at,
                }
            )
            for record in records
        ]

    def next_seq(self, room_id: str, channel_id: str) -> int:
        return self.scalar_one(
            select(func.coalesce(func.max(TaskRecord.seq), 0) + 1).where(
                TaskRecord.room_id == room_id,
                TaskRecord.channel_id == channel_id,
            )
        )

    def save(self, task: Task) -> None:
        self.merge(TaskRecord(**task.model_dump(exclude={"depends_on_task_ids"})), flush=True)
        self.execute(
            delete(TaskDependencyRecord).where(
                TaskDependencyRecord.room_id == task.room_id,
                TaskDependencyRecord.channel_id == task.channel_id,
                TaskDependencyRecord.task_id == task.id,
            )
        )
        self.add_all(
            (
                TaskDependencyRecord(
                    room_id=task.room_id,
                    channel_id=task.channel_id,
                    task_id=task.id,
                    depends_on_task_id=depends_on_id,
                    position=position,
                )
                for position, depends_on_id in enumerate(task.depends_on_task_ids)
            ),
            flush=True,
        )

    def delete(self, room_id: str, channel_id: str, task_ids: set[str], at: datetime) -> None:
        if not task_ids:
            return
        records = self._active_tasks(room_id, channel_id)
        removed_parents = {
            record.id: record.parent_task_id for record in records if record.id in task_ids
        }
        affected_owners = set(
            self.execute(
                delete(TaskDependencyRecord)
                .where(
                    TaskDependencyRecord.room_id == room_id,
                    TaskDependencyRecord.channel_id == channel_id,
                    or_(
                        TaskDependencyRecord.task_id.in_(removed_parents),
                        TaskDependencyRecord.depends_on_task_id.in_(removed_parents),
                    ),
                )
                .returning(TaskDependencyRecord.task_id)
            ).scalars()
        )
        for record in records:
            if record.id in removed_parents:
                record.is_deleted = True
                record.deleted_at = at
                record.updated_at = at
                continue
            parent_id = record.parent_task_id
            while parent_id is not None and parent_id in removed_parents:
                parent_id = removed_parents[parent_id]
            if parent_id != record.parent_task_id or record.id in affected_owners:
                record.parent_task_id = parent_id
                record.updated_at = at
        self.flush()
