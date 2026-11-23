from datetime import UTC, datetime

import pytest
from pydantic import ValidationError

from conflua.domain.identifiers import is_tsid
from conflua.domain.rooms.errors import RoomConflictError, RoomInputError
from conflua.domain.rooms.members import rename_member, retire_member
from conflua.domain.rooms.models import Member, Room, RoomState, Topic, TopicTemplate
from conflua.domain.rooms.resources import (
    new_room_state,
    retire_topic,
    validate_topic_name,
)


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
        datetime.now(UTC),
        channel_id="channel-default",
        working_path="d:/project",
    )


def test_initial_resources_are_a_business_value_with_a_fixed_human(state: RoomState) -> None:
    assert state.topics == []
    assert len(state.members) == 1
    assert is_tsid(state.members[0].id)
    assert state.members[0].kind == "human"
    assert state.members[0].session_id is None


def test_only_active_topic_templates_create_independent_topics(state: RoomState) -> None:
    now = datetime.now(UTC)
    template = TopicTemplate(id="template", name="Planning", description="Plan the next change")
    disabled = TopicTemplate(id="disabled", name="Triage", description="", is_active=False)
    initialized = new_room_state(
        state.room,
        now,
        channel_id=state.channel_id,
        working_path=state.working_path,
        topic_templates=[template, disabled],
    )
    (topic,) = initialized.topics
    assert topic.name == template.name and topic.description == template.description
    assert topic.created_at == now and is_tsid(topic.id) and topic.id != template.id


def test_retiring_a_topic_removes_subscriptions_and_allows_reusing_its_name(
    state: RoomState,
) -> None:
    topic = Topic(id="topic", name="Planning", description="")
    state.topics.append(topic)
    state.members[0].topic_ids = [topic.id]
    with pytest.raises(RoomConflictError):
        validate_topic_name(state, topic.name)
    validate_topic_name(state, topic.name, topic.id)
    now = datetime.now(UTC)
    retired = retire_topic(state, topic.id, now)
    assert retired.deleted_at == now
    assert all(topic.id not in member.topic_ids for member in state.members)
    validate_topic_name(state, topic.name)


def test_fixed_user_cannot_be_bound_renamed_or_retired(state: RoomState) -> None:
    user = next(member for member in state.members if member.kind == "human")
    with pytest.raises(ValidationError, match="Human members cannot bind"):
        Member.model_validate({**user.model_dump(), "session_id": "session"})
    with pytest.raises(RoomInputError):
        rename_member(state, user.id, "Changed", [])
    with pytest.raises(RoomInputError):
        retire_member(state, user.id, datetime.now(UTC))
