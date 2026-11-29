import type { AgentRuntime, Member, Session } from "@/services/roomApi";
import { isAgentRuntime, RUNTIME_REGISTRY } from "@/services/runtimeRegistry";

export type MemberMarkerIcon = "user" | "bot" | AgentRuntime;

export function memberSessionName(
  member: Pick<Member, "id">,
  members: Member[],
  sessions: Session[],
): string | undefined {
  const sessionId = members.find((candidate) => candidate.id === member.id)?.sessionId;
  return sessions.find((session) => session.id === sessionId)?.name;
}

export function memberSessionModel(
  member: Pick<Member, "id">,
  members: Member[],
  sessions: Session[],
): string | undefined {
  const sessionId = members.find((candidate) => candidate.id === member.id)?.sessionId;
  return sessions.find((session) => session.id === sessionId)?.model?.trim() || undefined;
}

export function memberSessionRuntime(
  member: Pick<Member, "id"> & Partial<Pick<Member, "sessionId" | "activitySource">>,
  members: Member[],
  sessions: Session[],
): AgentRuntime | undefined {
  const record = members.find((candidate) => candidate.id === member.id);
  const sessionId = record?.sessionId ?? member.sessionId;
  const session = sessionId ? sessions.find((candidate) => candidate.id === sessionId) : undefined;
  if (isAgentRuntime(session?.runtime)) {
    return session.runtime;
  }
  const source = record?.activitySource ?? member.activitySource;
  if (isAgentRuntime(source)) {
    return source;
  }
  return undefined;
}

export function memberMarkerIcon(
  member: Partial<Pick<Member, "kind">>,
  runtime?: AgentRuntime,
): MemberMarkerIcon {
  if (member.kind === "human") {
    return "user";
  }
  if (isAgentRuntime(runtime)) {
    return RUNTIME_REGISTRY[runtime].icon;
  }
  return "bot";
}
