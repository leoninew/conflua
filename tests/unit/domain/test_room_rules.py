from datetime import UTC, datetime
from uuid import UUID

import pytest

from conflua.domain.identifiers import is_tsid
from conflua.domain.rooms.errors import RoomConflictError, RoomInputError
from conflua.domain.rooms.models import (
    McpServerReference,
    Member,
    Message,
    Room,
    RoomState,
    SkillReference,
)
from conflua.domain.rooms.rules import (
    build_message,
    normalize_workspace_identity,
    normalize_workspace_path,
    validate_publication_replay,
    validate_sender_targets,
)


def room_state() -> RoomState:
    return RoomState(
        room=Room(
            id="room",
            name="Room",
            workspace_path="d:/project",
            raw_workspace_path="d:/project",
            description="",
        ),
        channel_id="channel-default",
        working_path="d:/project",
        members=[
            Member(
                id="sender",
                session_id="one",
                name="Sender",
                initials="S",
                presence="available",
                activity="",
            ),
            Member(
                id="target",
                session_id="two",
                name="Target",
                initials="T",
                presence="available",
                activity="",
            ),
            Member(
                id="user",
                kind="human",
                session_id=None,
                name="用户",
                initials="用户",
                presence="available",
                activity="",
            ),
        ],
    )


@pytest.mark.parametrize(
    ("mentions", "recipients"),
    [
        (["target", "sender"], ["target"]),
        (["user"], ["user"]),
        (["target", "user"], ["target", "user"]),
    ],
)
def test_routing_freezes_distinct_recipients_and_only_agents_have_deliveries(
    mentions: list[str], recipients: list[str]
) -> None:
    message = build_message(
        room_state(),
        content="Message",
        mentioned_member_ids=mentions,
        sender_id="sender",
        sender_name="Sender",
        created_at=datetime.now(UTC),
        seq=1,
    )
    assert message.recipient_ids == recipients
    assert is_tsid(message.id) and message.seq == 1
    assert all(
        is_tsid(item.id) and UUID(item.client_message_id).version == 4
        for item in message.deliveries
    )
    assert [item.target_member_id for item in message.deliveries] == [
        member_id for member_id in recipients if member_id != "user"
    ]


@pytest.mark.parametrize(
    "mentions",
    [["sender", "missing"], ["target", "missing"]],
)
def test_invalid_target_rejects_the_whole_routing(mentions: list[str]) -> None:
    with pytest.raises(RoomInputError, match="不存在"):
        build_message(
            room_state(),
            content="Message",
            mentioned_member_ids=mentions,
            sender_id="sender",
            sender_name="Sender",
            created_at=datetime.now(UTC),
            seq=1,
        )


@pytest.mark.parametrize(
    "mentions",
    [[], ["sender"]],
)
def test_publication_with_no_other_recipient_is_rejected(mentions: list[str]) -> None:
    state = room_state()
    state.members = [member for member in state.members if member.id == "sender"]

    with pytest.raises(RoomInputError, match="排除发布成员后没有实际接收人"):
        build_message(
            state,
            seq=1,
            content="只有自己接收",
            mentioned_member_ids=mentions,
            sender_id="sender",
            sender_name="Sender",
            created_at=datetime.now(UTC),
        )


@pytest.mark.parametrize(
    ("path", "expected"),
    [("D:\\PROJECT\\", "d:/project"), ("/Work/project/", "/Work/project")],
)
def test_workspace_paths_follow_platform_identity(path: str, expected: str) -> None:
    assert normalize_workspace_identity(path) == expected


@pytest.mark.parametrize(
    ("path", "stored", "identity"),
    [
        ("D:\\Project\\", "D:/Project", "d:/project"),
        ("D:/Project/child/..", "D:/Project", "d:/project"),
        ("/Work/Project/", "/Work/Project", "/Work/Project"),
    ],
)
def test_path_storage_preserves_case_and_comparison_normalizes(
    path: str, stored: str, identity: str
) -> None:
    assert normalize_workspace_path(path) == stored
    assert normalize_workspace_identity(path) == identity


def test_drive_relative_path_is_not_an_absolute_project() -> None:
    with pytest.raises(RoomInputError, match="绝对路径"):
        normalize_workspace_path("D:project\\")


def test_user_publisher_cannot_address_itself() -> None:
    user = next(member for member in room_state().members if member.kind == "human")
    with pytest.raises(RoomInputError, match="不能将消息发送给自己"):
        validate_sender_targets(user, ["user"])


def test_body_mentions_do_not_route() -> None:
    state = room_state()
    with pytest.raises(RoomInputError, match="没有可用的接收成员"):
        build_message(
            state,
            content="同步进展 @target",
            mentioned_member_ids=[],
            sender_id="user",
            sender_name="用户",
            created_at=datetime.now(UTC),
            seq=1,
        )
    message = build_message(
        state,
        content="同步进展",
        mentioned_member_ids=["target"],
        sender_id="user",
        sender_name="用户",
        created_at=datetime.now(UTC),
        seq=1,
    )
    assert message.recipient_ids == ["target"]


@pytest.fixture
def publication() -> Message:
    first = SkillReference(id="skill-example", name="Example skill")
    return build_message(
        room_state(),
        content="Message",
        mentioned_member_ids=["target"],
        sender_id="sender",
        sender_name="Sender",
        created_at=datetime.now(UTC),
        seq=1,
        capabilities=[first, McpServerReference(id="server", name="MCP"), first],
    )


def test_capabilities_are_frozen_and_deduplicated_by_typed_identity(publication: Message) -> None:
    assert publication.capabilities == (
        SkillReference(id="skill-example", name="Example skill"),
        McpServerReference(id="server", name="MCP"),
    )
    validate_publication_replay(
        publication,
        content=publication.content,
        mentions=publication.mentioned_member_ids,
        reply_to_message_id=None,
        capabilities=[
            capability.model_copy(update={"name": "Updated name"})
            for capability in reversed(publication.capabilities)
        ],
    )


@pytest.mark.parametrize(
    "changes",
    [
        {"content": "Different"},
        {"mentioned_member_ids": ["user"]},
        {"reply_to_message_id": "another"},
        {"capabilities": []},
        {
            "capabilities": [
                McpServerReference(id="skill-example", name="Same ID, different type"),
                McpServerReference(id="server", name="MCP"),
            ]
        },
    ],
)
def test_publication_replay_rejects_changed_facts(
    publication: Message, changes: dict[str, object]
) -> None:
    proposed = publication.model_copy(update=changes)
    with pytest.raises(RoomConflictError, match="发布编号已用于另一条消息"):
        validate_publication_replay(
            publication,
            content=proposed.content,
            mentions=proposed.mentioned_member_ids,
            reply_to_message_id=proposed.reply_to_message_id,
            capabilities=proposed.capabilities,
        )
