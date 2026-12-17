import { describe, expect, it } from "vitest";

import { createComposerRouting, toggleRecipientClick } from "@/domains/room/composerRecipients";

import { roomFixture } from "../../fixtures/room";

function routingFixture() {
  const [frontend, backend, tester, human] = roomFixture().members;
  return createComposerRouting(
    [
      { ...frontend, groupId: "team" },
      { ...backend, groupId: "child" },
      tester,
      human,
      { ...frontend, id: "removed", groupId: "child", deletedAt: "2026-11-27T00:00:00Z" },
      { ...frontend, id: "unbound", groupId: "team", sessionId: null },
    ],
    [
      { id: "team", name: "Team", parentGroupId: null },
      { id: "child", name: "Child", parentGroupId: "team" },
      { id: "empty", name: "Empty", parentGroupId: null },
    ],
  );
}

describe("composer routing", () => {
  it("resolves direct targets and nested groups without duplicating recipients or rewriting targets", () => {
    const routing = routingFixture();
    const targets = {
      mentionedMemberIds: ["backend-worker", "test-worker"],
      mentionedGroupIds: ["team", "child"],
    };

    expect(routing.resolve(targets)).toEqual({
      ...targets,
      recipientIds: ["backend-worker", "test-worker", "frontend-worker"],
    });
  });

  it("leaves empty groups selected but filters unavailable member and group targets", () => {
    const routing = routingFixture();

    expect(
      routing.resolve({
        mentionedMemberIds: ["user", "unbound", "removed"],
        mentionedGroupIds: ["empty", "missing"],
      }),
    ).toEqual({ mentionedMemberIds: [], mentionedGroupIds: ["empty"], recipientIds: [] });
    expect([...routing.eligibleIds]).toEqual(["frontend-worker", "backend-worker", "test-worker"]);
  });

  it("preserves whole groups when adding members and never reselects an unchecked member", () => {
    const routing = routingFixture();
    const targets = { mentionedMemberIds: [], mentionedGroupIds: ["team", "child"] };
    const added = routing.editMembers(targets, [
      "frontend-worker",
      "backend-worker",
      "test-worker",
    ]);
    expect(added).toEqual({
      mentionedMemberIds: ["test-worker"],
      mentionedGroupIds: ["team", "child"],
    });

    const removed = routing.editMembers(added, ["backend-worker", "test-worker"]);
    expect(removed).toEqual({ mentionedMemberIds: ["test-worker"], mentionedGroupIds: ["child"] });
    expect(routing.resolve(removed).recipientIds).toEqual(["test-worker", "backend-worker"]);

    expect(routing.editMembers(targets, ["frontend-worker"])).toEqual({
      mentionedMemberIds: ["frontend-worker"],
      mentionedGroupIds: [],
    });
  });

  it("keeps direct member selection compatible with single-member model targeting", () => {
    const routing = routingFixture();
    const resolved = routing.resolve({
      mentionedMemberIds: ["frontend-worker"],
      mentionedGroupIds: [],
    });

    expect(resolved).toEqual({
      mentionedMemberIds: ["frontend-worker"],
      mentionedGroupIds: [],
      recipientIds: ["frontend-worker"],
    });
  });

  it("resolves a single-member group to one recipient so model selection can watch checked recipients", () => {
    const routing = routingFixture();
    const resolved = routing.resolve({
      mentionedMemberIds: [],
      mentionedGroupIds: ["child"],
    });

    expect(resolved).toEqual({
      mentionedMemberIds: [],
      mentionedGroupIds: ["child"],
      recipientIds: ["backend-worker"],
    });
  });

  it("defaults to an eligible agent sender only when no recipients are currently selected", () => {
    const routing = routingFixture();
    const empty = { mentionedMemberIds: [], mentionedGroupIds: [] };

    expect(routing.defaultSenderTarget(empty, "frontend-worker")).toEqual({
      mentionedMemberIds: ["frontend-worker"],
      mentionedGroupIds: [],
    });
    expect(routing.defaultSenderTarget(empty, "user")).toBeUndefined();
    expect(routing.defaultSenderTarget(empty, "removed")).toBeUndefined();
    expect(routing.defaultSenderTarget(empty, "unbound")).toBeUndefined();
    expect(
      routing.defaultSenderTarget(
        { mentionedMemberIds: ["backend-worker"], mentionedGroupIds: [] },
        "frontend-worker",
      ),
    ).toBeUndefined();
    expect(
      routing.defaultSenderTarget(
        { mentionedMemberIds: [], mentionedGroupIds: ["child"] },
        "frontend-worker",
      ),
    ).toBeUndefined();
  });

  it("replaces selection on plain click, clears when re-clicking the sole member, and toggles individually with Ctrl/Cmd", () => {
    // Plain click: select one, switch to another (deselects previous), narrow multi-select, or deselect sole item
    expect(toggleRecipientClick([], "frontend-worker")).toEqual(["frontend-worker"]);
    expect(toggleRecipientClick(["frontend-worker"], "backend-worker")).toEqual(["backend-worker"]);
    expect(toggleRecipientClick(["frontend-worker", "backend-worker"], "frontend-worker")).toEqual([
      "frontend-worker",
    ]);
    expect(toggleRecipientClick(["frontend-worker", "backend-worker"], "test-worker")).toEqual([
      "test-worker",
    ]);
    expect(toggleRecipientClick(["frontend-worker"], "frontend-worker")).toEqual([]);

    // Ctrl/Cmd multi-select: keeps existing selection and toggles only the clicked member
    expect(toggleRecipientClick([], "frontend-worker", { multiSelect: true })).toEqual([
      "frontend-worker",
    ]);
    expect(
      toggleRecipientClick(["frontend-worker"], "backend-worker", { multiSelect: true }),
    ).toEqual(["frontend-worker", "backend-worker"]);
    expect(
      toggleRecipientClick(["frontend-worker", "backend-worker"], "frontend-worker", {
        multiSelect: true,
      }),
    ).toEqual(["backend-worker"]);
    expect(
      toggleRecipientClick(["backend-worker"], "backend-worker", { multiSelect: true }),
    ).toEqual([]);
  });
});
