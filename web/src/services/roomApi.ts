import { ApiClientError, HTTP_TIMEOUT_MS, apiClient } from "@/services/api";
import type { SessionBinding } from "@/services/api";
import type { ChannelStatus } from "@/services/channelApi";
import { DEVICE_HEADER, isValidServerDeviceId } from "@/services/remoteContext";
import type { ActivityPlanEntry, ConfluaMcpSummary } from "@/services/terminal/activityEvents";
import { roomResourcePath } from "@/domains/channel/channelRoutes";

export type AgentRuntime = "codex" | "antigravity" | "grok" | "claude";
export type RoomKind = "project" | "direct";
export type MemberHostingMode = "managed" | "external";
export type DeliveryMode = "push" | "pull";

export type Member = {
  id: string;
  kind: "human" | "agent";
  sessionId: string | null;
  groupId?: string | null;
  name: string;
  initials: string;
  presence: "available" | "busy" | "offline" | "unknown";
  activity: string;
  activitySource: string;
  observedAt: string | null;
  deletedAt: string | null;
  hostingMode?: MemberHostingMode;
  lastExternalSeenAt?: string | null;
};

export type MemberInterruptResult = {
  status: "interrupted" | "not_running";
  turnId: string | null;
};

export type SessionModelOption = {
  id: string;
  model: string;
  displayName: string;
  description: string;
  defaultReasoningEffort?: string | null;
  supportedReasoningEfforts?: string[];
  isDefault?: boolean;
  configuredReasoningEffort?: string | null;
  effectiveReasoningEffort?: string | null;
};

export type SessionModelCatalog = {
  sessionId: string;
  provider: string;
  currentModel: string | null;
  currentModelDisplayName?: string | null;
  currentReasoningEffort?: string | null;
  currentModelReasoningEfforts?: string[];
  models: SessionModelOption[];
};

export async function fetchSessionModels(
  signal: AbortSignal,
  runtime: AgentRuntime = "codex",
  options?: { all?: boolean; local?: boolean },
): Promise<SessionModelOption[]> {
  const params: { runtime?: AgentRuntime; all?: boolean } = {};
  if (runtime !== "codex") {
    params.runtime = runtime;
  }
  if (options?.all) {
    params.all = true;
  }
  const { data } = await apiClient.get<SessionModelOption[]>("/api/session/models", {
    params: Object.keys(params).length > 0 ? params : undefined,
    signal,
    timeout: HTTP_TIMEOUT_MS.runtime,
    ...(options?.local ? { local: true } : {}),
  });
  return data;
}

export async function fetchMemberModels(
  roomId: string,
  memberId: string,
  channelId: string,
): Promise<SessionModelCatalog> {
  const { data } = await apiClient.get<SessionModelCatalog>(
    roomResourcePath(roomId, channelId, `/member/${encodeURIComponent(memberId)}/model`),
    { timeout: HTTP_TIMEOUT_MS.runtime },
  );
  return data;
}

export async function updateMemberModel(
  roomId: string,
  memberId: string,
  channelId: string,
  request: { sessionId: string; model: string; reasoningEffort?: string },
): Promise<SessionModelCatalog> {
  const { data } = await apiClient.patch<SessionModelCatalog>(
    roomResourcePath(roomId, channelId, `/member/${encodeURIComponent(memberId)}/model`),
    request,
    { timeout: HTTP_TIMEOUT_MS.runtime },
  );
  return data;
}

export type Delivery = {
  id: string;
  targetMemberId: string;
  targetSessionId: string;
  clientMessageId: string;
  status: "pending" | "submitting" | "queued" | "received" | "rejected" | "unknown";
  deliveryMode?: DeliveryMode;
  deletedAt?: string | null;
  updatedAt: string;
  queuedAt: string | null;
  receivedAt: string | null;
  receivedItemId: string | null;
  receivedTurnId: string | null;
  activationAttemptedAt: string | null;
  note: string | null;
  queuedSubmissionId: string | null;
  submissionMethod?: "queue" | "steer" | "prompt" | null;
  steeredTurnId?: string | null;
  receipt: Record<string, unknown> | null;
  error: string | null;
};

