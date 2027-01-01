import type { AppIconName } from "@/components/AppIcon.vue";
import { isExternalMember } from "@/domains/room/memberStatusHint";
import type { ContextMenuItem } from "@/services/contextMenu";
import { canOpenMemberActivity } from "@/services/memberTerminal";
import type { Member } from "@/services/roomApi";

export type MemberSidebarAction =
  "external" | "interrupt" | "edit-delete" | "resume-delete" | "delete" | undefined;

export type MemberPendingPresence = "resuming" | "interrupting" | "closing";

export type MemberStatusView = {
  presence: Member["presence"] | MemberPendingPresence | "external";
  pending: boolean;
  labelKey: string;
};

export type MemberRowActionKey =
  "activity" | "interrupt" | "toggleHostingMode" | "edit" | "resume" | "closeSession" | "delete";

export type MemberRowActionDescriptor = {
  key: MemberRowActionKey;
  icon: "activity" | "stop" | "edit" | "refresh" | "power" | "trash" | "external-link" | "plug";
  buttonClass: string;
  tone?: "primary" | "destructive";
  labelKey: string;
  ariaLabelKey: string;
  disabled: boolean;
  loading?: boolean;
};

export type MemberRowActionOptions = {
  busy?: boolean;
  resumingMemberIds?: readonly string[];
  interruptingMemberIds?: readonly string[];
  closingSessionMemberIds?: readonly string[];
};

export function memberSidebarAction(member: Member): MemberSidebarAction {
  if (member.kind !== "agent" || member.deletedAt) {
    return undefined;
  }
  if (isExternalMember(member)) {
    return "external";
  }
  if (member.presence === "busy" && member.sessionId) {
    return "interrupt";
  }
  if ((member.presence === "offline" || member.presence === "unknown") && member.sessionId) {
    return "resume-delete";
  }
  if (member.presence === "offline" || member.presence === "unknown" || !member.sessionId) {
    return "delete";
  }
  if (member.presence === "available") {
    return "edit-delete";
  }
  return undefined;
}

export function resolveMemberPendingPresence(
  memberId: string,
  resumingMemberIds: readonly string[] = [],
  interruptingMemberIds: readonly string[] = [],
  closingSessionMemberIds: readonly string[] = [],
): MemberPendingPresence | undefined {
  if (resumingMemberIds.includes(memberId)) {
    return "resuming";
  }
  if (interruptingMemberIds.includes(memberId)) {
    return "interrupting";
  }
  if (closingSessionMemberIds.includes(memberId)) {
    return "closing";
  }
  return undefined;
}

export function resolveMemberStatusView(
  member: Pick<Member, "id" | "presence"> & Partial<Pick<Member, "kind" | "hostingMode">>,
  resumingMemberIds: readonly string[] = [],
  interruptingMemberIds: readonly string[] = [],
  closingSessionMemberIds: readonly string[] = [],
): MemberStatusView {
  const pending = resolveMemberPendingPresence(
    member.id,
    resumingMemberIds,
    interruptingMemberIds,
    closingSessionMemberIds,
  );
  if (!pending && isExternalMember(member)) {
    return {
      presence: "external",
      pending: false,
      labelKey: "sidebar.external",
    };
  }
  const presence = pending ?? member.presence;
  return {
    presence,
    pending: Boolean(pending),
    labelKey: pending === "closing" ? "sidebar.closingSession" : `sidebar.${presence}`,
  };
}

