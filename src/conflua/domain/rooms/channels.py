from collections.abc import Sequence
from datetime import datetime

from conflua.domain.rooms.errors import RoomConflictError
from conflua.domain.rooms.models import Channel, Room


def validate_channel_editable(channel: Channel) -> None:
    if channel.status == "archived":
        raise RoomConflictError("频道已归档", code="channel_unavailable")
    if channel.is_default:
        raise RoomConflictError("默认频道不能编辑", code="default_channel_read_only")


def require_active_channel(channel: Channel) -> None:
    if channel.status == "archived":
        raise RoomConflictError("频道已归档，当前为只读", code="channel_archived")


def rename_channel(channel: Channel, name: str, description: str) -> Channel:
    validate_channel_editable(channel)
    updated = channel.model_copy(deep=True)
    updated.name = name
    updated.description = description
    return updated


def archive_channel(
    channel: Channel,
    *,
    name: str | None = None,
    at: datetime,
    existing_names: Sequence[str] = (),
) -> Channel:
    if channel.is_default:
        raise RoomConflictError("默认频道不能归档", code="default_channel_archive_forbidden")
    if channel.status == "archived":
        if name is not None and name != channel.name:
            raise RoomConflictError("频道已归档", code="channel_unavailable")
        return channel.model_copy(deep=True)
    updated = channel.model_copy(deep=True)
    if name is not None and name != channel.name:
        if name in existing_names:
            raise RoomConflictError("频道名称已存在", code="channel_name_conflict")
        updated.name = name
    updated.status = "archived"
    updated.archived_at = at
    return updated


def unarchive_channel(
    channel: Channel,
    *,
    name: str | None = None,
    existing_names: Sequence[str] = (),
) -> Channel:
    if channel.status == "active":
        if name is not None and name != channel.name:
            raise RoomConflictError("频道已恢复", code="channel_unavailable")
        return channel.model_copy(deep=True)
    target_name = name if name is not None else channel.name
    if target_name in existing_names:
        raise RoomConflictError("频道名称已存在", code="channel_name_conflict")
    updated = channel.model_copy(deep=True)
    updated.name = target_name
    updated.status = "active"
    updated.archived_at = None
    return updated


def validate_channel_deletable(channel: Channel) -> None:
    if channel.is_default:
        raise RoomConflictError("默认频道不能单独删除", code="default_channel_required")


def ensure_channel_name_available(name: str, existing_names: Sequence[str]) -> None:
    if name in existing_names:
        raise RoomConflictError("频道名称已存在", code="channel_name_conflict")


def new_channel(
    room: Room,
    *,
    channel_id: str,
    name: str,
    description: str,
    working_path: str,
    use_worktree: bool,
    branch: str | None,
    base_commit: str | None,
    created_at: datetime,
    base_branch: str | None = None,
) -> Channel:
    return Channel(
        id=channel_id,
        room_id=room.id,
        name=name,
        description=description,
        working_path=working_path,
        is_default=False,
        workspace_kind="worktree" if use_worktree else "existing",
        branch=branch,
        base_branch=base_branch,
        base_commit=base_commit,
        created_at=created_at,
    )