export type SkillReference = {
  type: "skill";
  id: string;
  name: string;
};

export type UploadedImage = {
  id: string;
  url: string;
  markdown: string;
  mediaType: string;
  size: number;
};

export async function uploadRoomImage(
  roomId: string,
  file: File,
  signal: AbortSignal,
  channelId: string,
): Promise<UploadedImage> {
  const form = new FormData();
  form.append("file", file);
  const { data } = await apiClient.post<UploadedImage>(
    roomResourcePath(roomId, channelId, "/image"),
    form,
    { signal, timeout: HTTP_TIMEOUT_MS.runtime },
  );
  return data;
}

export type McpServerReference = {
  type: "mcp_server";
  id: string;
  name: string;
};

export type CapabilityReference = SkillReference | McpServerReference;

export type CatalogIssue = { code: string; error: string };
export type SkillOption = SkillReference & {
  displayName: string;
  description: string;
  scope: "user" | "repo" | "system" | "admin";
  source: "plugin" | "user" | "repo" | "system" | "admin";
  pluginId: string | null;
  enabled: boolean;
};
export type SkillCatalog = { skills: SkillOption[]; errors: CatalogIssue[] };

export async function fetchRoomSkills(
  roomId: string,
  forceReload = false,
  signal: AbortSignal | undefined,
  channelId: string,
  runtimes?: readonly AgentRuntime[],
): Promise<SkillCatalog> {
  const params = new URLSearchParams({ force_reload: String(forceReload) });
  for (const runtime of new Set(runtimes ?? [])) {
    params.append("runtime", runtime);
  }
  const { data } = await apiClient.get<SkillCatalog>(
    roomResourcePath(roomId, channelId, "/skills"),
    { params, signal, timeout: HTTP_TIMEOUT_MS.runtime },
  );
  return data;
}

export type MessageKind = "chat" | "system_notice";

export type DirectStepKind =
  "reasoning" | "command" | "file_change" | "mcp" | "tool" | "web_search" | "plan";

export type DirectStepStatus = "running" | "completed" | "failed";

export type DirectStepSummary = {
  itemId: string;
  kind: DirectStepKind;
  title: string;
  status: DirectStepStatus;
  detail?: string | null;
  error?: string | null;
  durationMs?: number | null;
  exitCode?: number | null;
  confluaSummary?: ConfluaMcpSummary | null;
  planEntries?: ActivityPlanEntry[];
};

export type DirectMessageMeta = {
  runtime?: string | null;
  model?: string | null;
  reasoningEffort?: string | null;
  turnId?: string | null;
  turnStatus?: string | null;
  noticeKind?: string | null;
  previousRuntime?: string | null;
  previousModel?: string | null;
  durationMs?: number | null;
  steps?: DirectStepSummary[];
};

export type RoomMessage = {
  id: string;
  publicationId: string | null;
  seq: number;
  senderId: string;
  senderName: string;
  senderChannelId?: string;
  senderChannelName?: string;
  content: string;
  capabilities?: CapabilityReference[];
  mentionedMemberIds: string[];
  mentionedGroupIds?: string[];
  groupMentions?: { groupId: string; name: string }[];
  recipientIds: string[];
  replyToMessageId: string | null;
  createdAt: string;
  deliveries: Delivery[];
  messageKind?: MessageKind;
  directMeta?: DirectMessageMeta | null;
};

export type RoomMetadata = {
  room: Room;
  groups?: MemberGroup[];
  members: Member[];
  sessions: Session[];
  eventId: number;
  summary: {
    totalMessages: number;
    queuedCount: number;
    receivedCount: number;
    pendingCount: number;
    submittingCount: number;
    rejectedCount: number;
    unknownCount: number;
  };
};

export type RoomActivity = Pick<RoomMetadata, "summary" | "eventId">;
export type MessageUpdatesQuery = Pick<MessageQuery, "memberId" | "keyword"> & {
  messageIds: string[];
  retainedIds: string[];
};

