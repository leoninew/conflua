from fastapi import APIRouter

from conflua.application.dto.rooms import CreateRoom, UpdateRoom
from conflua.domain.rooms.models import Room
from conflua.interfaces.http.members.dependencies import SessionDriverDependency
from conflua.interfaces.http.rooms.dependencies import (
    RoomDeleteServiceDependency,
    RoomQueriesDependency,
    RoomServiceDependency,
)

router = APIRouter(prefix="/room", tags=["room"])


@router.get("")
def list_rooms(queries: RoomQueriesDependency) -> list[Room]:
    return queries.rooms()


@router.post("", status_code=201)
def create_room(request: CreateRoom, service: RoomServiceDependency) -> Room:
    return service.create_room(request)


@router.patch("/{room_id}")
def update_room(room_id: str, request: UpdateRoom, service: RoomServiceDependency) -> Room:
    return service.update_room(room_id, request)


@router.delete("/{room_id}", status_code=204)
def delete_room(
    room_id: str,
    service: RoomDeleteServiceDependency,
    driver: SessionDriverDependency,
    close_session: bool = True,
) -> None:
    service.delete_room(room_id, close_session=close_session, driver=driver)
