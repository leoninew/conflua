from typing import Annotated

from fastapi import Depends

from conflua.application.tasks.service import TaskService
from conflua.interfaces.http.persistence import OperationGuardDependency, RequestScopeDependency


def get_task_service(
    channel_id: str, scope: RequestScopeDependency, guard: OperationGuardDependency
) -> TaskService:
    return TaskService(scope, guard, channel_id=channel_id)


TaskServiceDependency = Annotated[TaskService, Depends(get_task_service)]
