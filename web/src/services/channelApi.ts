import { ApiClientError, HTTP_TIMEOUT_MS, apiClient } from "@/services/api";
import type { RoomSnapshot } from "@/services/roomApi";

export type ChannelWorkspaceKind = "existing" | "worktree";
export type ChannelStatus = "active" | "archived";

export type ChannelMessageHead = { roomId: string; channelId: string; latestSeq: number };
export type ChannelMessageHeadsSummary = {
  heads: ChannelMessageHead[];
  hasActiveAgents: boolean;
};

export async function fetchChannelMessageHeadsSummary(
  signal: AbortSignal,
): Promise<ChannelMessageHeadsSummary> {
  const response = await apiClient.get<ChannelMessageHead[]>("/api/channel/message-heads", {
    signal,
  });
  const header = response.headers?.["x-conflua-active-agents"];
  return {
    heads: response.data,
    hasActiveAgents: header !== "0",
  };
}

export async function fetchChannelMessageHeads(signal: AbortSignal): Promise<ChannelMessageHead[]> {
  return (await fetchChannelMessageHeadsSummary(signal)).heads;
}

export type Channel = {
  id: string;
  roomId: string;
  name: string;
  description: string;
  workingPath: string;
  workingPathKey?: string | null;
  isDefault: boolean;
  status: ChannelStatus;
  workspaceKind: ChannelWorkspaceKind;
  branch?: string | null;
  baseCommit?: string | null;
  createdAt: string | null;
  archivedAt?: string | null;
};

export type CreateChannel = {
  name: string;
  description: string;
  channelId: string;
  useWorktree: boolean;
  worktreeName?: string;
};

export type UpdateChannel = Pick<Channel, "name" | "description">;

export type ChannelSnapshot = RoomSnapshot & {
  channelId: string;
  workingPath: string;
};

function channelBase(roomId: string): string {
  return `/api/room/${encodeURIComponent(roomId)}/channel`;
}

function channelPath(channelId: string): string {
  return `/api/channel/${encodeURIComponent(channelId)}`;
}

export type ChannelListQuery = {
  status?: ChannelStatus | "all";
  keyword?: string;
  limit?: number;
  signal?: AbortSignal;
};

export type ArchivedChannelsPage = {
  channels: Channel[];
  total: number;
};

export async function fetchChannels(
  roomId: string,
  { status, keyword, limit, signal }: ChannelListQuery = {},
): Promise<Channel[]> {
  const { data } = await apiClient.get<Channel[]>(channelBase(roomId), {
    params: {
      ...(status !== undefined ? { status } : {}),
      ...(keyword ? { keyword } : {}),
      ...(limit !== undefined ? { limit } : {}),
    },
    signal,
  });
  return data;
}

export async function fetchArchivedChannels(
  roomId: string,
  { keyword, limit = 5, signal }: Omit<ChannelListQuery, "status"> = {},
): Promise<ArchivedChannelsPage> {
  const response = await apiClient.get<Channel[]>(channelBase(roomId), {
    params: {
      status: "archived",
      ...(keyword ? { keyword } : {}),
      limit,
    },
    signal,
  });
  const header = response.headers?.["x-conflua-total-count"];
  const parsed = typeof header === "string" ? Number.parseInt(header, 10) : Number.NaN;
  return {
    channels: response.data,
    total: Number.isFinite(parsed) && parsed >= 0 ? parsed : response.data.length,
  };
}

export async function createChannel(roomId: string, request: CreateChannel): Promise<Channel> {
  const { data } = await apiClient.post<Channel>(
    channelBase(roomId),
    request,
    request.useWorktree ? { timeout: HTTP_TIMEOUT_MS.runtime } : undefined,
  );
  return data;
}

export async function issueChannelId(roomId: string): Promise<string> {
  const { data } = await apiClient.post<{ channelId: string }>(`${channelBase(roomId)}/issue-id`);
  if (typeof data?.channelId !== "string" || !data.channelId) {
    throw new ApiClientError("Missing issued channel ID.", "contract_mismatch");
  }
  return data.channelId;
}

export async function fetchChannel(
  _roomId: string,
  channelId: string,
  signal?: AbortSignal,
): Promise<Channel> {
  const { data } = await apiClient.get<Channel>(channelPath(channelId), { signal });
  return data;
}

export async function deleteChannel(_roomId: string, channelId: string): Promise<void> {
  await apiClient.delete(channelPath(channelId));
}

export async function unarchiveChannel(
  _roomId: string,
  channelId: string,
  options: { name?: string } = {},
): Promise<Channel> {
  const { data } = await apiClient.post<Channel>(`${channelPath(channelId)}/unarchive`, options);
  return data;
}

export type ArchiveChannelOptions = {
  closeSession?: boolean;
};

export async function archiveChannel(
  _roomId: string,
  channelId: string,
  name: string,
  options: ArchiveChannelOptions = {},
): Promise<Channel> {
  const { data } = await apiClient.post<Channel>(
    `${channelPath(channelId)}/archive`,
    {
      name,
      ...(options.closeSession !== undefined ? { closeSession: options.closeSession } : {}),
    },
    (options.closeSession ?? true) ? { timeout: HTTP_TIMEOUT_MS.batchRuntime } : undefined,
  );
  return data;
}

export async function updateChannel(
  _roomId: string,
  channelId: string,
  request: UpdateChannel,
): Promise<Channel> {
  const { data } = await apiClient.patch<Channel>(channelPath(channelId), request);
  return data;
}
