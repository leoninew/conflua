import { isExternalMember } from "@/domains/room/memberStatusHint";
import { canOpenMemberTerminal } from "@/services/memberTerminal";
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
  "terminal" | "interrupt" | "toggleHostingMode" | "edit" | "resume" | "closeSession" | "delete";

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

  if (!external && canOpenMemberTerminal(member)) {
    actions.push({
      key: "terminal",
      icon: "activity",
      buttonClass: "sidebar-member-terminal-button",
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
