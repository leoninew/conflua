import { describe, expect, it } from "vitest";

import {
  buildAgentMemberMenuActions,
  buildGroupMenuActions,
  buildHumanMemberMenuActions,
  buildMemberRowActions,
  buildSidebarContextMenuItems,
  memberSidebarAction,
  resolveMemberStatusView,
} from "@/domains/room/memberSidebarAction";
import { isResumableMember } from "@/domains/room/useMemberResume";
import { isClosableSessionMember } from "@/domains/room/useMemberSessionClose";
import { createAppI18n, type ResolvedLanguage } from "@/i18n";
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

  it("hides terminal entry for offline members while keeping it for other active bound agents", () => {
    const members = roomFixture().members;
    for (const presence of ["available", "busy", "unknown"] as const) {
      const codexMember: Member = { ...members[0], activitySource: "codex", presence };
      const antigravityMember: Member = {
        ...members[0],
        activitySource: "antigravity",
        presence,
      };
      expect(canOpenMemberTerminal(codexMember)).toBe(true);
      expect(canOpenMemberTerminal(antigravityMember)).toBe(true);
      const codexActions = buildMemberRowActions(codexMember);
      expect(codexActions.find((item) => item.key === "activity")?.icon).toBe("activity");
    }
    const offlineCodex: Member = { ...members[0], activitySource: "codex", presence: "offline" };
    const offlineAntigravity: Member = {
      ...members[0],
      activitySource: "antigravity",
      presence: "offline",
    };
    expect(canOpenMemberTerminal(offlineCodex)).toBe(false);
    expect(canOpenMemberTerminal(offlineAntigravity)).toBe(false);
    expect(buildMemberRowActions(offlineCodex).map((item) => item.key)).toEqual([
      "resume",
      "toggleHostingMode",
      "edit",
      "delete",
    ]);
    expect(buildMemberRowActions(offlineAntigravity).map((item) => item.key)).toEqual([
      "resume",
      "toggleHostingMode",
      "edit",
      "delete",
    ]);
    expect(
      buildMemberRowActions({ ...members[0], presence: "available" }).map((item) => item.key),
    ).toEqual(["activity", "toggleHostingMode", "edit", "closeSession", "delete"]);
    expect(canOpenMemberTerminal({ ...members[0], sessionId: null })).toBe(false);
    expect(canOpenMemberTerminal({ ...members[0], deletedAt: "2026-11-29T00:00:00Z" })).toBe(false);
    expect(canOpenMemberTerminal(members[3])).toBe(false);
  });

  it("hides managed lifecycle controls for external members and exposes switch-to-managed action", () => {
    const base = roomFixture().members[0]!;
    for (const presence of ["available", "busy", "offline", "unknown"] as const) {
      const externalMember: Member = {
        ...base,
        presence,
        hostingMode: "external",
        lastExternalSeenAt: "2026-12-30T12:00:00Z",
      };
      expect(memberSidebarAction(externalMember)).toBe("external");
      expect(resolveMemberStatusView(externalMember)).toEqual({
        presence: "external",
        pending: false,
        labelKey: "sidebar.external",
      });
      expect(isResumableMember(externalMember)).toBe(false);
      expect(isClosableSessionMember(externalMember)).toBe(false);

      const actions = buildMemberRowActions(externalMember);
      expect(actions.map((item) => item.key)).toEqual(["toggleHostingMode", "edit", "delete"]);
      expect(actions[0]?.labelKey).toBe("sidebar.switchToManaged");
      expect(actions[0]?.icon).toBe("plug");
    }
  });

  it.each([
    {
      action: "resume",
      presence: "offline",
      pending: "resuming",
      locale: "zh-CN",
      pendingLabel: "恢复中…",
      pendingAriaLabel: "正在恢复 Agent",
      idleLabel: "离线",
    },
    {
      action: "interrupt",
      presence: "busy",
      pending: "interrupting",
      locale: "en",
      pendingLabel: "Interrupting...",
      pendingAriaLabel: "Interrupting Agent",
      idleLabel: "Busy",
    },
    {
      action: "closeSession",
      presence: "available",
      pending: "closing",
      locale: "zh-CN",
      pendingLabel: "关闭中…",
      pendingAriaLabel: "正在关闭 Agent 的会话",
      idleLabel: "空闲",
    },
  ] as const)("computes pending and cleared $action row status and actions", (scenario) => {
    const member: Member = {
      ...roomFixture().members[0],
      name: "Agent",
      presence: scenario.presence,
    };
    const i18n = createAppI18n(scenario.locale satisfies ResolvedLanguage);
    const t = i18n.global.t;
    const pendingOptions = {
      resumingMemberIds: scenario.action === "resume" ? [member.id] : [],
      interruptingMemberIds: scenario.action === "interrupt" ? [member.id] : [],
      closingSessionMemberIds: scenario.action === "closeSession" ? [member.id] : [],
    };

    const pendingStatus = resolveMemberStatusView(
      member,
      pendingOptions.resumingMemberIds,
      pendingOptions.interruptingMemberIds,
      pendingOptions.closingSessionMemberIds,
    );
    expect(pendingStatus.presence).toBe(scenario.pending);
    expect(pendingStatus.pending).toBe(true);
    expect(t(pendingStatus.labelKey)).toBe(scenario.pendingLabel);

    const pendingActions = buildMemberRowActions(member, pendingOptions);
    const primaryAction = pendingActions.find((item) => item.key === scenario.action);
    expect(primaryAction).toBeDefined();
    expect(primaryAction?.disabled).toBe(true);
    expect(primaryAction?.loading).toBe(true);
    expect(t(primaryAction!.labelKey)).toBe(scenario.pendingLabel);
    expect(t(primaryAction!.ariaLabelKey, { name: member.name })).toBe(scenario.pendingAriaLabel);

    if (scenario.action === "resume") {
      const deleteAction = pendingActions.find((item) => item.key === "delete");
      expect(deleteAction?.disabled).toBe(true);
    }

    const clearedStatus = resolveMemberStatusView(member);
    expect(clearedStatus.presence).toBe(scenario.presence);
    expect(clearedStatus.pending).toBe(false);
    expect(t(clearedStatus.labelKey)).toBe(scenario.idleLabel);

    const clearedActions = buildMemberRowActions(member);
    const clearedPrimary = clearedActions.find((item) => item.key === scenario.action);
    expect(clearedPrimary?.disabled).toBe(false);
    expect(clearedPrimary?.loading).toBe(false);
    expect(t(clearedPrimary!.ariaLabelKey, { name: member.name })).not.toBe(
      scenario.pendingAriaLabel,
    );
  });

  it("builds shared member and group menu entries respecting readonly mode and copySessionId", () => {
    const members = roomFixture().members;
    const busyBound = { ...members[0]!, presence: "busy" as const, sessionId: "sess-busy" };
    const availableBound = {
      ...members[0]!,
      presence: "available" as const,
      sessionId: "sess-avail",
    };
    const unbound = { ...members[1]!, presence: "offline" as const, sessionId: null };

    expect(
      buildHumanMemberMenuActions().map((item) => (item.kind === "separator" ? "---" : item.key)),
    ).toEqual(["viewDetails", "filterMessages"]);

    expect(
      buildAgentMemberMenuActions(busyBound).map((item) =>
        item.kind === "separator" ? "---" : item.key,
      ),
    ).toEqual([
      "viewDetails",
      "sendMessage",
      "activity",
      "filterMessages",
      "---",
      "interrupt",
      "copySessionId",
    ]);

    expect(
      buildAgentMemberMenuActions(availableBound).map((item) =>
        item.kind === "separator" ? "---" : item.key,
      ),
    ).toEqual([
      "viewDetails",
      "sendMessage",
      "activity",
      "filterMessages",
      "---",
      "toggleHostingMode",
      "edit",
      "closeSession",
      "copySessionId",
      "---",
      "delete",
    ]);

    // Unbound member omits copySessionId, toggleHostingMode, closeSession
    expect(
      buildAgentMemberMenuActions(unbound).map((item) =>
        item.kind === "separator" ? "---" : item.key,
      ),
    ).toEqual(["viewDetails", "sendMessage", "filterMessages", "---", "edit", "---", "delete"]);

    // Readonly archived channel hides all write actions while retaining copySessionId for bound agents
    expect(
      buildAgentMemberMenuActions(availableBound, { readonly: true }).map((item) =>
        item.kind === "separator" ? "---" : item.key,
      ),
    ).toEqual(["viewDetails", "filterMessages", "---", "copySessionId"]);
    expect(
      buildAgentMemberMenuActions(unbound, { readonly: true }).map((item) =>
        item.kind === "separator" ? "---" : item.key,
      ),
    ).toEqual(["viewDetails", "filterMessages"]);

    // Group & root menus
    expect(
      buildGroupMenuActions({
        kind: "root",
        closableCount: 1,
        resumableCount: 0,
      }).map((item) => (item.kind === "separator" ? "---" : item.key)),
    ).toEqual(["viewDetails", "addMember", "closeSessions", "resumeMembers"]);
    expect(
      buildGroupMenuActions({
        kind: "group",
        closableCount: 0,
        resumableCount: 1,
      }).map((item) => (item.kind === "separator" ? "---" : item.key)),
    ).toEqual([
      "viewDetails",
      "sendMessage",
      "addMember",
      "closeSessions",
      "resumeMembers",
      "---",
      "editGroup",
      "deleteGroup",
    ]);
    expect(
      buildGroupMenuActions({
        kind: "group",
        readonly: true,
        closableCount: 2,
        resumableCount: 2,
      }).map((item) => (item.kind === "separator" ? "---" : item.key)),
    ).toEqual(["viewDetails"]);

    // Converts entries to ContextMenuItem list
    const i18n = createAppI18n("zh-CN");
    const clicked: string[] = [];
    const ctxItems = buildSidebarContextMenuItems(
      buildAgentMemberMenuActions(availableBound, { readonly: true }),
      i18n.global.t,
      (key) => clicked.push(key),
    );
    const copyItem = ctxItems.find((item) => item.id === "copySessionId");
    expect(copyItem).toBeDefined();
    if (copyItem && copyItem.kind !== "separator" && copyItem.kind !== "submenu") {
      expect(copyItem.label).toBe("复制会话 ID");
      void copyItem.onSelect();
    }
    expect(clicked).toEqual(["copySessionId"]);
  });
});
