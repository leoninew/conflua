import { describe, expect, it } from "vitest";

import {
  availableParentGroups,
  blockedGroupIds,
  buildMemberTree,
  buildPanelTree,
  canDragPanelNode,
  canDropPanelNode,
  collectFolderMembers,
  collectPanelFolderKeys,
  computePanelTreeGuides,
  dropTargetGroupId,
  findPanelTreeNode,
  flattenMemberTree,
  groupNodeKey,
  memberNodeKey,
  memberTreeRows,
  reorderPanelTreeOrder,
} from "@/domains/room/memberTree";
import type { Member, MemberGroup } from "@/services/roomApi";

function makeGroup(id: string, parentGroupId: string | null = null): MemberGroup {
  return { id, name: id, parentGroupId };
}

function makeMember(id: string, groupId: string | null = null): Member {
  return {
    id,
    kind: "agent",
    sessionId: `session-${id}`,
    groupId,
    name: id,
    initials: id.slice(0, 2).toUpperCase(),
    presence: "available",
    activity: "空闲",
    activitySource: "codex",
    observedAt: null,
    deletedAt: null,
  };
}

describe("memberTree", () => {
  it("builds recursive folder/item tree and restores saved mixed order", () => {
    const groups = [makeGroup("g1"), makeGroup("g1a", "g1"), makeGroup("g2")];
    const members = [makeMember("m1", "g1"), makeMember("m2"), makeMember("m3", "g1")];

    const defaultTree = buildMemberTree(groups, members);
    expect(flattenMemberTree(defaultTree)).toEqual({
      treeOrder: ["group:g1", "group:g1a", "member:m1", "member:m3", "group:g2", "member:m2"],
      groupIds: ["g1", "g1a", "g2"],
      memberIds: ["m1", "m3", "m2"],
    });

    const customOrder = [
      memberNodeKey("m2"),
      groupNodeKey("g2"),
      groupNodeKey("g1"),
      memberNodeKey("m3"),
      memberNodeKey("m1"),
      groupNodeKey("g1a"),
    ];
    const orderedTree = buildMemberTree(groups, members, customOrder);
    expect(flattenMemberTree(orderedTree)).toEqual({
      treeOrder: customOrder,
      groupIds: ["g2", "g1", "g1a"],
      memberIds: ["m2", "m3", "m1"],
    });
  });

  it("computes accurate L/T/line tree guides across nested and collapsed folders", () => {
    const groups = [makeGroup("g1"), makeGroup("g1a", "g1"), makeGroup("g2")];
    const members = [makeMember("m1", "g1a"), makeMember("m2", "g2"), makeMember("m3")];
    const tree = buildPanelTree(groups, members);
    const allExpanded = collectPanelFolderKeys(tree);

    expect(allExpanded).toEqual(["root", "group:g1", "group:g1a", "group:g2"]);
    expect(findPanelTreeNode(tree, "member:m1")?.kind).toBe("member");

    const expandedGuides = computePanelTreeGuides(tree, allExpanded);
    expect(Object.fromEntries(expandedGuides)).toEqual({
      root: [],
      "group:g1": ["tee"],
      "group:g1a": ["line", "elbow"],
      "member:m1": ["line", "blank", "elbow"],
      "group:g2": ["tee"],
      "member:m2": ["line", "elbow"],
      "member:m3": ["elbow"],
    });

    const collapsedG1 = computePanelTreeGuides(tree, ["root", "group:g2"]);
    expect(Object.fromEntries(collapsedG1)).toEqual({
      root: [],
      "group:g1": ["tee"],
      "group:g2": ["tee"],
      "member:m2": ["line", "elbow"],
      "member:m3": ["elbow"],
    });
  });

  it("blocks self and descendant folders from parent drops and builds flat composer rows", () => {
    const groups = [makeGroup("g1"), makeGroup("g1a", "g1"), makeGroup("g2")];
    const members = [makeMember("m1", "g1"), makeMember("m2")];

    expect([...blockedGroupIds(groups, "g1")]).toEqual(["g1", "g1a"]);
    expect(availableParentGroups(groups, "g1").map((group) => group.id)).toEqual(["g2"]);
    expect(memberTreeRows(groups, members).map((row) => [row.kind, row.depth])).toEqual([
      ["group", 0],
      ["member", 1],
      ["group", 1],
      ["group", 0],
      ["member", 0],
    ]);
  });

  it("enforces tree drag-and-drop rules between root, directories, and sessions", () => {
    const groups = [makeGroup("g1"), makeGroup("g1a", "g1"), makeGroup("g2")];
    const members = [makeMember("m1", "g1"), makeMember("m2")];
    const tree = buildPanelTree(groups, members);
    const root = findPanelTreeNode(tree, "root");
    const g1 = findPanelTreeNode(tree, "group:g1");
    const g1a = findPanelTreeNode(tree, "group:g1a");
    const g2 = findPanelTreeNode(tree, "group:g2");
    const m1 = findPanelTreeNode(tree, "member:m1");
    const m2 = findPanelTreeNode(tree, "member:m2");

    expect(root && canDragPanelNode(root)).toBe(false);
    expect(g1 && canDragPanelNode(g1)).toBe(true);
    expect(m1 && canDragPanelNode(m1)).toBe(true);

    // Sessions can drop into other directories (root or group), never onto sessions or own directory
    expect(canDropPanelNode(groups, m1, root)).toBe(true);
    expect(canDropPanelNode(groups, m1, g2)).toBe(true);
    expect(canDropPanelNode(groups, m1, g1)).toBe(false);
    expect(canDropPanelNode(groups, m1, m2)).toBe(false);
    expect(canDropPanelNode(groups, m2, g1)).toBe(true);
    expect(canDropPanelNode(groups, m2, root)).toBe(false);

    // Directories can drop into non-descendant directories (root or group), never into sessions/self/descendants
    expect(canDropPanelNode(groups, g1, g2)).toBe(true);
    expect(canDropPanelNode(groups, g1, g1)).toBe(false);
    expect(canDropPanelNode(groups, g1, g1a)).toBe(false);
    expect(canDropPanelNode(groups, g1, root)).toBe(false);
    expect(canDropPanelNode(groups, g1, m1)).toBe(false);
    expect(canDropPanelNode(groups, g1a, root)).toBe(true);
    expect(canDropPanelNode(groups, g1a, g2)).toBe(true);
    expect(canDropPanelNode(groups, g1a, m2)).toBe(false);
  });

  it("supports before/after sibling reordering and cross-group positioned drops while rejecting no-ops and cycles", () => {
    const groups = [makeGroup("g1"), makeGroup("g1a", "g1"), makeGroup("g2")];
    const members = [
      makeMember("m1", "g1"),
      makeMember("m2", "g1"),
      makeMember("m3"),
      makeMember("m4"),
    ];
    const tree = buildPanelTree(groups, members);
    const root = findPanelTreeNode(tree, "root")!;
    const g1 = findPanelTreeNode(tree, "group:g1")!;
    const g1a = findPanelTreeNode(tree, "group:g1a")!;
    const g2 = findPanelTreeNode(tree, "group:g2")!;
    const m1 = findPanelTreeNode(tree, "member:m1")!;
    const m2 = findPanelTreeNode(tree, "member:m2")!;
    const m3 = findPanelTreeNode(tree, "member:m3")!;
    const m4 = findPanelTreeNode(tree, "member:m4")!;

    // Root cannot accept before/after placements
    expect(canDropPanelNode(groups, m3, root, "before", tree)).toBe(false);
    expect(canDropPanelNode(groups, m3, root, "after", tree)).toBe(false);

    // Adjacent no-ops are rejected, while meaningful reorders are allowed
    expect(canDropPanelNode(groups, m1, m2, "before", tree)).toBe(false);
    expect(canDropPanelNode(groups, m2, m1, "after", tree)).toBe(false);
    expect(canDropPanelNode(groups, m1, m2, "after", tree)).toBe(true);
    expect(canDropPanelNode(groups, m2, m1, "before", tree)).toBe(true);
    expect(canDropPanelNode(groups, m4, m3, "before", tree)).toBe(true);
    expect(canDropPanelNode(groups, m3, m3, "before", tree)).toBe(false);

    // Group cannot drop before/after a member or subgroup inside its own subtree
    expect(canDropPanelNode(groups, g1, m1, "before", tree)).toBe(false);
    expect(canDropPanelNode(groups, g1, g1a, "after", tree)).toBe(false);
    expect(canDropPanelNode(groups, g1, m3, "after", tree)).toBe(true);
    expect(canDropPanelNode(groups, g1a, g1, "before", tree)).toBe(true);

    // Cross-group target parent resolution
    expect(dropTargetGroupId(groups, m1, "before")).toBe("g1");
    expect(dropTargetGroupId(groups, m3, "after")).toBeNull();
    expect(dropTargetGroupId(groups, g1a, "before")).toBe("g1");
    expect(dropTargetGroupId(groups, g2, "inside")).toBe("g2");

    // Same-group member reorder
    const reorderedInGroup = reorderPanelTreeOrder(
      groups,
      members,
      [],
      memberNodeKey("m2"),
      memberNodeKey("m1"),
      "before",
    );
    expect(reorderedInGroup).toEqual([
      "group:g1",
      "group:g1a",
      "member:m2",
      "member:m1",
      "group:g2",
      "member:m3",
      "member:m4",
    ]);

    // Same-level root reorder (member before group)
    const memberBeforeGroup = reorderPanelTreeOrder(
      groups,
      members,
      reorderedInGroup!,
      memberNodeKey("m4"),
      groupNodeKey("g1"),
      "before",
    );
    expect(memberBeforeGroup).toEqual([
      "member:m4",
      "group:g1",
      "group:g1a",
      "member:m2",
      "member:m1",
      "group:g2",
      "member:m3",
    ]);

    // Cross-group positioned drop (m3 dropped before m1 inside g1)
    const movedAcrossGroups = reorderPanelTreeOrder(
      groups,
      members,
      memberBeforeGroup!,
      memberNodeKey("m3"),
      memberNodeKey("m1"),
      "before",
    );
    expect(movedAcrossGroups).toEqual([
      "member:m4",
      "group:g1",
      "group:g1a",
      "member:m2",
      "member:m3",
      "member:m1",
      "group:g2",
    ]);
  });

  it("collects members under root and nested folders in tree display order", () => {
    const groups = [makeGroup("g1"), makeGroup("g1a", "g1"), makeGroup("g2")];
    const members = [
      makeMember("m1", "g1"),
      makeMember("m2", "g1a"),
      makeMember("m3", "g2"),
      makeMember("m4"),
    ];
    const tree = buildPanelTree(groups, members);
    const root = findPanelTreeNode(tree, "root");
    const g1 = findPanelTreeNode(tree, "group:g1");
    const g2 = findPanelTreeNode(tree, "group:g2");

    expect(root?.kind === "root" && collectFolderMembers(root).map((m) => m.id)).toEqual([
      "m2",
      "m1",
      "m3",
      "m4",
    ]);
    expect(g1?.kind === "group" && collectFolderMembers(g1).map((m) => m.id)).toEqual(["m2", "m1"]);
    expect(g2?.kind === "group" && collectFolderMembers(g2).map((m) => m.id)).toEqual(["m3"]);
  });
});
