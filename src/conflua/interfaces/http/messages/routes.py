from datetime import datetime
from typing import Annotated

from fastapi import APIRouter, Path, Query, Response

from conflua.application.dto.messages import (
    CreateMessage,
    MessagePage,
    MessageUpdatesQuery,
    build_message_search_filter,
)
from conflua.domain.rooms.models import Message
from conflua.domain.rooms.text import NulFreeText
from conflua.interfaces.http.message_output import MessageOutputDependency
from conflua.interfaces.http.persistence import (
    RequestManagementRoomIdDependency,
    RequestRoomIdDependency,
)
from conflua.interfaces.http.rooms.dependencies import (
    ManagementRoomQueriesDependency,
    MessageServiceDependency,
)

router = APIRouter(prefix="/channel/{channel_id}", tags=["message"])


@router.get("/message")
def list_messages(
    room_id: RequestManagementRoomIdDependency,
    queries: ManagementRoomQueriesDependency,
    output: MessageOutputDependency,
    member_id: Annotated[str | None, Query()] = None,
    keyword: Annotated[NulFreeText | None, Query(max_length=200)] = None,
    sender_id: Annotated[list[NulFreeText] | None, Query()] = None,
    exclude_sender_id: Annotated[list[NulFreeText] | None, Query()] = None,
    recipient_id: Annotated[list[NulFreeText] | None, Query()] = None,
    exclude_recipient_id: Annotated[list[NulFreeText] | None, Query()] = None,
    group_id: Annotated[list[NulFreeText] | None, Query()] = None,
    exclude_group_id: Annotated[list[NulFreeText] | None, Query()] = None,
    group_name: Annotated[list[NulFreeText] | None, Query()] = None,
    exclude_group_name: Annotated[list[NulFreeText] | None, Query()] = None,
    term: Annotated[list[NulFreeText] | None, Query()] = None,
    exclude_term: Annotated[list[NulFreeText] | None, Query()] = None,
    after: Annotated[datetime | None, Query()] = None,
    before: Annotated[datetime | None, Query()] = None,
    seq_min: Annotated[int | None, Query(ge=1)] = None,
    seq_max: Annotated[int | None, Query(ge=1)] = None,
    has_reply: Annotated[bool | None, Query()] = None,
    has_code: Annotated[bool | None, Query()] = None,
    has_image: Annotated[bool | None, Query()] = None,
    before_seq: Annotated[int | None, Query(ge=1)] = None,
    after_seq: Annotated[int | None, Query(ge=1)] = None,
    around_seq: Annotated[int | None, Query(ge=1)] = None,
    limit: Annotated[int, Query(ge=1, le=200)] = 50,
) -> MessagePage:
    search_filter = build_message_search_filter(
        sender_ids=sender_id,
        exclude_sender_ids=exclude_sender_id,
        recipient_ids=recipient_id,
        exclude_recipient_ids=exclude_recipient_id,
        group_ids=group_id,
        exclude_group_ids=exclude_group_id,
        group_names=group_name,
        exclude_group_names=exclude_group_name,
        terms=term,
        exclude_terms=exclude_term,
        created_after=after,
        created_before=before,
        seq_min=seq_min,
        seq_max=seq_max,
        has_reply=has_reply,
        has_code=has_code,
        has_image=has_image,
    )
    if search_filter is not None:
        page = queries.page(
            room_id,
            member_id=member_id,
            keyword=keyword,
            search_filter=search_filter,
            before_seq=before_seq,
            after_seq=after_seq,
            around_seq=around_seq,
            limit=limit,
        )
    else:
        page = queries.page(
            room_id,
            member_id=member_id,
            keyword=keyword,
            before_seq=before_seq,
            after_seq=after_seq,
            around_seq=around_seq,
            limit=limit,
        )
    return output.page(room_id, page)


@router.post("/message", status_code=201)
def create_message(
    request: CreateMessage,
    room_id: RequestRoomIdDependency,
    service: MessageServiceDependency,
    output: MessageOutputDependency,
) -> Message:
    return output.message(room_id, service.post_message(room_id, request))


@router.post("/message/updates")
def get_message_updates(
    request: MessageUpdatesQuery,
    room_id: RequestManagementRoomIdDependency,
    queries: ManagementRoomQueriesDependency,
    output: MessageOutputDependency,
) -> list[Message]:
    return [
        output.message(room_id, message) for message in queries.message_updates(room_id, request)
    ]


@router.get("/message/by-seq/{seq}")
def get_message_by_seq(
    seq: Annotated[int, Path(ge=1)],
    room_id: RequestManagementRoomIdDependency,
    queries: ManagementRoomQueriesDependency,
    output: MessageOutputDependency,
) -> Message:
    return output.message(room_id, queries.message_by_seq(room_id, seq))


@router.get("/message/{message_id}")
def get_message(
    message_id: str,
    room_id: RequestManagementRoomIdDependency,
    queries: ManagementRoomQueriesDependency,
    output: MessageOutputDependency,
) -> Message:
    return output.message(room_id, queries.message(room_id, message_id))


@router.delete("/message/{message_id}", status_code=204)
def delete_message(
    message_id: str,
    room_id: RequestRoomIdDependency,
    service: MessageServiceDependency,
) -> Response:
    service.delete_message(room_id, message_id)
    return Response(status_code=204)


@router.get("/publication/{publication_id}")
def get_publication(
    publication_id: str,
    room_id: RequestRoomIdDependency,
    service: MessageServiceDependency,
    output: MessageOutputDependency,
) -> Message:
    return output.message(room_id, service.publication(room_id, publication_id))
