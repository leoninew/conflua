from datetime import datetime
from typing import Annotated, Literal

from pydantic import AfterValidator, Field, PositiveInt, StringConstraints

from conflua.domain.rooms.models.base import RoomModel
from conflua.domain.rooms.text import NulFreeText, validate_nul_free_text

TaskStatus = Literal["todo", "in_progress", "blocked", "done", "cancelled"]
CLOSED_STATUSES: tuple[TaskStatus, ...] = ("done", "cancelled")
TaskTitle = Annotated[
    str,
    StringConstraints(strip_whitespace=True, min_length=1, max_length=200),
    AfterValidator(validate_nul_free_text),
]
TaskDescription = Annotated[NulFreeText, Field(max_length=4000)]
TaskNote = Annotated[NulFreeText, Field(max_length=2000)]
SourceMessageSeq = Annotated[int, Field(strict=True, ge=1, le=2**63 - 1)]
ReferenceId = Annotated[NulFreeText, Field(min_length=1, max_length=128)]


def unique_ids(ids: list[str]) -> list[str]:
    return list(dict.fromkeys(ids))


DependencyIds = Annotated[list[ReferenceId], AfterValidator(unique_ids)]


class Task(RoomModel):
    id: str
    room_id: str
    channel_id: str
    seq: PositiveInt
    parent_task_id: ReferenceId | None = None
    depends_on_task_ids: DependencyIds = Field(default_factory=list)
    title: TaskTitle
    description: TaskDescription | None = None
    status: TaskStatus = "todo"
    assignee_member_id: ReferenceId | None = None
    created_by_member_id: ReferenceId | None = None
    note: TaskNote | None = None
    source_message_seq: SourceMessageSeq | None = None
    created_at: datetime
    updated_at: datetime
