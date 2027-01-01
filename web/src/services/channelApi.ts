import { ApiClientError, HTTP_TIMEOUT_MS, apiClient } from "@/services/api";
import type { RoomSnapshot } from "@/services/roomApi";

export type ChannelWorkspaceKind = "existing" | "worktree";
export type ChannelStatus = "active" | "archived";

export type ChannelMessageHead = {
  roomId: string;
  channelId: string;
  latestSeq: number;
  seenSeq?: number;
};
export type ChannelMessageHeadsSummary = {
  heads: ChannelMessageHead[];
  hasActiveAgents: boolean;
};

export type ReadCursorUpdate = {
  roomId: string;
  channelId: string;
  seenSeq: number;
};

type PatchReadCursorsResponse = {
  updated: ReadCursorUpdate[];
};

const MAX_READ_CURSOR_BATCH = 2000;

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

export async function patchChannelReadCursors(
  cursors: ReadCursorUpdate[],
): Promise<ReadCursorUpdate[]> {
  if (!cursors.length) {
    return [];
  }
  if (cursors.length <= MAX_READ_CURSOR_BATCH) {
    const { data } = await apiClient.patch<PatchReadCursorsResponse>("/api/channel/read-cursors", {
      cursors,
    });
    return data.updated;
  }
  const updated: ReadCursorUpdate[] = [];
  for (let offset = 0; offset < cursors.length; offset += MAX_READ_CURSOR_BATCH) {
    const batch = cursors.slice(offset, offset + MAX_READ_CURSOR_BATCH);
    const { data } = await apiClient.patch<PatchReadCursorsResponse>("/api/channel/read-cursors", {
      cursors: batch,
    });
    updated.push(...data.updated);
  }
  return updated;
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
  baseBranch?: string | null;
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
  baseBranch?: string;
};

export type WorktreeContextErrorCode =
  | "worktree_git_unavailable"
  | "worktree_repository_root_required"
  | "worktree_git_failed"
  | "worktree_not_supported";

export type RoomWorktreeContext = {
  isGitRepo: boolean;
  isRepositoryRoot: boolean;
  currentBranch: string | null;
  headCommit: string | null;
  headShortCommit: string | null;
  branches: string[];
  errorCode: WorktreeContextErrorCode | null;
};

export type WorktreeBlockReason =
  | "worktree_dirty"
  | "worktree_identity_mismatch"
  | "worktree_git_unavailable"
  | "worktree_git_failed";

export type WorktreeBranchBlockReason =
  | "worktree_branch_missing"
  | "worktree_branch_switched"
  | "worktree_branch_in_use"
  | "worktree_git_unavailable"
  | "worktree_git_failed";

export type WorktreeRemovalPreview = {
  channelId: string;
  workingPath: string;
  branch: string | null;
  baseBranch: string | null;
  baseCommit: string | null;
  directoryExists: boolean;
  isValidWorktree: boolean;
  isDirty: boolean;
  uncommittedChangesCount: number;
  currentBranch: string | null;
  branchMatchesChannel: boolean;
  branchExists: boolean;
  branchCheckedOutElsewhere: boolean;
  unmergedCommitCount: number;
  isBranchMergedOrUnchanged: boolean;
  canRemoveWorktree: boolean;
  worktreeBlockReason: WorktreeBlockReason | null;
  canDeleteBranch: boolean;
  requiresForceDeleteBranch: boolean;
  branchBlockReason: WorktreeBranchBlockReason | null;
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
  offset?: number;
  signal?: AbortSignal;
};

export type ChannelPage = {
  channels: Channel[];
  total: number;
};

export type ArchivedChannelsPage = ChannelPage;

export async function fetchChannels(
  roomId: string,
  { status, keyword, limit, offset, signal }: ChannelListQuery = {},
): Promise<Channel[]> {
  const { data } = await apiClient.get<ChannelPage>(channelBase(roomId), {
    params: {
      ...(status !== undefined ? { status } : {}),
      ...(keyword ? { keyword } : {}),
      ...(limit !== undefined ? { limit } : {}),
      ...(offset !== undefined ? { offset } : {}),
    },
    signal,
  });
  return data.channels;
}

export async function fetchArchivedChannels(
  roomId: string,
  { keyword, limit = 5, offset, signal }: Omit<ChannelListQuery, "status"> = {},
): Promise<ArchivedChannelsPage> {
  const { data } = await apiClient.get<ArchivedChannelsPage>(channelBase(roomId), {
    params: {
      status: "archived",
      ...(keyword ? { keyword } : {}),
      limit,
      ...(offset !== undefined ? { offset } : {}),
    },
    signal,
  });
  return data;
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

export async function fetchRoomWorktreeContext(
  roomId: string,
  signal?: AbortSignal,
): Promise<RoomWorktreeContext> {
  const { data } = await apiClient.get<RoomWorktreeContext>(
    `/api/room/${encodeURIComponent(roomId)}/worktree-context`,
    { signal },
  );
  return data;
}

export async function fetchWorktreeRemovalPreview(
  channelId: string,
  signal?: AbortSignal,
): Promise<WorktreeRemovalPreview> {
  const { data } = await apiClient.get<WorktreeRemovalPreview>(
    `${channelPath(channelId)}/worktree-removal-preview`,
    { signal },
  );
  return data;
}

export type DeleteChannelOptions = {
  closeSession?: boolean;
  removeWorktree?: boolean;
  deleteBranch?: boolean;
  forceDeleteBranch?: boolean;
};

export async function deleteChannel(
  _roomId: string,
  channelId: string,
  options: DeleteChannelOptions = {},
): Promise<void> {
  const closeSession = options.closeSession ?? true;
  const removeWorktree = options.removeWorktree ?? false;
  await apiClient.delete(channelPath(channelId), {
    params: {
      close_session: closeSession,
      ...(options.removeWorktree !== undefined ? { remove_worktree: options.removeWorktree } : {}),
      ...(options.deleteBranch !== undefined ? { delete_branch: options.deleteBranch } : {}),
      ...(options.forceDeleteBranch !== undefined
        ? { force_delete_branch: options.forceDeleteBranch }
        : {}),
    },
    ...(closeSession || removeWorktree ? { timeout: HTTP_TIMEOUT_MS.batchRuntime } : {}),
  });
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