export type MessagePage = {
  messages: RoomMessage[];
  hasMore: boolean;
  nextBeforeSeq: number | null;
  hasNewer: boolean;
  nextAfterSeq?: number | null;
};

export type RoomSnapshot = RoomMetadata &
  MessagePage & {
    workingPath?: string;
    status?: ChannelStatus;
    archivedAt?: string | null;
  };
export type ChannelRoomSnapshot = RoomSnapshot & {
  channelId: string;
  workingPath: string;
};
export type ClearedRoom = {
  removedMessages: number;
  removedMembers: number;
  metadata: RoomMetadata;
};
export type MessageQueuePage = {
  messages: RoomMessage[];
  totalMessages: number;
  hasMore: boolean;
  nextBeforeSeq: number | null;
};
export type MessageQueueScope = {
  memberId?: string;
};
export type QueueRemovalResult = {
  removedMessages: number;
};
export type MessageQueueQuery = MessageQueueScope & {
  beforeSeq?: number;
  limit?: number;
};

export type MessageQuery = {
  memberId?: string;
  keyword?: string;
  senderIds?: readonly string[];
  excludeSenderIds?: readonly string[];
  recipientIds?: readonly string[];
  excludeRecipientIds?: readonly string[];
  groupIds?: readonly string[];
  excludeGroupIds?: readonly string[];
  groupNames?: readonly string[];
  excludeGroupNames?: readonly string[];
  terms?: readonly string[];
  excludeTerms?: readonly string[];
  after?: string;
  before?: string;
  seqMin?: number;
  seqMax?: number;
  hasReply?: boolean;
  hasCode?: boolean;
  hasImage?: boolean;
  beforeSeq?: number;
  afterSeq?: number;
  aroundSeq?: number;
  limit?: number;
};
export type RoomEvent = {
  eventId: number;
  kind:
    "room" | "member" | "session" | "message" | "message_deleted" | "delivery" | "clear" | "task";
  entityId: string;
  messageId: string | null;
};
export type RoomEventPage = {
  events: RoomEvent[];
  nextEventId: number;
  hasMore: boolean;
  resyncRequired: boolean;
};

export type CreateMessage = {
  publicationId: string;
  content: string;
  capabilities?: CapabilityReference[];
  mentionedMemberIds: string[];
  mentionedGroupIds?: string[];
  replyToMessageId?: string;
};

export type MessageDraft = Omit<CreateMessage, "publicationId">;

export type Room = {
  id: string;
  name: string;
  workspacePath: string;
  rawWorkspacePath: string;
  description: string;
  roomKind?: RoomKind;
  createdAt?: string | null;
  repositoryKey?: string | null;
};

export type CreateRoom = { name: string; workspacePath: string };
export type UpdateRoom = { name: string; workspacePath?: string };
export type MemberGroup = { id: string; name: string; parentGroupId: string | null };
export type SaveMemberGroup = { name: string; parentGroupId?: string | null };
export type UpdateMember = {
  name?: string;
  groupId?: string | null;
  sessionName?: string;
  targetChannelId?: string;
  hostingMode?: MemberHostingMode;
};
export type BindMember = {
  sessionId: string;
  runtime?: AgentRuntime;
  hostingMode?: MemberHostingMode;
};
export type NewMember = {
  name: string;
  groupId?: string | null;
  session:
    | { kind: "new"; model: string; runtime?: AgentRuntime; reasoningEffort?: string }
    | { kind: "existing"; id: string; runtime?: AgentRuntime; hostingMode?: MemberHostingMode };
};
export type SessionChannel = {
  id: string;
  name: string;
  isDefault?: boolean;
  workspaceKind?: "existing" | "worktree";
};
export type Session = {
  id: string;
  name: string;
  provider: string;
  runtime?: AgentRuntime;
  canRename?: boolean;
  model?: string | null;
  presence: Member["presence"];
  observedAt: string | null;
  joinedChannels?: SessionChannel[];
};
export type SessionCandidate = Session & {
  archived: boolean;
  memberId: string | null;
  joinedChannels: SessionChannel[];
  usable: boolean;
  unavailableReason: string | null;
  unavailableReasonCode?: string | null;
};
export type ChangedMember = Member & {
  channelId?: string | null;
  metadata: RoomMetadata;
};
export type MemberRemovalResult = ChangedMember & {
  sessionClose: { sessionId: string; status: "closed" | "not_found" } | null;
};
export type CodexSession = {
  id: string;
  archived: boolean;
  status: "unavailable" | "offline" | "idle" | "active" | "error";
};

