import { memberSessionRuntime } from "@/domains/room/memberSessionName";
import type { AgentRuntime, Member, Session } from "@/services/roomApi";

export function normalizeSkillTargetRuntimes(
  runtimes: readonly AgentRuntime[] | undefined,
): AgentRuntime[] {
  if (!runtimes?.length) {
    return [];
  }
  return [...new Set(runtimes)].sort();
}

export function resolveSkillTargetRuntimes(
  members: readonly Member[],
  sessions: readonly Session[],
  recipientIds: readonly string[],
): AgentRuntime[] {
  const activeAgents = members.filter((member) => member.kind === "agent" && !member.deletedAt);
  if (!activeAgents.length) {
    return [];
  }
  const selectedIds = recipientIds.length > 0 ? new Set(recipientIds) : undefined;
  const targets = selectedIds
    ? activeAgents.filter((member) => selectedIds.has(member.id))
    : activeAgents;
  const memberList = members as Member[];
  const sessionList = sessions as Session[];
  const runtimes: AgentRuntime[] = [];
  for (const member of targets) {
    const runtime = memberSessionRuntime(member, memberList, sessionList);
    if (runtime) {
      runtimes.push(runtime);
    }
  }
  return normalizeSkillTargetRuntimes(runtimes);
}
