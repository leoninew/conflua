from typing import Annotated

from fastapi import APIRouter, Body, Path, Request, Response

from conflua.application.dto.tasks import ClearedTasks, ClearTasks, CreateTask, TaskList, UpdateTask
from conflua.domain.rooms.models.tasks import Task, TaskStatus
from conflua.interfaces.http.persistence import RequestRoomIdDependency
from conflua.interfaces.http.tasks.dependencies import TaskServiceDependency

router = APIRouter(prefix="/channel/{channel_id}/task", tags=["task"])


@router.get("")
def list_tasks(
    room_id: RequestRoomIdDependency,
    service: TaskServiceDependency,
    status: TaskStatus | None = None,
    assignee_member_id: str | None = None,
    parent_task_id: str | None = None,
    include_closed: bool = True,
) -> TaskList:
    return TaskList(
        tasks=service.list_tasks(
            room_id,
            status=status,
            assignee_member_id=assignee_member_id,
            parent_task_id=parent_task_id,
            include_closed=include_closed,
        )
    )


@router.post("", status_code=201)
def create_task(
    payload: CreateTask,
    request: Request,
    room_id: RequestRoomIdDependency,
    service: TaskServiceDependency,
) -> Task:
    return service.create(
        room_id, payload, created_by_member_id=getattr(request.state, "caller_member_id", None)
    )


@router.post("/clear")
def clear_tasks(
    room_id: RequestRoomIdDependency,
    service: TaskServiceDependency,
    payload: Annotated[ClearTasks, Body(default_factory=ClearTasks)],
) -> ClearedTasks:
    return ClearedTasks(cleared_count=service.clear(room_id, payload.statuses))


@router.get("/by-seq/{seq}")
def get_task_by_seq(
    seq: Annotated[int, Path(ge=1)],
    room_id: RequestRoomIdDependency,
    service: TaskServiceDependency,
) -> Task:
    return service.by_seq(room_id, seq)


@router.get("/{task_id}")
def get_task(
    task_id: str, room_id: RequestRoomIdDependency, service: TaskServiceDependency
) -> Task:
    return service.get(room_id, task_id)


@router.patch("/{task_id}")
def update_task(
    task_id: str,
    payload: UpdateTask,
    room_id: RequestRoomIdDependency,
    service: TaskServiceDependency,
) -> Task:
    return service.update(room_id, task_id, payload)


@router.delete("/{task_id}", status_code=204)
def delete_task(
    task_id: str, room_id: RequestRoomIdDependency, service: TaskServiceDependency
) -> Response:
    service.delete(room_id, task_id)
    return Response(status_code=204)
