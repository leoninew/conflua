from conflua.domain.identifiers import new_tsid
from conflua.domain.rooms.models import Member, Room, RoomState


def fixed_user() -> Member:
    return Member(
        id=new_tsid(),
        name="你",
        session_id=None,
        kind="human",
        initials="你",
        presence="available",
        activity="",
        activity_source="user",
    )


def new_room_state(
    room: Room,
    *,
    channel_id: str,
    working_path: str,
) -> RoomState:
    return RoomState(
        room=room,
        channel_id=channel_id,
        working_path=working_path,
        members=[fixed_user()],
    )