export function buildMemberRowActions(
  member: Member,
  options: MemberRowActionOptions = {},
): MemberRowActionDescriptor[] {
  const busy = Boolean(options.busy);
  const isResuming = options.resumingMemberIds?.includes(member.id) ?? false;
  const isInterrupting = options.interruptingMemberIds?.includes(member.id) ?? false;
  const isClosing = options.closingSessionMemberIds?.includes(member.id) ?? false;
  const external = isExternalMember(member);
  const actions: MemberRowActionDescriptor[] = [];

  if (!external && canOpenMemberActivity(member)) {
    actions.push({
      key: "activity",
      icon: "activity",
      buttonClass: "sidebar-member-activity-button",
      labelKey: "terminal.open",
      ariaLabelKey: "terminal.openMember",
      disabled: isClosing,
    });
  }

  const sidebarAction = memberSidebarAction(member);
  if (sidebarAction === "interrupt") {
    actions.push({
      key: "interrupt",
      icon: "stop",
      buttonClass: "sidebar-member-interrupt-button",
      tone: "destructive",
      labelKey: isInterrupting ? "sidebar.interrupting" : "sidebar.interrupt",
      ariaLabelKey: isInterrupting ? "sidebar.interruptingMember" : "sidebar.interruptMember",
      disabled: busy || isInterrupting,
      loading: isInterrupting,
    });
    return actions;
  }

  if (sidebarAction === "resume-delete") {
    actions.push({
      key: "resume",
      icon: "refresh",
      buttonClass: "sidebar-member-resume-button",
      tone: "primary",
      labelKey: isResuming ? "sidebar.resuming" : "sidebar.resume",
      ariaLabelKey: isResuming ? "sidebar.resumingMember" : "sidebar.resumeMember",
      disabled: busy || isResuming,
      loading: isResuming,
    });
  }

  if (sidebarAction && Boolean(member.sessionId)) {
    actions.push({
      key: "toggleHostingMode",
      icon: external ? "plug" : "external-link",
      buttonClass: "sidebar-member-hosting-mode-button",
      labelKey: external ? "sidebar.switchToManaged" : "sidebar.switchToExternal",
      ariaLabelKey: external ? "sidebar.switchToManagedMember" : "sidebar.switchToExternalMember",
      disabled: busy || isResuming || isClosing || (!external && member.presence === "busy"),
    });
  }

  if (sidebarAction) {
    actions.push({
      key: "edit",
      icon: "edit",
      buttonClass: "sidebar-member-edit-button",
      labelKey: "common.edit",
      ariaLabelKey: "details.editMember",
      disabled: busy || isResuming || isClosing,
    });
  }

  if (sidebarAction === "edit-delete" && Boolean(member.sessionId)) {
    actions.push({
      key: "closeSession",
      icon: "power",
      buttonClass: "sidebar-member-close-session-button",
      labelKey: isClosing ? "sidebar.closingSession" : "sidebar.closeSession",
      ariaLabelKey: isClosing ? "sidebar.closingSessionMember" : "sidebar.closeSessionMember",
      disabled: busy || isClosing,
      loading: isClosing,
    });
  }

  if (sidebarAction) {
    actions.push({
      key: "delete",
      icon: "trash",
      buttonClass: "sidebar-member-delete-button",
      tone: "destructive",
      labelKey: "common.delete",
      ariaLabelKey: "details.deleteMember",
      disabled: busy || isResuming || isClosing,
    });
  }

  return actions;
}

export type MemberMenuActionKey =
  "viewDetails" | "sendMessage" | "filterMessages" | "copySessionId" | MemberRowActionKey;

export type GroupMenuActionKey =
  | "viewDetails"
  | "sendMessage"
  | "addMember"
  | "closeSessions"
  | "resumeMembers"
  | "editGroup"
  | "deleteGroup";

export type SidebarMenuEntry<K extends string> =
  | {
      kind: "action";
      key: K;
      icon: AppIconName;
      labelKey: string;
      tone?: "default" | "destructive";
      disabled?: boolean;
      loading?: boolean;
    }
  | { kind: "separator" };

export type MemberMenuEntry = SidebarMenuEntry<MemberMenuActionKey>;
export type GroupMenuEntry = SidebarMenuEntry<GroupMenuActionKey>;

export type MemberMenuActionOptions = MemberRowActionOptions & {
  readonly?: boolean;
};

export type GroupMenuActionOptions = {
  kind: "root" | "group";
  readonly?: boolean;
  busy?: boolean;
  batchClosingSessions?: boolean;
  batchResuming?: boolean;
  closableCount: number;
  resumableCount: number;
};

export function buildHumanMemberMenuActions(): MemberMenuEntry[] {
  return [
    { kind: "action", key: "viewDetails", icon: "info", labelKey: "timeline.view" },
    { kind: "action", key: "filterMessages", icon: "search", labelKey: "sidebar.filterMessages" },
  ];
}