function sessionPath(sessionId: string): string {
  return `/api/session/${encodeURIComponent(sessionId)}`;
}

export async function fetchCodexSession(sessionId: string): Promise<CodexSession> {
  const { data } = await apiClient.get<CodexSession>(sessionPath(sessionId), {
    timeout: HTTP_TIMEOUT_MS.runtime,
  });
  if (
    data?.id !== sessionId ||
    typeof data.archived !== "boolean" ||
    !["unavailable", "offline", "idle", "active", "error"].includes(data.status)
  ) {
    throw new ApiClientError("Invalid session status response.", "contract_mismatch");
  }
  return data;
}

export async function fetchSessionBindings(
  sessionId: string,
  signal: AbortSignal,
): Promise<SessionBinding[]> {
  const { data } = await apiClient.get<SessionBinding[]>(`${sessionPath(sessionId)}/bindings`, {
    signal,
  });
  if (!Array.isArray(data)) {
    throw new ApiClientError("Invalid session bindings response.", "contract_mismatch");
  }
  return data;
}

export async function fetchRooms(): Promise<Room[]> {
  const { data } = await apiClient.get<Room[]>("/api/room");
  return data;
}

export async function fetchRoomsForGateDevice(
  serverDeviceId: string,
  signal?: AbortSignal,
): Promise<Room[]> {
  const trimmed = serverDeviceId.trim();
  if (!isValidServerDeviceId(trimmed)) {
    throw new ApiClientError("Conflicting or invalid target device identifier.", "http_error", {
      code: "invalid_device_routing",
      status: 400,
    });
  }
  const { data } = await apiClient.get<Room[]>("/api/room", {
    headers: { [DEVICE_HEADER]: trimmed },
    signal,
    timeout: 8_000,
  });
  if (!Array.isArray(data)) {
    throw new ApiClientError("Invalid rooms response.", "contract_mismatch");
  }
  return data;
}

export async function createRoom(request: CreateRoom): Promise<Room> {
  const { data } = await apiClient.post<Room>("/api/room", request);
  return data;
}

export async function updateRoom(roomId: string, request: UpdateRoom): Promise<Room> {
  const { data } = await apiClient.patch<Room>(`/api/room/${encodeURIComponent(roomId)}`, request);
  return data;
}

export type DeleteRoomOptions = {
  closeSession?: boolean;
};

export async function deleteRoom(roomId: string, options: DeleteRoomOptions = {}): Promise<void> {
  const closeSession = options.closeSession ?? true;
  await apiClient.delete(`/api/room/${encodeURIComponent(roomId)}`, {
    params: { close_session: closeSession },
    ...(closeSession ? { timeout: HTTP_TIMEOUT_MS.batchRuntime } : {}),
  });
}

export async function clearRoom(roomId: string, channelId: string): Promise<ClearedRoom> {
  const { data } = await apiClient.post<ClearedRoom>(
    roomResourcePath(roomId, channelId, "/clear"),
    undefined,
    { timeout: HTTP_TIMEOUT_MS.runtime },
  );
  return data;
}

function hasStructuredMessageFilters(query: MessageQuery): boolean {
  return Boolean(
    query.senderIds?.length ||
    query.excludeSenderIds?.length ||
    query.recipientIds?.length ||
    query.excludeRecipientIds?.length ||
    query.groupIds?.length ||
    query.excludeGroupIds?.length ||
    query.groupNames?.length ||
    query.excludeGroupNames?.length ||
    query.terms?.length ||
    query.excludeTerms?.length ||
    query.after !== undefined ||
    query.before !== undefined ||
    query.seqMin !== undefined ||
    query.seqMax !== undefined ||
    query.hasReply !== undefined ||
    query.hasCode !== undefined ||
    query.hasImage !== undefined,
  );
}

