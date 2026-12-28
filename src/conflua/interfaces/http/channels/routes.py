from typing import Annotated

from fastapi import APIRouter, Query, Response

from conflua.application.dto.channels import (
    ArchiveChannel,
    Channel,
    ChannelId,
    ChannelPage,
    ChannelSnapshot,
    CreateChannel,
    IssuedChannelId,
    RoomWorktreeContext,
    UnarchiveChannel,
    UpdateChannel,
    WorktreeRemovalPreview,
)
from conflua.application.dto.rooms import (
    ChannelMessageHead,
    ClearedRoom,
    RoomActivity,
    RoomEventPage,
    RoomMetadata,
)
from conflua.domain.rooms.models import ChannelListStatus
from conflua.domain.rooms.text import NulFreeText
from conflua.interfaces.http.channels.dependencies import (
    ChannelArchiveServiceDependency,
    ChannelQueriesDependency,
    ChannelServiceDependency,
)
from conflua.interfaces.http.members.dependencies import SessionDriverDependency
from conflua.interfaces.http.message_output import MessageOutputDependency
from conflua.interfaces.http.persistence import IndependentRoomIdDependency, RequestRoomIdDependency
from conflua.interfaces.http.read_cursors.dependencies import ReadCursorsDependency
from conflua.interfaces.http.rooms.dependencies import (
    RoomClearServiceDependency,
    RoomQueriesDependency,
)

router = APIRouter(tags=["channel"])


@router.get("/room/{room_id}/channel")
def list_channels(
    room_id: ChannelId,
    queries: ChannelQueriesDependency,
    status: Annotated[ChannelListStatus, Query()] = "active",
    keyword: Annotated[NulFreeText | None, Query(max_length=200)] = None,
    limit: Annotated[int | None, Query(ge=1, le=200)] = None,
    offset: Annotated[int, Query(ge=0)] = 0,
) -> ChannelPage:
    channels, total = queries.channels_summary(
        room_id, status=status, keyword=keyword, limit=limit, offset=offset
    )
    return ChannelPage(channels=channels, total=total)


@router.get("/room/{room_id}/worktree-context")
def get_room_worktree_context(
    room_id: ChannelId, service: ChannelServiceDependency
) -> RoomWorktreeContext:
    return service.worktree_context(room_id)


@router.post("/room/{room_id}/channel/issue-id")
def issue_channel_id(room_id: ChannelId, service: ChannelServiceDependency) -> IssuedChannelId:
    return service.issue_id(room_id)


@router.post("/room/{room_id}/channel", status_code=201)
def create_channel(
    room_id: ChannelId, request: CreateChannel, service: ChannelServiceDependency
) -> Channel:
    return service.create(room_id, request)


@router.get("/channel/message-heads")
def channel_message_heads(
    response: Response,
    queries: RoomQueriesDependency,
    read_cursors: ReadCursorsDependency,
) -> list[ChannelMessageHead]:
    heads, has_active_agents = queries.channel_message_heads_summary()
    response.headers["X-Conflua-Active-Agents"] = "1" if has_active_agents else "0"
    return read_cursors.attach_seen_seqs(heads)


@router.get("/channel/{channel_id}")
def get_channel(
    channel_id: ChannelId,
    queries: ChannelQueriesDependency,
    service: ChannelServiceDependency,
) -> Channel:
    room_id = service.resolve_room_id(channel_id)
    return queries.channel(room_id, channel_id)


@router.patch("/channel/{channel_id}")
def update_channel(
    channel_id: ChannelId,
    request: UpdateChannel,
    service: ChannelServiceDependency,
) -> Channel:
    room_id = service.resolve_room_id(channel_id)
    return service.update(room_id, channel_id, request)


@router.get("/channel/{channel_id}/worktree-removal-preview")
def get_worktree_removal_preview(
    channel_id: ChannelId, service: ChannelServiceDependency
) -> WorktreeRemovalPreview:
    room_id = service.resolve_room_id(channel_id)
    return service.preview_worktree_removal(room_id, channel_id)


