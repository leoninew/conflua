import type { Channel } from "@/services/channelApi";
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

export type ResolvedSessionChannel = {
  id: string;
  name: string;
  isDefault: boolean;
  workspaceKind: "existing" | "worktree";
};

export function memberSessionJoinedChannels(
  member: Pick<Member, "id"> & Partial<Pick<Member, "sessionId">>,
  members: Member[],
  sessions: Session[],
  orderedChannels?: readonly Pick<Channel, "id" | "isDefault" | "workspaceKind">[],
): ResolvedSessionChannel[] {
  const sessionId =
    members.find((candidate) => candidate.id === member.id)?.sessionId ?? member.sessionId;
  if (!sessionId) {
    return [];
  }
  const joined = sessions.find((session) => session.id === sessionId)?.joinedChannels;
  if (!joined?.length) {
    return [];
  }
  const channelsById = new Map(orderedChannels?.map((channel) => [channel.id, channel]) ?? []);
  const orderIndex = new Map(orderedChannels?.map((channel, index) => [channel.id, index]) ?? []);
  const enriched = joined.map((channel, index) => {
    const known = channelsById.get(channel.id);
    return {
      item: {
        id: channel.id,
        name: channel.name,
        isDefault: channel.isDefault ?? known?.isDefault ?? false,
        workspaceKind: channel.workspaceKind ?? known?.workspaceKind ?? "existing",
      } satisfies ResolvedSessionChannel,
      index,
      order: orderIndex.get(channel.id),
    };
  });
  enriched.sort((left, right) => {
    if (left.order !== undefined && right.order !== undefined) {
      return left.order - right.order;
    }
    if (left.order !== undefined) {
      return -1;
    }
    if (right.order !== undefined) {
      return 1;
    }
    return left.index - right.index;
  });
  return enriched.map(({ item }) => item);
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
