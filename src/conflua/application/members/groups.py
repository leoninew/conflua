from datetime import UTC, datetime

from conflua.application.dto.groups import CreateMemberGroup, UpdateMemberGroup
from conflua.application.persistence import Repositories, resolve_channel
from conflua.application.transactions import OperationGuard, RepositoryScope
from conflua.domain.identifiers import new_tsid
from conflua.domain.rooms.groups import (
    require_member_group,
    validate_group_empty,
    validate_group_name,
    validate_group_parent,
)
from conflua.domain.rooms.models import MemberGroup


def active_member_groups(
    repos: Repositories, room_id: str, channel_id: str
) -> dict[str, MemberGroup]:
    return {
        group.id: group
        for group in repos.groups.list_groups(room_id, channel_id, include_deleted=False)
    }


def validate_member_group(
    repos: Repositories, room_id: str, channel_id: str, group_id: str | None
) -> None:
    if group_id is not None:
        validate_group_parent(active_member_groups(repos, room_id, channel_id), group_id)


class MemberGroupService:
    def __init__(
        self,
        scope: RepositoryScope[Repositories],
        guard: OperationGuard,
        *,
        channel_id: str | None = None,
    ) -> None:
        self.scope = scope
        self.guard = guard
        self.channel_id = channel_id

    def create(self, room_id: str, request: CreateMemberGroup) -> MemberGroup:
        with self.guard.room(room_id), self.scope.write() as repos:
            room, channel = resolve_channel(repos, room_id, self.channel_id)
            groups = active_member_groups(repos, room.id, channel.id)
            validate_group_parent(groups, request.parent_group_id)
            group = MemberGroup(
                id=new_tsid(),
                room_id=room.id,
                channel_id=channel.id,
                name=request.name,
                parent_group_id=request.parent_group_id,
            )
            validate_group_name(groups.values(), group)
            repos.groups.save_group(group)
            repos.events.append(room.id, channel.id, "room", room.id)
            return group

    def update(self, room_id: str, group_id: str, request: UpdateMemberGroup) -> MemberGroup:
        with self.guard.room(room_id), self.scope.write() as repos:
            room, channel = resolve_channel(repos, room_id, self.channel_id)
            groups = active_member_groups(repos, room.id, channel.id)
            original = require_member_group(groups, group_id)
            group = original.model_copy(update=request.model_dump(exclude_unset=True))
            validate_group_parent(groups, group.parent_group_id, moving_id=group.id)
            validate_group_name(groups.values(), group)
            if group != original:
                repos.groups.save_group(group)
                repos.events.append(room.id, channel.id, "room", room.id)
            return group

    def delete(self, room_id: str, group_id: str) -> None:
        with self.guard.room(room_id), self.scope.write() as repos:
            room, channel = resolve_channel(repos, room_id, self.channel_id)
            groups = active_member_groups(repos, room.id, channel.id)
            group = require_member_group(groups, group_id)
            members = repos.members.list_members(room.id, channel.id)
            validate_group_empty(groups.values(), members, group.id)
            group.deleted_at = datetime.now(UTC)
            repos.groups.save_group(group)
            repos.events.append(room.id, channel.id, "room", room.id)
