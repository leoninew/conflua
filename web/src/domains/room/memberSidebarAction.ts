import type { Member } from "@/services/roomApi";

export type MemberSidebarAction =
  "interrupt" | "edit-delete" | "resume-delete" | "delete" | undefined;

export function memberSidebarAction(member: Member): MemberSidebarAction {
  if (member.kind !== "agent" || member.deletedAt) {
    return undefined;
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
