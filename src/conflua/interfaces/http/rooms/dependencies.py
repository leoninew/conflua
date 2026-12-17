from typing import Annotated

from fastapi import Depends
from starlette.requests import HTTPConnection

from conflua.application.delivery.ports import QueueDriver
from conflua.application.images.service import ImageService
from conflua.application.messages.service import MessageService
from conflua.application.rooms.ports import RepositoryKeyResolver, RoomQueries
from conflua.application.rooms.queries import RoomReader
from conflua.application.rooms.service import RoomService
from conflua.interfaces.http.dependencies import LimitsConfigDependency, get_http_dependencies
from conflua.interfaces.http.persistence import (
    ChannelIdDependency,
    IndependentScopeDependency,
    OperationGuardDependency,
    RequestManagementScopeDependency,
    RequestScopeDependency,
)


def get_repository_resolver(connection: HTTPConnection) -> RepositoryKeyResolver | None:
    dependencies = getattr(connection.app.state, "http_dependencies", None)
    return getattr(dependencies, "repository_resolver", None)


RepositoryResolverDependency = Annotated[
    RepositoryKeyResolver | None, Depends(get_repository_resolver)
]


def get_room_service(
    scope: RequestScopeDependency,
    guard: OperationGuardDependency,
    channel_id: ChannelIdDependency,
    repository_resolver: RepositoryResolverDependency = None,
) -> RoomService:
    return RoomService(scope, guard, channel_id=channel_id, repository_resolver=repository_resolver)


RoomServiceDependency = Annotated[RoomService, Depends(get_room_service)]


def get_room_delete_service(
    scope: IndependentScopeDependency,
    guard: OperationGuardDependency,
) -> RoomService:
    return RoomService(scope, guard)


RoomDeleteServiceDependency = Annotated[RoomService, Depends(get_room_delete_service)]


def get_room_clear_service(
    scope: IndependentScopeDependency,
    guard: OperationGuardDependency,
    channel_id: ChannelIdDependency,
    repository_resolver: RepositoryResolverDependency = None,
) -> RoomService:
    return RoomService(scope, guard, channel_id=channel_id, repository_resolver=repository_resolver)


RoomClearServiceDependency = Annotated[RoomService, Depends(get_room_clear_service)]


def get_message_service(
    scope: RequestScopeDependency,
    channel_id: ChannelIdDependency,
    limits: LimitsConfigDependency,
) -> MessageService:
    return MessageService(
        scope, channel_id=channel_id, max_content_length=limits.message_max_length
    )


MessageServiceDependency = Annotated[MessageService, Depends(get_message_service)]


def get_queue_clear_service(
    scope: IndependentScopeDependency, channel_id: ChannelIdDependency
) -> MessageService:
    return MessageService(scope, channel_id=channel_id)


QueueClearServiceDependency = Annotated[MessageService, Depends(get_queue_clear_service)]


def get_queue_driver(connection: HTTPConnection) -> QueueDriver:
    return get_http_dependencies(connection).queue_driver


QueueDriverDependency = Annotated[QueueDriver, Depends(get_queue_driver)]


def get_room_queries(
    scope: RequestScopeDependency,
    channel_id: ChannelIdDependency,
    repository_resolver: RepositoryResolverDependency = None,
) -> RoomQueries:
    return RoomReader(scope, channel_id=channel_id, repository_resolver=repository_resolver)


RoomQueriesDependency = Annotated[RoomQueries, Depends(get_room_queries)]


def get_management_room_queries(
    scope: RequestManagementScopeDependency,
    channel_id: ChannelIdDependency,
    repository_resolver: RepositoryResolverDependency = None,
) -> RoomQueries:
    return RoomReader(scope, channel_id=channel_id, repository_resolver=repository_resolver)


ManagementRoomQueriesDependency = Annotated[RoomQueries, Depends(get_management_room_queries)]


def get_event_queries(
    scope: IndependentScopeDependency,
    channel_id: ChannelIdDependency,
    repository_resolver: RepositoryResolverDependency = None,
) -> RoomQueries:
    return RoomReader(scope, channel_id=channel_id, repository_resolver=repository_resolver)


EventQueriesDependency = Annotated[RoomQueries, Depends(get_event_queries)]


def get_image_service(connection: HTTPConnection, queries: RoomQueriesDependency) -> ImageService:
    images = get_http_dependencies(connection).image_store
    if images is None:
        raise RuntimeError("Image storage is not configured")
    channel_id = connection.path_params["channel_id"]
    return ImageService(queries, images.for_channel(channel_id), channel_id)


ImageServiceDependency = Annotated[ImageService, Depends(get_image_service)]