@router.delete("/channel/{channel_id}", status_code=204)
def delete_channel(
    channel_id: ChannelId,
    service: ChannelArchiveServiceDependency,
    driver: SessionDriverDependency,
    close_session: bool = True,
    remove_worktree: bool = False,
    delete_branch: bool = False,
    force_delete_branch: bool = False,
) -> None:
    room_id = service.resolve_room_id(channel_id)
    service.delete(
        room_id,
        channel_id,
        close_session=close_session,
        remove_worktree=remove_worktree,
        delete_branch=delete_branch,
        force_delete_branch=force_delete_branch,
        driver=driver,
    )


@router.post("/channel/{channel_id}/archive")
def archive_channel(
    channel_id: ChannelId,
    service: ChannelArchiveServiceDependency,
    driver: SessionDriverDependency,
    request: ArchiveChannel | None = None,
) -> Channel:
    room_id = service.resolve_room_id(channel_id)
    return service.archive(
        room_id,
        channel_id,
        name=request.name if request else None,
        close_session=request.close_session if request else True,
        driver=driver,
    )


@router.post("/channel/{channel_id}/unarchive")
def unarchive_channel(
    channel_id: ChannelId,
    service: ChannelServiceDependency,
    request: UnarchiveChannel | None = None,
) -> Channel:
    room_id = service.resolve_room_id(channel_id)
    return service.unarchive(
        room_id,
        channel_id,
        name=request.name if request else None,
    )


@router.get("/channel/{channel_id}/snapshot")
def get_channel_snapshot(
    channel_id: ChannelId,
    room_id: RequestRoomIdDependency,
    queries: ChannelQueriesDependency,
    rooms: RoomQueriesDependency,
    output: MessageOutputDependency,
    member_id: Annotated[str | None, Query()] = None,
    keyword: Annotated[NulFreeText | None, Query(max_length=200)] = None,
    before_seq: Annotated[int | None, Query(ge=1)] = None,
    after_seq: Annotated[int | None, Query(ge=1)] = None,
    around_seq: Annotated[int | None, Query(ge=1)] = None,
    limit: Annotated[int, Query(ge=1, le=200)] = 50,
) -> ChannelSnapshot:
    channel = queries.channel(room_id, channel_id)
    snapshot = rooms.snapshot(
        room_id,
        member_id=member_id,
        keyword=keyword,
        before_seq=before_seq,
        after_seq=after_seq,
        around_seq=around_seq,
        limit=limit,
    )
    return output.page(
        room_id,
        ChannelSnapshot(
            **snapshot.model_dump(),
            channel_id=channel.id,
            working_path=channel.working_path,
            status=channel.status,
            archived_at=channel.archived_at,
        ),
    )


@router.get("/channel/{channel_id}/metadata")
def get_channel_metadata(
    room_id: RequestRoomIdDependency, queries: RoomQueriesDependency
) -> RoomMetadata:
    return queries.metadata(room_id)


@router.get("/channel/{channel_id}/activity")
def get_channel_activity(
    room_id: RequestRoomIdDependency, queries: RoomQueriesDependency
) -> RoomActivity:
    return queries.activity(room_id)


@router.get("/channel/{channel_id}/event")
def get_channel_events(
    room_id: RequestRoomIdDependency,
    queries: RoomQueriesDependency,
    after_event_id: Annotated[int, Query(ge=0)] = 0,
    limit: Annotated[int, Query(ge=1, le=200)] = 200,
) -> RoomEventPage:
    return queries.events(room_id, after_event_id, limit)


@router.post("/channel/{channel_id}/clear")
def clear_channel(
    room_id: IndependentRoomIdDependency,
    service: RoomClearServiceDependency,
    driver: SessionDriverDependency,
) -> ClearedRoom:
    return service.clear_room(room_id, driver)
