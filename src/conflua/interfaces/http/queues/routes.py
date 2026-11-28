from typing import Annotated

from fastapi import APIRouter, Query

from conflua.application.dto.messages import (
    ClearedMessageQueue,
    MessageQueuePage,
    QueueClearQuery,
)
from conflua.interfaces.http.message_output import MessageOutputDependency
from conflua.interfaces.http.persistence import IndependentRoomIdDependency, RequestRoomIdDependency
from conflua.interfaces.http.rooms.dependencies import (
    MessageServiceDependency,
    QueueClearServiceDependency,
    QueueDriverDependency,
    RoomQueriesDependency,
)

router = APIRouter(prefix="/channel/{channel_id}/queue", tags=["queue"])


@router.get("")
def get_message_queue(
    room_id: RequestRoomIdDependency,
    queries: RoomQueriesDependency,
    output: MessageOutputDependency,
    member_id: Annotated[str | None, Query()] = None,
    before_seq: Annotated[int | None, Query(ge=1)] = None,
    limit: Annotated[int, Query(ge=1, le=200)] = 50,
) -> MessageQueuePage:
    page = queries.queue(room_id, member_id=member_id, before_seq=before_seq, limit=limit)
    return output.page(room_id, page)


@router.delete("", response_model_exclude_none=True)
def clear_message_queue(
    room_id: IndependentRoomIdDependency,
    service: MessageServiceDependency,
    queue_clear_service: QueueClearServiceDependency,
    driver: QueueDriverDependency,
    query: Annotated[QueueClearQuery, Query()],
) -> ClearedMessageQueue:
    if query.clear_codex:
        return queue_clear_service.clear_queue_with_codex(
            room_id, driver, member_id=query.member_id
        )
    return service.clear_queue(room_id, member_id=query.member_id)


@router.delete("/{message_id}", response_model_exclude_none=True)
def delete_queue_message(
    message_id: str,
    room_id: RequestRoomIdDependency,
    service: MessageServiceDependency,
) -> ClearedMessageQueue:
    return service.delete_queue_message(room_id, message_id)
