import type { Member, MemberGroup } from "@/services/roomApi";

export type MemberTreeRow =
  | { kind: "group"; group: MemberGroup; depth: number }
  | { kind: "member"; member: Member; depth: number };

export type MemberTreeNode =
  | { key: string; kind: "group"; group: MemberGroup; children: MemberTreeNode[] }
  | { key: string; kind: "member"; member: Member };

export type PanelTreeNode =
  { key: "root"; kind: "root"; children: MemberTreeNode[] } | MemberTreeNode;

export type TreeGuideSegment = "line" | "tee" | "elbow" | "blank";

export type PanelDropPlacement = "before" | "inside" | "after";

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

export function buildPanelTree(
  groups: readonly MemberGroup[],
  members: readonly Member[],
  treeOrder: readonly string[] = [],
): PanelTreeNode[] {
  return [
    {
      key: "root",
      kind: "root",
      children: buildMemberTree(groups, members, treeOrder),
    },
  ];
}

export function collectPanelFolderKeys(nodes: readonly PanelTreeNode[]): string[] {
  const keys: string[] = [];
  const visit = (list: readonly PanelTreeNode[]) => {
    for (const node of list) {
      if (node.kind === "member") {
        continue;
      }
      keys.push(node.key);
      visit(node.children);
    }
  };
  visit(nodes);
  return keys;
}

export function collectFolderMembers(
  node: Extract<PanelTreeNode, { kind: "root" | "group" }>,
): Member[] {
  const members: Member[] = [];
  const visit = (list: readonly MemberTreeNode[]) => {
    for (const child of list) {
      if (child.kind === "member") {
        members.push(child.member);
      } else {
        visit(child.children);
      }
    }
  };
  visit(node.children);
  return members;
}

export function findPanelTreeNode(
  nodes: readonly PanelTreeNode[],
  key: string,
): PanelTreeNode | undefined {
  for (const node of nodes) {
    if (node.key === key) {
      return node;
    }
    if (node.kind !== "member") {
      const match = findPanelTreeNode(node.children, key);
      if (match) {
        return match;
      }
    }
  }
  return undefined;
}

export function computePanelTreeGuides(
  nodes: readonly PanelTreeNode[],
  expandedKeys: readonly string[],
): Map<string, TreeGuideSegment[]> {
  const expanded = new Set(expandedKeys);
  const result = new Map<string, TreeGuideSegment[]>();

  const visit = (
    branch: readonly PanelTreeNode[],
    prefix: readonly TreeGuideSegment[],
    isRootLevel: boolean,
  ): void => {
    branch.forEach((node, index) => {
      const isLast = index === branch.length - 1;
      const branchGuide: TreeGuideSegment = isLast ? "elbow" : "tee";
      const guides: TreeGuideSegment[] = isRootLevel ? [] : [...prefix, branchGuide];
      result.set(node.key, guides);

      if (node.kind !== "member" && node.children.length > 0 && expanded.has(node.key)) {
        const stemGuide: TreeGuideSegment = isLast ? "blank" : "line";
        const nextPrefix: TreeGuideSegment[] = isRootLevel ? [] : [...prefix, stemGuide];
        visit(node.children, nextPrefix, false);
      }
    });
  };

  visit(nodes, [], true);
  return result;
}

export function groupSubtreeIds(
  groups: readonly MemberGroup[],
  roots: readonly string[],
): Set<string> {
  const children = indexByGroup(groups, (group) => group.parentGroupId);
  const subtree = new Set(roots);
  const pending = [...subtree];
  for (const id of pending) {
    for (const child of children.get(id) ?? []) {
      if (subtree.has(child.id)) {
        continue;
      }
      subtree.add(child.id);
      pending.push(child.id);
    }
  }
  return subtree;
}