export function buildAgentMemberMenuActions(
  member: Member,
  options: MemberMenuActionOptions = {},
): MemberMenuEntry[] {
  const hasSessionId = Boolean(member.sessionId?.trim());
  if (options.readonly) {
    const readonlyEntries: MemberMenuEntry[] = [
      { kind: "action", key: "viewDetails", icon: "info", labelKey: "timeline.view" },
      { kind: "action", key: "filterMessages", icon: "search", labelKey: "sidebar.filterMessages" },
    ];
    if (hasSessionId) {
      readonlyEntries.push(
        { kind: "separator" },
        {
          kind: "action",
          key: "copySessionId",
          icon: "copy",
          labelKey: "sidebar.copySessionId",
        },
      );
    }
    return readonlyEntries;
  }

  const rowActions = buildMemberRowActions(member, options);
  const entries: MemberMenuEntry[] = [
    { kind: "action", key: "viewDetails", icon: "info", labelKey: "timeline.view" },
    { kind: "action", key: "sendMessage", icon: "chat", labelKey: "sidebar.sendMessage" },
  ];

  const primary = rowActions.filter((action) => action.key === "activity");
  const secondary = rowActions.filter(
    (action) => action.key !== "activity" && action.key !== "delete",
  );
  const deleteAction = rowActions.find((action) => action.key === "delete");

  for (const action of primary) {
    entries.push({
      kind: "action",
      key: action.key,
      icon: action.icon,
      labelKey: action.labelKey,
      tone: action.tone === "destructive" ? "destructive" : "default",
      disabled: action.disabled,
      loading: action.loading,
    });
  }

  entries.push({
    kind: "action",
    key: "filterMessages",
    icon: "search",
    labelKey: "sidebar.filterMessages",
  });

  if (secondary.length > 0 || hasSessionId) {
    entries.push({ kind: "separator" });
    for (const action of secondary) {
      entries.push({
        kind: "action",
        key: action.key,
        icon: action.icon,
        labelKey: action.labelKey,
        tone: action.tone === "destructive" ? "destructive" : "default",
        disabled: action.disabled,
        loading: action.loading,
      });
    }
    if (hasSessionId) {
      entries.push({
        kind: "action",
        key: "copySessionId",
        icon: "copy",
        labelKey: "sidebar.copySessionId",
      });
    }
  }

  if (deleteAction) {
    entries.push(
      { kind: "separator" },
      {
        kind: "action",
        key: deleteAction.key,
        icon: deleteAction.icon,
        labelKey: deleteAction.labelKey,
        tone: "destructive",
        disabled: deleteAction.disabled,
        loading: deleteAction.loading,
      },
    );
  }

  return entries;
}

export function buildGroupMenuActions(options: GroupMenuActionOptions): GroupMenuEntry[] {
  const entries: GroupMenuEntry[] = [
    { kind: "action", key: "viewDetails", icon: "info", labelKey: "timeline.view" },
  ];
  if (options.readonly) {
    return entries;
  }

  const busy = Boolean(options.busy);
  const batchClosingSessions = Boolean(options.batchClosingSessions);
  const batchResuming = Boolean(options.batchResuming);

  if (options.kind === "group") {
    entries.push({
      kind: "action",
      key: "sendMessage",
      icon: "chat",
      labelKey: "sidebar.sendMessage",
    });
  }

  entries.push(
    {
      kind: "action",
      key: "addMember",
      icon: "plus",
      labelKey: "sidebar.addMember",
      disabled: busy,
    },
    {
      kind: "action",
      key: "closeSessions",
      icon: "power",
      labelKey: batchClosingSessions ? "sidebar.closingSessions" : "sidebar.closeAllSessions",
      disabled: busy || batchClosingSessions || options.closableCount === 0,
      loading: batchClosingSessions,
    },
    {
      kind: "action",
      key: "resumeMembers",
      icon: "refresh",
      labelKey: batchResuming ? "sidebar.resumingMembers" : "sidebar.resumeOfflineMembers",
      disabled: busy || batchResuming || options.resumableCount === 0,
      loading: batchResuming,
    },
  );

  if (options.kind === "group") {
    entries.push(
      { kind: "separator" },
      {
        kind: "action",
        key: "editGroup",
        icon: "edit",
        labelKey: "groups.edit",
        disabled: busy,
      },
      {
        kind: "action",
        key: "deleteGroup",
        icon: "trash",
        labelKey: "common.delete",
        tone: "destructive",
        disabled: busy,
      },
    );
  }

  return entries;
}

export function buildSidebarContextMenuItems<K extends string>(
  entries: readonly SidebarMenuEntry<K>[],
  t: (key: string) => string,
  onAction: (key: K) => void,
): ContextMenuItem[] {
  return entries.map((entry, index) => {
    if (entry.kind === "separator") {
      return { kind: "separator", id: `sidebar-sep-${index}` };
    }
    return {
      id: entry.key,
      label: t(entry.labelKey),
      icon: entry.icon,
      tone: entry.tone,
      disabled: entry.disabled,
      loading: entry.loading,
      onSelect: () => onAction(entry.key),
    };
  });
}
