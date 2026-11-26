from collections.abc import Collection, Mapping, Sequence
from datetime import datetime
from ntpath import normcase as windows_normcase
from ntpath import normpath as windows_normpath
from pathlib import PurePosixPath, PureWindowsPath
from posixpath import normpath as posix_normpath
from uuid import UUID, uuid4

from conflua.domain.identifiers import new_tsid
from conflua.domain.rooms.errors import RoomConflictError, RoomInputError
from conflua.domain.rooms.groups import (
    expand_group_subtrees,
    require_member_group,
    validate_member_tree,
)
from conflua.domain.rooms.inline_skills import inline_skills, without_inline_skills
from conflua.domain.rooms.models import (
    CapabilityReference,
    Delivery,
    Member,
    MemberGroup,
    Message,
    MessageGroupMention,
    RoomState,
)


def normalize_workspace_path(value: str) -> str:
    value = value.strip()
    windows_path = PureWindowsPath(value)
    if windows_path.drive:
        if not windows_path.is_absolute():
            raise RoomInputError("请输入工作目录的绝对路径", code="workspace_path_not_absolute")
        return PureWindowsPath(windows_normpath(value)).as_posix()
    posix_path = PurePosixPath(value)
    if not posix_path.is_absolute():
        raise RoomInputError("请输入工作目录的绝对路径", code="workspace_path_not_absolute")
    return posix_normpath(value)


def normalize_workspace_identity(value: str) -> str:
    path = normalize_workspace_path(value)
    if PureWindowsPath(path).drive:
        return PureWindowsPath(windows_normcase(path)).as_posix()
    return path


def workspace_in_use(workspace_path: str, existing_paths: Sequence[str]) -> bool:
    identity = normalize_workspace_identity(workspace_path)
    return any(normalize_workspace_identity(path) == identity for path in existing_paths)


def ensure_workspace_available(
    workspace_path: str,
    existing_paths: Sequence[str],
    *,
    message: str = "该路径已有聊天室，请直接打开",
    code: str = "workspace_room_exists",
) -> None:
    if workspace_in_use(workspace_path, existing_paths):
        raise RoomConflictError(message, code=code)


def is_message_visible(message: Message, member_id: str) -> bool:
    return message.sender_id == member_id or member_id in message.recipient_ids


def validate_member(state: RoomState, name: str, member_id: str | None = None) -> None:
    if any(
        not member.deleted_at and member.name == name and member.id != member_id
        for member in state.members
    ):
        raise RoomConflictError("聊天室中已有同名成员", code="member_name_conflict")


def resolve_recipient_ids(
    state: RoomState,
    mentioned_member_ids: list[str],
    *,
    sender_id: str,
    expanded_group_ids: Collection[str] = (),
) -> list[str]:
    mentions = set(mentioned_member_ids)
    if not mentions <= {member.id for member in state.members if not member.deleted_at}:
        raise RoomInputError("@ 成员不存在", code="message_member_not_found")
    recipients = [
        member.id
        for member in state.members
        if not member.deleted_at
        and member.id != sender_id
        and (
            member.id in mentions
            or (member.group_id is not None and member.group_id in expanded_group_ids)
        )
        and (member.kind == "human" or member.session_id is not None)
    ]
    if not recipients:
        if not any(member.id == sender_id and member.kind == "human" for member in state.members):
            raise RoomInputError(
                "排除发布成员后没有实际接收人，请 @ 其他成员",
                code="no_other_recipients",
            )
        raise RoomInputError("没有可用的接收成员", code="no_recipients")
    return recipients


def validate_sender_targets(sender: Member, mentioned_member_ids: list[str]) -> None:
    if sender.kind == "human" and sender.id in mentioned_member_ids:
        raise RoomInputError("不能将消息发送给自己", code="self_recipient_forbidden")


def canonical_session_id(value: str) -> str:
    try:
        canonical = str(UUID(value))
    except (ValueError, AttributeError) as exc:
        raise RoomInputError("会话 ID 必须为规范 UUID", code="session_id_invalid") from exc
    if value != canonical:
        raise RoomInputError("会话 ID 必须为规范 UUID", code="session_id_invalid")
    return canonical


def same_session_id(value: str | None, canonical: str) -> bool:
    if value is None:
        return False
    try:
        return str(UUID(value)) == canonical
    except ValueError:
        return value == canonical


def validate_message_content(content: str, skill_ids: set[str]) -> None:
    inline = inline_skills(content)
    if any(reference.id not in skill_ids for reference in inline):
        raise ValueError("Inline skill requires a matching capability reference")
    if not without_inline_skills(content).strip() and not inline:
        raise ValueError("Message content cannot be blank")


def validate_publication_replay(
    existing: Message,
    *,
    content: str,
    mentions: list[str],
    reply_to_message_id: str | None,
    capabilities: Sequence[CapabilityReference] = (),
    group_ids: Sequence[str] = (),
) -> None:
    if (
        existing.content != content
        or set(existing.mentioned_member_ids) != set(mentions)
        or set(existing.mentioned_group_ids) != set(group_ids)
        or existing.reply_to_message_id != reply_to_message_id
        or {(item.type, item.id) for item in existing.capabilities}
        != {(item.type, item.id) for item in capabilities}
    ):
        raise RoomConflictError("发布编号已用于另一条消息", code="publication_id_conflict")


def build_message(
    state: RoomState,
    *,
    content: str,
    mentioned_member_ids: list[str],
    sender_id: str,
    sender_name: str,
    created_at: datetime,
    seq: int,
    reply_to_message_id: str | None = None,
    publication_id: str | None = None,
    capabilities: Sequence[CapabilityReference] = (),
    mentioned_group_ids: Sequence[str] = (),
    groups: Mapping[str, MemberGroup] | None = None,
) -> Message:
    group_mentions: list[MessageGroupMention] = []
    expanded: set[str] = set()
    if mentioned_group_ids:
        active_groups = groups or {}
        for group_id in dict.fromkeys(mentioned_group_ids):
            group = require_member_group(active_groups, group_id)
            group_mentions.append(MessageGroupMention(group_id=group.id, name=group.name))
        validate_member_tree(
            active_groups, (member for member in state.members if member.deleted_at is None)
        )
        expanded = expand_group_subtrees(active_groups, mentioned_group_ids)
    recipient_ids = resolve_recipient_ids(
        state, mentioned_member_ids, sender_id=sender_id, expanded_group_ids=expanded
    )
    recipient_set = set(recipient_ids)
    references: dict[tuple[str, str], CapabilityReference] = {}
    for capability in capabilities:
        references.setdefault((capability.type, capability.id), capability)
    return Message(
        id=new_tsid(),
        publication_id=publication_id,
        seq=seq,
        sender_id=sender_id,
        sender_name=sender_name,
        content=content,
        capabilities=tuple(references.values()),
        mentioned_member_ids=mentioned_member_ids,
        mentioned_group_ids=[mention.group_id for mention in group_mentions],
        group_mentions=group_mentions,
        recipient_ids=recipient_ids,
        reply_to_message_id=reply_to_message_id,
        created_at=created_at,
        deliveries=[
            Delivery(
                id=new_tsid(),
                target_member_id=member.id,
                target_session_id=member.session_id,
                client_message_id=str(uuid4()),
                status="pending",
                updated_at=created_at,
            )
            for member in state.members
            if member.id in recipient_set
            and member.kind == "agent"
            and member.session_id is not None
        ],
    )