export function blockedGroupIds(groups: readonly MemberGroup[], editingId?: string): Set<string> {
  return editingId === undefined ? new Set() : groupSubtreeIds(groups, [editingId]);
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

export function canDragPanelNode(node: PanelTreeNode): boolean {
  return node.kind !== "root";
}

export function targetGroupIdForPanelNode(
  node: Extract<PanelTreeNode, { kind: "root" | "group" }>,
): string | null {
  return node.kind === "root" ? null : node.group.id;
}

function normalizeGroupId(
  groupIds: ReadonlySet<string>,
  groupId: string | null | undefined,
): string | null {
  return groupId && groupIds.has(groupId) ? groupId : null;
}

export function dropTargetGroupId(
  groups: readonly MemberGroup[],
  targetNode: PanelTreeNode,
  placement: PanelDropPlacement = "inside",
): string | null {
  if (placement === "inside") {
    return targetNode.kind === "group" ? targetNode.group.id : null;
  }
  const groupIds = new Set(groups.map(({ id }) => id));
  if (targetNode.kind === "member") {
    return normalizeGroupId(groupIds, targetNode.member.groupId);
  }
  if (targetNode.kind === "group") {
    return normalizeGroupId(groupIds, targetNode.group.parentGroupId);
  }
  return null;
}

function findSiblingBranch(
  nodes: readonly PanelTreeNode[],
  targetKey: string,
): readonly PanelTreeNode[] | undefined {
  for (const node of nodes) {
    if (node.key === targetKey) {
      return nodes;
    }
    if (node.kind !== "member") {
      const match = findSiblingBranch(node.children, targetKey);
      if (match) {
        return match;
      }
    }
  }
  return undefined;
}

export function canDropPanelNode(
  groups: readonly MemberGroup[],
  draggingNode: PanelTreeNode | undefined,
  targetNode: PanelTreeNode | undefined,
  placement: PanelDropPlacement = "inside",
  tree?: readonly PanelTreeNode[],
): boolean {
  if (!draggingNode || !targetNode || draggingNode.kind === "root") {
    return false;
  }
  if (draggingNode.key === targetNode.key) {
    return false;
  }
  const groupIds = new Set(groups.map(({ id }) => id));
  const sourceGroupId =
    draggingNode.kind === "member"
      ? normalizeGroupId(groupIds, draggingNode.member.groupId)
      : normalizeGroupId(groupIds, draggingNode.group.parentGroupId);

  if (placement === "inside") {
    if (targetNode.kind === "member") {
      return false;
    }
    const targetGroupId = targetGroupIdForPanelNode(targetNode);
    if (sourceGroupId === targetGroupId) {
      return false;
    }
    if (draggingNode.kind === "member") {
      return true;
    }
    return (
      targetGroupId === null || !blockedGroupIds(groups, draggingNode.group.id).has(targetGroupId)
    );
  }

  if (targetNode.kind === "root") {
    return false;
  }
  const targetGroupId = dropTargetGroupId(groups, targetNode, placement);
  if (
    draggingNode.kind === "group" &&
    targetGroupId !== null &&
    blockedGroupIds(groups, draggingNode.group.id).has(targetGroupId)
  ) {
    return false;
  }
  if (tree && sourceGroupId === targetGroupId) {
    const siblings = findSiblingBranch(tree, targetNode.key);
    if (siblings) {
      const sourceIndex = siblings.findIndex((node) => node.key === draggingNode.key);
      const targetIndex = siblings.findIndex((node) => node.key === targetNode.key);
      if (
        sourceIndex !== -1 &&
        ((placement === "before" && sourceIndex === targetIndex - 1) ||
          (placement === "after" && sourceIndex === targetIndex + 1))
      ) {
        return false;
      }
    }
  }
  return true;
}

function cloneTreeBranch(nodes: readonly MemberTreeNode[]): MemberTreeNode[] {
  return nodes.map((node) =>
    node.kind === "group" ? { ...node, children: cloneTreeBranch(node.children) } : { ...node },
  );
}

function detachTreeNode(nodes: MemberTreeNode[], key: string): MemberTreeNode | undefined {
  for (let index = 0; index < nodes.length; index++) {
    const node = nodes[index];
    if (node.key === key) {
      nodes.splice(index, 1);
      return node;
    }
    if (node.kind === "group") {
      const detached = detachTreeNode(node.children, key);
      if (detached) {
        return detached;
      }
    }
  }
  return undefined;
}

function insertTreeNode(
  nodes: MemberTreeNode[],
  sourceNode: MemberTreeNode,
  targetKey: string,
  placement: PanelDropPlacement,
): boolean {
  if (placement === "inside" && targetKey === "root") {
    nodes.push(sourceNode);
    return true;
  }
  for (let index = 0; index < nodes.length; index++) {
    const node = nodes[index];
    if (node.key === targetKey) {
      if (placement === "inside") {
        if (node.kind !== "group") {
          return false;
        }
        node.children.push(sourceNode);
        return true;
      }
      nodes.splice(placement === "before" ? index : index + 1, 0, sourceNode);
      return true;
    }
    if (node.kind === "group" && insertTreeNode(node.children, sourceNode, targetKey, placement)) {
      return true;
    }
  }
  return false;
}

export function reorderPanelTreeOrder(
  groups: readonly MemberGroup[],
  members: readonly Member[],
  treeOrder: readonly string[],
  sourceKey: string,
  targetKey: string,
  placement: PanelDropPlacement,
): string[] | undefined {
  const tree = cloneTreeBranch(buildMemberTree(groups, members, treeOrder));
  const sourceNode = detachTreeNode(tree, sourceKey);
  if (!sourceNode) {
    return undefined;
  }
  if (!insertTreeNode(tree, sourceNode, targetKey, placement)) {
    return undefined;
  }
  return flattenMemberTree(tree).treeOrder;
}
