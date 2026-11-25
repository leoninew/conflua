from datetime import UTC, datetime

import pytest
from pydantic import ValidationError

from conflua.domain.identifiers import is_tsid
from conflua.domain.rooms.errors import RoomInputError
from conflua.domain.rooms.members import rename_member, retire_member
from conflua.domain.rooms.models import Member, Room, RoomState
from conflua.domain.rooms.resources import new_room_state


@pytest.fixture
def state() -> RoomState:
    return new_room_state(
        Room(
            id="room",
            name="Room",
            workspace_path="d:/project",
            raw_workspace_path="d:/project",
            description="",
        ),
        channel_id="channel-default",
        working_path="d:/project",
    )


def test_initial_resources_are_a_business_value_with_a_fixed_human(state: RoomState) -> None:
    assert len(state.members) == 1
    assert is_tsid(state.members[0].id)
    assert state.members[0].kind == "human"
    assert state.members[0].session_id is None


def test_fixed_user_cannot_be_bound_renamed_or_retired(state: RoomState) -> None:
    user = next(member for member in state.members if member.kind == "human")
    with pytest.raises(ValidationError, match="Human members cannot bind"):
        Member.model_validate({**user.model_dump(), "session_id": "session"})
    with pytest.raises(RoomInputError):
        rename_member(state, user.id, "Changed")
    with pytest.raises(RoomInputError):
        retire_member(state, user.id, datetime.now(UTC))
