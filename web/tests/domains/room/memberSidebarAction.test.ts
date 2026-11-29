import { describe, expect, it } from "vitest";

import { memberSidebarAction } from "@/domains/room/memberSidebarAction";
import { canOpenMemberTerminal } from "@/services/memberTerminal";
import type { Member } from "@/services/roomApi";

import { roomFixture } from "../../fixtures/room";

describe("member sidebar actions", () => {
  it.each([
    ["busy", "interrupt"],
    ["available", "edit-delete"],
    ["offline", "resume-delete"],
    ["unknown", "resume-delete"],
  ] as const)("maps %s presence to %s when a session is bound", (presence, expected) => {
    const member = { ...roomFixture().members[0], presence };
    expect(memberSidebarAction(member)).toBe(expected);
  });

  it.each(["available", "offline", "unknown"] as const)(
    "only offers deletion for an unbound %s member",
    (presence) => {
      const member = { ...roomFixture().members[1], presence, sessionId: null };
      expect(memberSidebarAction(member)).toBe("delete");
    },
  );

  it("does not offer actions for human or deleted members", () => {
    const members = roomFixture().members;
    expect(memberSidebarAction(members[3])).toBeUndefined();
    expect(
      memberSidebarAction({ ...members[0], deletedAt: "2026-11-16T00:00:00Z" }),
    ).toBeUndefined();
  });

  it("enables terminal entry for all active bound agent runtimes and presences", () => {
    const members = roomFixture().members;
    for (const presence of ["available", "busy", "offline", "unknown"] as const) {
      const codexMember: Member = { ...members[0], activitySource: "codex", presence };
      const antigravityMember: Member = {
        ...members[0],
        activitySource: "antigravity",
        presence,
      };
      expect(canOpenMemberTerminal(codexMember)).toBe(true);
      expect(canOpenMemberTerminal(antigravityMember)).toBe(true);
    }
    expect(canOpenMemberTerminal({ ...members[0], sessionId: null })).toBe(false);
    expect(canOpenMemberTerminal({ ...members[0], deletedAt: "2026-11-29T00:00:00Z" })).toBe(false);
    expect(canOpenMemberTerminal(members[3])).toBe(false);
  });
});