function queryParams(query: MessageQuery) {
  if (!hasStructuredMessageFilters(query)) {
    return {
      member_id: query.memberId,
      keyword: query.keyword,
      before_seq: query.beforeSeq,
      ...(query.afterSeq !== undefined ? { after_seq: query.afterSeq } : {}),
      ...(query.aroundSeq !== undefined ? { around_seq: query.aroundSeq } : {}),
      limit: query.limit,
    };
  }
  const params = new URLSearchParams();
  const appendList = (key: string, values: readonly string[] | undefined) => {
    if (!values) {
      return;
    }
    for (const value of values) {
      params.append(key, value);
    }
  };
  if (query.memberId !== undefined) {
    params.append("member_id", query.memberId);
  }
  if (query.keyword !== undefined) {
    params.append("keyword", query.keyword);
  }
  appendList("sender_id", query.senderIds);
  appendList("exclude_sender_id", query.excludeSenderIds);
  appendList("recipient_id", query.recipientIds);
  appendList("exclude_recipient_id", query.excludeRecipientIds);
  appendList("group_id", query.groupIds);
  appendList("exclude_group_id", query.excludeGroupIds);
  appendList("group_name", query.groupNames);
  appendList("exclude_group_name", query.excludeGroupNames);
  appendList("term", query.terms);
  appendList("exclude_term", query.excludeTerms);
  if (query.after !== undefined) {
    params.append("after", query.after);
  }
  if (query.before !== undefined) {
    params.append("before", query.before);
  }
  if (query.seqMin !== undefined) {
    params.append("seq_min", String(query.seqMin));
  }
  if (query.seqMax !== undefined) {
    params.append("seq_max", String(query.seqMax));
  }
  if (query.hasReply !== undefined) {
    params.append("has_reply", String(query.hasReply));
  }
  if (query.hasCode !== undefined) {
    params.append("has_code", String(query.hasCode));
  }
  if (query.hasImage !== undefined) {
    params.append("has_image", String(query.hasImage));
  }
  if (query.beforeSeq !== undefined) {
    params.append("before_seq", String(query.beforeSeq));
  }
  if (query.afterSeq !== undefined) {
    params.append("after_seq", String(query.afterSeq));
  }
  if (query.aroundSeq !== undefined) {
    params.append("around_seq", String(query.aroundSeq));
  }
  if (query.limit !== undefined) {
    params.append("limit", String(query.limit));
  }
  return params;
}

export async function fetchRoom(
  roomId: string,
  query: MessageQuery = {},
  signal: AbortSignal | undefined,
  channelId: string,
): Promise<RoomSnapshot> {
  const { data } = await apiClient.get<RoomSnapshot>(roomResourcePath(roomId, channelId), {
    params: queryParams(query),
    signal,
  });
  return data;
}

export async function fetchRoomMessages(
  roomId: string,
  query: MessageQuery,
  signal: AbortSignal | undefined,
  channelId: string,
): Promise<MessagePage> {
  const { data } = await apiClient.get<MessagePage>(
    roomResourcePath(roomId, channelId, "/message"),
    { params: queryParams(query), signal },
  );
  return data;
}

export async function fetchRoomMessage(
  roomId: string,
  messageId: string,
  signal: AbortSignal | undefined,
  channelId: string,
): Promise<RoomMessage> {
  const { data } = await apiClient.get<RoomMessage>(
    roomResourcePath(roomId, channelId, `/message/${encodeURIComponent(messageId)}`),
    { signal },
  );
  return data;
}

export async function fetchRoomMessageUpdates(
  roomId: string,
  query: MessageUpdatesQuery,
  signal: AbortSignal | undefined,
  channelId: string,
): Promise<RoomMessage[]> {
  const { data } = await apiClient.post<RoomMessage[]>(
    roomResourcePath(roomId, channelId, "/message/updates"),
    query,
    { signal },
  );
  return data;
}

