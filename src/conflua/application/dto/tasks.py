from typing import Self

from pydantic import ConfigDict, Field, model_validator

from conflua.domain.rooms.models.base import RoomModel
from conflua.domain.rooms.models.tasks import (
    CLOSED_STATUSES,
    DependencyIds,
    ReferenceId,
    SourceMessageSeq,
    Task,
    TaskDescription,
    TaskNote,
    TaskStatus,
    TaskTitle,
)


class TaskFields(RoomModel):
    model_config = ConfigDict(extra="forbid")

    parent_task_id: ReferenceId | None = None
    depends_on_task_ids: DependencyIds = Field(default_factory=list)
    description: TaskDescription | None = None
    status: TaskStatus = "todo"
    assignee_member_id: ReferenceId | None = None
    note: TaskNote | None = None
    source_message_seq: SourceMessageSeq | None = None


class CreateTask(TaskFields):
    title: TaskTitle


class UpdateTask(TaskFields):
    title: TaskTitle | None = None
    clear_parent: bool = False
    clear_assignee: bool = False

    @model_validator(mode="after")
    def validate_patch(self) -> Self:
        if "title" in self.model_fields_set and self.title is None:
            raise ValueError("Task title cannot be null")
        if self.clear_parent and self.parent_task_id is not None:
            raise ValueError("Cannot set and clear the parent together")
        if self.clear_assignee and self.assignee_member_id is not None:
            raise ValueError("Cannot set and clear the assignee together")
        return self


class TaskList(RoomModel):
    tasks: list[Task]


class ClearTasks(RoomModel):
    model_config = ConfigDict(extra="forbid")

    statuses: list[TaskStatus] = Field(default_factory=lambda: list(CLOSED_STATUSES))


class ClearedTasks(RoomModel):
    cleared_count: int
