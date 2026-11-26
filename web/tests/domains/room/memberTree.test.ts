import { describe, expect, it } from "vitest";

import {
  availableParentGroups,
  blockedGroupIds,
  buildMemberTree,
  flattenMemberTree,
  groupNodeKey,
  memberNodeKey,
  memberTreeRows,
  moveNodeInTree,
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

  it("moves sibling nodes within root and nested folders while preserving tree hierarchy", () => {
    const groups = [makeGroup("g1"), makeGroup("g1a", "g1"), makeGroup("g2")];
    const members = [makeMember("m1", "g1"), makeMember("m2")];
    const tree = buildMemberTree(groups, members);

    // Move top-level member m2 up before group g2
    const movedRoot = moveNodeInTree(tree, memberNodeKey("m2"), -1);
    expect(movedRoot.map((node) => node.key)).toEqual(["group:g1", "member:m2", "group:g2"]);

    // Move nested member m1 up before nested subgroup g1a
    const movedChild = moveNodeInTree(movedRoot, memberNodeKey("m1"), -1);
    const g1 = movedChild[0];
    expect(g1.kind).toBe("group");
    if (g1.kind === "group") {
      expect(g1.children.map((node) => node.key)).toEqual(["member:m1", "group:g1a"]);
    }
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
});
