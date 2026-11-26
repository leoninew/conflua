from collections import defaultdict
from collections.abc import Iterable, Mapping

from conflua.domain.rooms.errors import RoomConflictError, RoomNotFoundError
from conflua.domain.rooms.models import Member, MemberGroup


def require_member_group(groups: Mapping[str, MemberGroup], group_id: str) -> MemberGroup:
    group = groups.get(group_id)
    if group is None:
        raise RoomNotFoundError("成员分组不存在", code="member_group_not_found")
    return group


def _check_chain(
    groups: Mapping[str, MemberGroup],
    group_id: str | None,
    checked: set[str],
    *,
    moving_id: str | None = None,
) -> None:
    visited: set[str] = set()
    while group_id is not None and group_id not in checked:
        if group_id == moving_id:
            raise RoomConflictError("分组不能移入自身或下级", code="member_group_cycle")
        if group_id in visited or group_id not in groups:
            raise RoomConflictError("成员分组树已损坏", code="member_tree_corrupt")
        visited.add(group_id)
        group_id = groups[group_id].parent_group_id
    checked.update(visited)


def validate_group_parent(
    groups: Mapping[str, MemberGroup],
    parent_id: str | None,
    *,
    moving_id: str | None = None,
) -> None:
    if parent_id is not None:
        require_member_group(groups, parent_id)
        _check_chain(groups, parent_id, set(), moving_id=moving_id)


def validate_member_tree(groups: Mapping[str, MemberGroup], members: Iterable[Member]) -> None:
    checked: set[str] = set()
    for group_id in groups:
        _check_chain(groups, group_id, checked)
    for member in members:
        if member.group_id is not None and (
            member.kind == "human" or member.group_id not in groups
        ):
            raise RoomConflictError("成员分组树已损坏", code="member_tree_corrupt")


def expand_group_subtrees(groups: Mapping[str, MemberGroup], roots: Iterable[str]) -> set[str]:
    children: dict[str, list[str]] = defaultdict(list)
    for group in groups.values():
        if group.parent_group_id is not None:
            children[group.parent_group_id].append(group.id)
    pending = list(roots)
    expanded: set[str] = set()
    while pending:
        group_id = pending.pop()
        if group_id not in expanded:
            expanded.add(group_id)
            pending.extend(children.get(group_id, ()))
    return expanded


def validate_group_name(groups: Iterable[MemberGroup], group: MemberGroup) -> None:
    if any(
        peer.id != group.id
        and peer.parent_group_id == group.parent_group_id
        and peer.name == group.name
        for peer in groups
    ):
        raise RoomConflictError("同级分组名称已存在", code="member_group_name_conflict")


def validate_group_empty(
    groups: Iterable[MemberGroup], members: Iterable[Member], group_id: str
) -> None:
    if any(group.parent_group_id == group_id for group in groups) or any(
        member.deleted_at is None and member.group_id == group_id for member in members
    ):
        raise RoomConflictError("分组仍有子组或成员", code="member_group_not_empty")