export async function fetchRoomActivity(
  roomId: string,
  signal: AbortSignal | undefined,
  channelId: string,
): Promise<RoomActivity> {
  const { data } = await apiClient.get<RoomActivity>(
    roomResourcePath(roomId, channelId, "/activity"),
    { signal },
  );
  return data;
}

export async function fetchMessageQueue(
  roomId: string,
  query: MessageQueueQuery = {},
  signal: AbortSignal | undefined,
  channelId: string,
): Promise<MessageQueuePage> {
  const { data } = await apiClient.get<MessageQueuePage>(
    roomResourcePath(roomId, channelId, "/queue"),
    {
      params: {
        member_id: query.memberId,
        before_seq: query.beforeSeq,
        limit: query.limit ?? 50,
      },
      signal,
    },
  );
  return data;
}

export async function deleteQueueMessage(
  roomId: string,
  messageId: string,
  channelId: string,
): Promise<QueueRemovalResult> {
  const { data } = await apiClient.delete<QueueRemovalResult>(
    roomResourcePath(roomId, channelId, `/queue/${encodeURIComponent(messageId)}`),
  );
  return data;
}

export async function fetchRoomMetadata(
  roomId: string,
  signal: AbortSignal | undefined,
  channelId: string,
): Promise<RoomMetadata> {
  const { data } = await apiClient.get<RoomMetadata>(
    roomResourcePath(roomId, channelId, "/metadata"),
    { signal },
  );
  return data;
}

export async function fetchRoomEvents(
  roomId: string,
  afterEventId: number,
  signal: AbortSignal | undefined,
  channelId: string,
): Promise<RoomEventPage> {
  const { data } = await apiClient.get<RoomEventPage>(
    roomResourcePath(roomId, channelId, "/event"),
    { params: { after_event_id: afterEventId }, signal },
  );
  return data;
}

export async function postRoomMessage(
  roomId: string,
  message: CreateMessage,
  channelId: string,
): Promise<RoomMessage> {
  const { data } = await apiClient.post<RoomMessage>(
    roomResourcePath(roomId, channelId, "/message"),
    message,
  );
  return data;
}

export async function deleteRoomMessage(
  roomId: string,
  messageId: string,
  channelId: string,
): Promise<void> {
  await apiClient.delete(
    roomResourcePath(roomId, channelId, `/message/${encodeURIComponent(messageId)}`),
  );
}

export async function addRoomMember(
  roomId: string,
  request: NewMember,
  channelId: string,
): Promise<ChangedMember> {
  const { data } = await apiClient.post<ChangedMember>(
    roomResourcePath(roomId, channelId, "/member/add"),
    request,
    { timeout: HTTP_TIMEOUT_MS.runtime },
  );
  if (
    !data?.id ||
    !data.sessionId ||
    (request.session.kind === "existing" && data.sessionId !== request.session.id) ||
    !data.metadata
  ) {
    throw new ApiClientError("Invalid member creation receipt.", "contract_mismatch");
  }
  return data;
}

export async function saveRoomMemberGroup(
  roomId: string,
  channelId: string,
  request: SaveMemberGroup,
  groupId?: string,
): Promise<MemberGroup> {
  if (groupId !== undefined) {
    return updateRoomMemberGroup(roomId, channelId, groupId, request);
  }
  const { data } = await apiClient.post<MemberGroup>(
    roomResourcePath(roomId, channelId, "/member/group"),
    request,
  );
  return data;
}

export async function updateRoomMemberGroup(
  roomId: string,
  channelId: string,
  groupId: string,
  request: Partial<SaveMemberGroup>,
): Promise<MemberGroup> {
  const { data } = await apiClient.patch<MemberGroup>(
    roomResourcePath(roomId, channelId, `/member/group/${encodeURIComponent(groupId)}`),
    request,
  );
  return data;
}

