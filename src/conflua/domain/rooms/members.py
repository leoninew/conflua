from collections.abc import Sequence
from datetime import datetime, timedelta

from conflua.domain.rooms.errors import RoomConflictError, RoomInputError, RoomNotFoundError
from conflua.domain.rooms.models import Member, RoomState, Session
from conflua.domain.rooms.rules import same_session_id, validate_member

OBSERVATION_CHECKPOINT = timedelta(seconds=30)


def observation_cutoff(
    observed_at: datetime, *, checkpoint: timedelta = OBSERVATION_CHECKPOINT
) -> datetime:
    return observed_at - checkpoint


def active_members(members: Sequence[Member]) -> list[Member]:
    return [member for member in members if member.deleted_at is None]


def active_member(members: Sequence[Member], member_id: str) -> Member:
    for member in members:
        if member.id == member_id and member.deleted_at is None:
            return member
    raise RoomNotFoundError("聊天室成员不存在", code="member_not_found")


def human_member(members: Sequence[Member]) -> Member:
    for member in members:
        if member.kind == "human" and member.deleted_at is None:
            return member
    raise RoomNotFoundError("聊天室成员不存在", code="member_not_found")


def publisher_member(members: Sequence[Member], member_id: str | None) -> Member:
    return human_member(members) if member_id is None else active_member(members, member_id)


def session_member(members: Sequence[Member], session_id: str) -> Member:
    for member in members:
        if member.deleted_at is None and member.session_id == session_id:
            return member
    raise RoomNotFoundError("该 Codex 会话尚未加入此频道", code="session_not_joined")


def active_session_bindings(members: Sequence[Member]) -> dict[str, str]:
    return {
        member.id: member.session_id
        for member in members
        if member.deleted_at is None and member.kind == "agent" and member.session_id is not None
    }


def joined_session_members(members: Sequence[Member]) -> dict[str, str]:
    return {
        member.session_id: member.id
        for member in members
        if member.deleted_at is None and member.kind == "agent" and member.session_id is not None
    }


def editable_member(state: RoomState, member_id: str, *, deleting: bool = False) -> Member:
    for member in state.members:
        if member.id == member_id and not member.deleted_at:
            if member.kind == "human":
                raise RoomInputError(
                    "不能删除固定用户成员" if deleting else "不能编辑固定用户成员",
                    code="human_member_delete_forbidden"
                    if deleting
                    else "human_member_edit_forbidden",
                )
            return member
    raise RoomNotFoundError("成员不存在", code="member_not_found")


def validate_member_bindable(state: RoomState, member_id: str) -> Member:
    try:
        member = active_member(state.members, member_id)
    except RoomNotFoundError:
        raise
    if member.kind == "human":
        raise RoomConflictError("不能给固定用户成员绑定会话", code="human_member_bind_forbidden")
    if member.session_id is not None:
        raise RoomConflictError("该成员已绑定会话，请先解绑", code="member_session_conflict")
    return member


def bind_member_session(
    state: RoomState,
    member_id: str,
    session: Session,
    *,
    activity: str,
    observed_at: datetime,
) -> Member:
    target = validate_member_bindable(state, member_id)
    if any(
        same_session_id(item.session_id, session.id) and item.deleted_at is None
        for item in state.members
    ):
        raise RoomConflictError("该会话已加入本频道", code="member_session_conflict")
    target.session_id = session.id
    target.presence = session.presence
    target.activity = activity
    target.activity_source = session.runtime
    target.observed_at = observed_at
    state.sessions = [item for item in state.sessions if item.id != session.id]
    state.sessions.append(session)
    return target


def unbind_member_session(state: RoomState, member_id: str, *, at: datetime) -> Member:
    target = active_member(state.members, member_id)
    if target.kind == "human":
        raise RoomConflictError("不能解绑固定用户成员", code="human_member_unbind_forbidden")
    if target.session_id is None:
        raise RoomConflictError("该成员当前未绑定会话", code="member_not_bound")
    target.session_id = None
    target.presence = "unknown"
    target.activity = "未绑定 Codex 会话"
    target.activity_source = "member"
    target.observed_at = at
    return target


def rename_member(state: RoomState, member_id: str, name: str) -> Member:
    member = editable_member(state, member_id)
    validate_member(state, name, member_id)
    member.name = name
    member.initials = name[:2].upper()
    return member


def retire_member(state: RoomState, member_id: str, deleted_at: datetime) -> Member:
    member = editable_member(state, member_id, deleting=True)
    member.deleted_at = deleted_at
    return member
