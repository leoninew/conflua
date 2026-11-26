import type { Member, MemberGroup } from "@/services/roomApi";

export type MemberTreeRow =
  | { kind: "group"; group: MemberGroup; depth: number }
  | { kind: "member"; member: Member; depth: number };

export type MemberTreeNode =
  | { key: string; kind: "group"; group: MemberGroup; children: MemberTreeNode[] }
  | { key: string; kind: "member"; member: Member };

export function groupNodeKey(groupId: string): string {
  return `group:${groupId}`;
}

export function memberNodeKey(memberId: string): string {
  return `member:${memberId}`;
}

function indexByGroup<Item>(
  items: readonly Item[],
  key: (item: Item) => string | null,
): Map<string | null, Item[]> {
  const indexed = new Map<string | null, Item[]>();
  for (const item of items) {
    const groupId = key(item);
    const bucket = indexed.get(groupId);
    if (bucket) {
      bucket.push(item);
    } else {
      indexed.set(groupId, [item]);
    }
  }
  return indexed;
}

function sortNodesByOrder(
  nodes: MemberTreeNode[],
  positions: Map<string, number>,
): MemberTreeNode[] {
  return nodes.toSorted(
    (left, right) =>
      (positions.get(left.key) ?? positions.size) - (positions.get(right.key) ?? positions.size),
  );
}

export function buildMemberTree(
  groups: readonly MemberGroup[],
  members: readonly Member[],
  treeOrder: readonly string[] = [],
): MemberTreeNode[] {
  const groupIds = new Set(groups.map(({ id }) => id));
  const childGroups = indexByGroup(groups, ({ parentGroupId }) =>
    parentGroupId && groupIds.has(parentGroupId) ? parentGroupId : null,
  );
  const groupMembers = indexByGroup(members, ({ groupId }) =>
    groupId && groupIds.has(groupId) ? groupId : null,
  );
  const positions = new Map(treeOrder.map((key, index) => [key, index]));
  const visited = new Set<string>();

  const buildBranch = (parentId: string | null): MemberTreeNode[] => {
    const branch: MemberTreeNode[] = [];
    for (const group of childGroups.get(parentId) ?? []) {
      if (visited.has(group.id)) {
        continue;
      }
      visited.add(group.id);
      branch.push({
        key: groupNodeKey(group.id),
        kind: "group",
        group,
        children: buildBranch(group.id),
      });
    }
    for (const member of groupMembers.get(parentId) ?? []) {
      branch.push({
        key: memberNodeKey(member.id),
        kind: "member",
        member,
      });
    }
    return positions.size ? sortNodesByOrder(branch, positions) : branch;
  };

  return buildBranch(null);
}

export function flattenMemberTree(nodes: readonly MemberTreeNode[]): {
  treeOrder: string[];
  groupIds: string[];
  memberIds: string[];
} {
  const treeOrder: string[] = [];
  const groupIds: string[] = [];
  const memberIds: string[] = [];

  const visit = (list: readonly MemberTreeNode[]) => {
    for (const node of list) {
      treeOrder.push(node.key);
      if (node.kind === "group") {
        groupIds.push(node.group.id);
        visit(node.children);
      } else {
        memberIds.push(node.member.id);
      }
    }
  };
  visit(nodes);
  return { treeOrder, groupIds, memberIds };
}

export function moveNodeInTree(
  nodes: readonly MemberTreeNode[],
  key: string,
  offset: number,
): MemberTreeNode[] {
  if (!offset) {
    return [...nodes];
  }
  const index = nodes.findIndex((node) => node.key === key);
  if (index !== -1) {
    const target = index + offset;
    if (target < 0 || target >= nodes.length) {
      return [...nodes];
    }
    const reordered = [...nodes];
    const [item] = reordered.splice(index, 1);
    reordered.splice(target, 0, item);
    return reordered;
  }
  return nodes.map((node) =>
    node.kind === "group"
      ? { ...node, children: moveNodeInTree(node.children, key, offset) }
      : node,
  );
}

export function blockedGroupIds(groups: readonly MemberGroup[], editingId?: string): Set<string> {
  if (editingId === undefined) {
    return new Set();
  }
  const children = indexByGroup(groups, (group) => group.parentGroupId);
  const blocked = new Set([editingId]);
  const pending = [editingId];
  for (const id of pending) {
    for (const child of children.get(id) ?? []) {
      if (blocked.has(child.id)) {
        continue;
      }
      blocked.add(child.id);
      pending.push(child.id);
    }
  }
  return blocked;
}

export function memberTreeRows(
  groups: readonly MemberGroup[],
  members: readonly Member[],
): MemberTreeRow[] {
  const groupIds = new Set(groups.map(({ id }) => id));
  const children = indexByGroup(groups, ({ parentGroupId }) =>
    parentGroupId && groupIds.has(parentGroupId) ? parentGroupId : null,
  );
  const leaves = indexByGroup(members, ({ groupId }) =>
    groupId && groupIds.has(groupId) ? groupId : null,
  );
  const rows: MemberTreeRow[] = [];
  const visited = new Set<string>();
  const stack = (children.get(null) ?? []).toReversed().map((group) => ({ group, depth: 0 }));
  while (stack.length) {
    const current = stack.pop();
    if (!current || visited.has(current.group.id)) {
      continue;
    }
    visited.add(current.group.id);
    rows.push({ kind: "group", ...current });
    const depth = current.depth + 1;
    for (const member of leaves.get(current.group.id) ?? []) {
      rows.push({ kind: "member", member, depth });
    }
    for (const group of (children.get(current.group.id) ?? []).toReversed()) {
      stack.push({ group, depth });
    }
  }
  for (const member of members) {
    if (!member.groupId || !visited.has(member.groupId)) {
      rows.push({ kind: "member", member, depth: 0 });
    }
  }
  return rows;
}

export function availableParentGroups(
  groups: readonly MemberGroup[],
  editingId?: string,
): MemberGroup[] {
  if (editingId === undefined) {
    return [...groups];
  }
  const blocked = blockedGroupIds(groups, editingId);
  return groups.filter((group) => !blocked.has(group.id));
}