export async function deleteRoomMemberGroup(
  roomId: string,
  channelId: string,
  groupId: string,
): Promise<void> {
  await apiClient.delete(
    roomResourcePath(roomId, channelId, `/member/group/${encodeURIComponent(groupId)}`),
    { params: { confirm_contents: true }, timeout: HTTP_TIMEOUT_MS.batchRuntime },
  );
}

export async function fetchRoomSessions(
  roomId: string,
  signal: AbortSignal | undefined,
  channelId: string,
  runtime: AgentRuntime = "codex",
): Promise<SessionCandidate[]> {
  const { data } = await apiClient.get<SessionCandidate[]>(
    roomResourcePath(roomId, channelId, "/session"),
    {
      params: runtime !== "codex" ? { runtime } : undefined,
      signal,
      timeout: HTTP_TIMEOUT_MS.runtime,
    },
  );
  return data;
}

export async function interruptRoomMember(
  roomId: string,
  memberId: string,
  channelId: string,
): Promise<MemberInterruptResult> {
  const { data } = await apiClient.post<MemberInterruptResult>(
    roomResourcePath(roomId, channelId, `/member/${encodeURIComponent(memberId)}/interrupt`),
    undefined,
    { timeout: HTTP_TIMEOUT_MS.runtime },
  );
  return data;
}

export async function resumeRoomMember(
  roomId: string,
  memberId: string,
  channelId: string,
): Promise<ChangedMember> {
  const { data } = await apiClient.post<ChangedMember>(
    roomResourcePath(roomId, channelId, `/member/${encodeURIComponent(memberId)}/resume`),
    undefined,
    { timeout: HTTP_TIMEOUT_MS.runtime },
  );
  if (data?.id !== memberId || !data.metadata) {
    throw new ApiClientError("Invalid member resume receipt.", "contract_mismatch");
  }
  return data;
}

export async function closeRoomMemberSession(
  roomId: string,
  memberId: string,
  channelId: string,
): Promise<ChangedMember> {
  const { data } = await apiClient.post<ChangedMember>(
    roomResourcePath(roomId, channelId, `/member/${encodeURIComponent(memberId)}/close-session`),
    undefined,
    { timeout: HTTP_TIMEOUT_MS.runtime },
  );
  if (data?.id !== memberId || !data.metadata) {
    throw new ApiClientError("Invalid member close-session receipt.", "contract_mismatch");
  }
  return data;
}

export async function bindRoomMember(
  roomId: string,
  memberId: string,
  request: BindMember,
  channelId: string,
): Promise<ChangedMember> {
  const { data } = await apiClient.post<ChangedMember>(
    roomResourcePath(roomId, channelId, `/member/${encodeURIComponent(memberId)}/bind`),
    request,
    { timeout: HTTP_TIMEOUT_MS.runtime },
  );
  return data;
}

export async function updateRoomMember(
  roomId: string,
  memberId: string,
  request: UpdateMember,
  channelId: string,
): Promise<ChangedMember> {
  const { data } = await apiClient.patch<ChangedMember>(
    roomResourcePath(roomId, channelId, `/member/${encodeURIComponent(memberId)}`),
    request,
    request.sessionName !== undefined ? { timeout: HTTP_TIMEOUT_MS.runtime } : undefined,
  );
  return data;
}

export async function removeRoomMember(
  roomId: string,
  memberId: string,
  request: { closeSession: boolean; expectedSessionId?: string | null },
  channelId: string,
): Promise<MemberRemovalResult> {
  const { data } = await apiClient.post<MemberRemovalResult>(
    roomResourcePath(roomId, channelId, `/member/${encodeURIComponent(memberId)}/remove`),
    request,
    request.closeSession !== false ? { timeout: HTTP_TIMEOUT_MS.runtime } : undefined,
  );
  if (
    data?.id !== memberId ||
    !data.deletedAt ||
    !data.metadata ||
    (request.closeSession && data.sessionId
      ? data.sessionClose?.sessionId !== data.sessionId ||
        (data.sessionClose.status !== "closed" && data.sessionClose.status !== "not_found")
      : data.sessionClose !== null)
  ) {
    throw new ApiClientError("Invalid member removal receipt.", "contract_mismatch");
  }
  return data;
}
