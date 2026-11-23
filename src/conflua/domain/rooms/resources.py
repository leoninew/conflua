from collections.abc import Sequence
from datetime import datetime

from conflua.domain.identifiers import new_tsid
from conflua.domain.rooms.errors import RoomConflictError, RoomNotFoundError
from conflua.domain.rooms.models import Member, Room, RoomState, Topic, TopicTemplate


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
        topic_ids=[],
    )


def new_room_state(
    room: Room,
    created_at: datetime,
    *,
    channel_id: str,
    working_path: str,
    topic_templates: Sequence[TopicTemplate] = (),
) -> RoomState:
    return RoomState(
        room=room,
        channel_id=channel_id,
        working_path=working_path,
        members=[fixed_user()],
        topics=[
            Topic(
                id=new_tsid(),
                name=template.name,
                description=template.description,
                created_at=created_at,
            )
            for template in topic_templates
            if template.is_active
        ],
    )


def require_topic(state: RoomState, topic_id: str) -> Topic:
    for topic in state.topics:
        if topic.id == topic_id and not topic.deleted_at:
            return topic
    raise RoomNotFoundError("话题不存在", code="topic_not_found")


def validate_topic_name(state: RoomState, name: str, topic_id: str | None = None) -> None:
    if any(
        topic.id != topic_id and not topic.deleted_at and topic.name == name
        for topic in state.topics
    ):
        raise RoomConflictError("聊天室中已有同名话题", code="topic_name_conflict")


def retire_topic(state: RoomState, topic_id: str, deleted_at: datetime) -> Topic:
    topic = require_topic(state, topic_id)
    topic.deleted_at = deleted_at
    for member in state.members:
        member.topic_ids = [candidate for candidate in member.topic_ids if candidate != topic_id]
    return topic
