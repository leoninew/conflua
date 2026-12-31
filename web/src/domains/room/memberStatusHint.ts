import type { Member, MemberHostingMode } from "@/services/roomApi";

export type MemberStatusHintTarget = Pick<Member, "kind" | "presence" | "activity" | "sessionId"> &
  Partial<Pick<Member, "hostingMode" | "lastExternalSeenAt">>;

export function resolveMemberHostingMode(
  member: Partial<Pick<Member, "hostingMode">> | null | undefined,
): MemberHostingMode {
  return member?.hostingMode === "external" ? "external" : "managed";
}

export function isExternalMember(
  member: Partial<Pick<Member, "hostingMode">> | null | undefined,
): boolean {
  return resolveMemberHostingMode(member) === "external";
}

export function isUnboundAgentMember(
  member: Pick<Member, "kind" | "presence" | "sessionId"> & Partial<Pick<Member, "hostingMode">>,
): boolean {
  return (
    member.kind === "agent" &&
    !isExternalMember(member) &&
    !member.sessionId &&
    member.presence === "unknown"
  );
}

export function resolveMemberStatusHintKey(member: MemberStatusHintTarget): string | undefined {
  if (member.kind !== "agent") {
    return undefined;
  }
  if (isExternalMember(member)) {
    return "member.statusHint.external";
  }
  if (member.presence !== "unknown") {
    return undefined;
  }
  const activity = member.activity.trim();
  if (!member.sessionId || activity.includes("未绑定")) {
    return "member.statusHint.unbound";
  }
  if (activity.includes("Codex 会话已不存在") || activity.includes("不存在该会话")) {
    return "member.statusHint.codexSessionMissing";
  }
  if (activity.includes("会话状态异常")) {
    return "member.statusHint.sessionError";
  }
  if (activity.includes("会话已归档")) {
    return "member.statusHint.sessionArchived";
  }
  if (
    activity.includes("未接入当前消息通道") ||
    activity.includes("未能核验原会话的当前接入状态")
  ) {
    return "member.statusHint.codexNotConnected";
  }
  return undefined;
}

export function resolveMemberStatusHint(
  member: MemberStatusHintTarget,
  t: (key: string) => string,
): string | undefined {
  if (member.kind !== "agent") {
    return undefined;
  }
  if (isExternalMember(member)) {
    return t("member.statusHint.external");
  }
  if (member.presence !== "unknown") {
    return undefined;
  }
  const key = resolveMemberStatusHintKey(member);
  if (key) {
    return t(key);
  }
  const raw = member.activity.trim();
  return raw || undefined;
}
