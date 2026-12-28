from copy import deepcopy
from datetime import UTC, datetime

from conflua.application.dto.groups import CreateMemberGroup, UpdateMemberGroup
from conflua.application.persistence import (
    Repositories,
    load_room_state,
    lock_room_session_channels,
    resolve_active_channel,
    save_room_state,
)
from conflua.application.transactions import OperationGuard, RepositoryScope
from conflua.domain.identifiers import new_tsid
from conflua.domain.rooms.errors import RoomConflictError
from conflua.domain.rooms.groups import (
    require_member_group,
    validate_group_name,
    validate_group_parent,
    validate_member_tree,
    walk_group_subtrees,
)
from conflua.domain.rooms.members import active_members, retire_member
from conflua.domain.rooms.models import Member, MemberGroup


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
        with self.scope.write() as repos:
            room, channel = resolve_active_channel(repos, room_id, self.channel_id, lock=True)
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
        with self.scope.write() as repos:
            room, channel = resolve_active_channel(repos, room_id, self.channel_id, lock=True)
            groups = active_member_groups(repos, room.id, channel.id)
            original = require_member_group(groups, group_id)
            group = original.model_copy(update=request.model_dump(exclude_unset=True))
            validate_group_parent(groups, group.parent_group_id, moving_id=group.id)
            validate_group_name(groups.values(), group)
            if group != original:
                repos.groups.save_group(group)
                repos.events.append(room.id, channel.id, "room", room.id)
            return group

    def delete(
        self, room_id: str, group_id: str, *, confirm_contents: bool = False
    ) -> list[Member]:
        with self.scope.write() as repos:
            room = repos.rooms.room(room_id)
            target_id = (
                self.channel_id
                if self.channel_id is not None
                else repos.channels.default_channel_id(room_id)
            )
            pre_groups = active_member_groups(repos, room.id, target_id)
            pre_session_ids = (
                [
                    member.session_id
                    for member in repos.members.list_members(room.id, target_id)
                    if member.group_id in set(walk_group_subtrees(pre_groups, [group_id]))
                    and member.session_id is not None
                ]
                if group_id in pre_groups
                else []
            )
            lock_room_session_channels(
                repos, room.id, pre_session_ids, include_channel_ids=(target_id,)
            )
            state = load_room_state(repos, room.id, target_id, active_only=True)
            groups = active_member_groups(repos, state.room.id, state.channel_id)
            require_member_group(groups, group_id)
            members = active_members(state.members)
            group_order = list(walk_group_subtrees(groups, [group_id]))
            subtree_ids = set(group_order)
            member_ids = [member.id for member in members if member.group_id in subtree_ids]
            if (len(group_order) > 1 or member_ids) and not confirm_contents:
                raise RoomConflictError(
                    "分组仍有子组或成员，请确认一并删除", code="member_group_not_empty"
                )
            validate_member_tree(groups, members)
            deleted_at = datetime.now(UTC)
            removed_members: list[Member] = []
            if member_ids:
                original = deepcopy(state)
                for member_id in member_ids:
                    removed_members.append(retire_member(state, member_id, deleted_at))
                save_room_state(repos, state, original)
            for deleted_id in reversed(group_order):
                group = groups[deleted_id].model_copy(update={"deleted_at": deleted_at})
                repos.groups.save_group(group)
            repos.events.append(state.room.id, state.channel_id, "room", state.room.id)
            return removed_members
