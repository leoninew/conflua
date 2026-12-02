from collections.abc import Sequence
from graphlib import CycleError, TopologicalSorter

from conflua.domain.rooms.errors import RoomConflictError, RoomNotFoundError
from conflua.domain.rooms.models.tasks import Task


def validate_task_graph(tasks: Sequence[Task], candidate: Task) -> None:
    by_id = {task.id: task for task in tasks}
    by_id[candidate.id] = candidate
    visited = {candidate.id}
    parent_id = candidate.parent_task_id
    while parent_id is not None:
        if parent_id in visited:
            raise RoomConflictError("任务父子关系存在循环", code="task_parent_cycle")
        parent = by_id.get(parent_id)
        if parent is None:
            raise RoomNotFoundError("父任务不存在", code="task_parent_not_found")
        visited.add(parent_id)
        parent_id = parent.parent_task_id

    if any(dependency not in by_id for dependency in candidate.depends_on_task_ids):
        raise RoomNotFoundError("前置任务不存在", code="task_dependency_not_found")
    graph = TopologicalSorter({task.id: task.depends_on_task_ids for task in by_id.values()})
    try:
        graph.prepare()
    except CycleError as exc:
        raise RoomConflictError("任务依赖关系存在循环", code="task_dependency_cycle") from exc
