import type { AgentRuntime, SessionCandidate } from "@/services/roomApi";

export function resolveSessionCandidateRuntime(
  session: Pick<SessionCandidate, "runtime">,
  activeRuntime: AgentRuntime,
): AgentRuntime {
  return session.runtime ?? activeRuntime;
}

export function isSelectableExistingSession(
  session: Pick<SessionCandidate, "usable" | "runtime" | "presence">,
  activeRuntime: AgentRuntime,
): boolean {
  if (!session.usable) {
    return false;
  }
  if (
    resolveSessionCandidateRuntime(session, activeRuntime) === "antigravity" &&
    session.presence === "offline"
  ) {
    return false;
  }
  return true;
}

export function partitionExistingSessions<
  T extends Pick<SessionCandidate, "usable" | "runtime" | "presence">,
>(sessions: readonly T[], activeRuntime: AgentRuntime): { available: T[]; unavailable: T[] } {
  const available: T[] = [];
  const unavailable: T[] = [];
  for (const session of sessions) {
    if (isSelectableExistingSession(session, activeRuntime)) {
      available.push(session);
    } else {
      unavailable.push(session);
    }
  }
  return { available, unavailable };
}

export function existingSessionStatusKey(
  session: Pick<
    SessionCandidate,
    "archived" | "usable" | "runtime" | "presence" | "unavailableReasonCode"
  >,
  activeRuntime: AgentRuntime,
): string {
  if (session.archived) {
    return "session.archived";
  }
  if (
    resolveSessionCandidateRuntime(session, activeRuntime) === "antigravity" &&
    session.presence === "offline"
  ) {
    return "sidebar.offline";
  }
  if (!session.usable) {
    if (session.unavailableReasonCode === "session_not_connected") {
      return "session.notConnected";
    }
    if (session.unavailableReasonCode === "session_error") {
      return "session.error";
    }
    return "session.unavailable";
  }
  if (session.presence === "offline") {
    return "sidebar.offline";
  }
  return session.presence === "busy" ? "session.busy" : "session.idle";
}

export function existingSessionUnavailableReasonKey(
  session: Pick<SessionCandidate, "runtime" | "presence" | "unavailableReasonCode">,
  activeRuntime: AgentRuntime,
  hasTranslation: (key: string) => boolean,
): string {
  const candidateRuntime = resolveSessionCandidateRuntime(session, activeRuntime);
  if (candidateRuntime === "antigravity" && session.presence === "offline") {
    return "session.antigravityOffline";
  }
  if (
    candidateRuntime === "antigravity" &&
    session.unavailableReasonCode === "session_not_connected"
  ) {
    return "session.antigravityNotConnected";
  }
  const key = session.unavailableReasonCode ? `session.${session.unavailableReasonCode}` : "";
  if (key && hasTranslation(key)) {
    return key;
  }
  return "session.unavailableReason";
}
