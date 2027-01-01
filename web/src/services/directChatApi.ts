import { ApiClientError, HTTP_TIMEOUT_MS, apiClient } from "@/services/api";
import {
  DEVICE_HEADER,
  activePeerId,
  captureRemoteTarget,
  getActiveServerDeviceId,
  getGateServerDeviceId,
  isRemoteMode,
  notifyRemoteRevoked,
  onRemoteInstanceChange,
  onRemoteRevoked,
  resolveTargetApiUrl,
} from "@/services/remoteContext";
import type { AgentRuntime, CapabilityReference, Member, RoomMessage } from "@/services/roomApi";
import type { ActivityPlanEntry, ConfluaMcpSummary } from "@/services/terminal/activityEvents";

export type DirectTurnStatus = "streaming" | "completed" | "cancelled" | "failed";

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

export type DirectActiveTurnSnapshot = {
  channelId: string;
  sessionId: string;
  turnId: string;
  runtime: AgentRuntime;
  model?: string | null;
  content: string;
  steps: DirectStepSummary[];
  status: DirectTurnStatus;
  startedAt: string;
  error?: string | null;
};

export type DirectChannelState = {
  roomId: string;
  channelId: string;
  runtime: AgentRuntime | null;
  model: string | null;
  reasoningEffort: string | null;
  memberId: string | null;
  sessionId: string | null;
  presence: Member["presence"] | null;
  activeTurn: DirectActiveTurnSnapshot | null;
};

export type DirectContextRef = {
  roomId: string;
  roomName: string;
  channelId: string;
  channelName: string;
};

export type SendDirectMessageRequest = {
  publicationId?: string;
  content: string;
  runtime: AgentRuntime;
  model?: string | null;
  reasoningEffort?: string | null;
  capabilities?: CapabilityReference[];
  replyToMessageId?: string | null;
  contextRef?: DirectContextRef | null;
};

export type SendDirectMessageResponse = {
  message: RoomMessage;
  noticeMessage: RoomMessage | null;
  state: DirectChannelState;
  activeTurn: DirectActiveTurnSnapshot | null;
};

export type UpdateDirectSelectionRequest = {
  runtime: AgentRuntime;
  model?: string | null;
  reasoningEffort?: string | null;
};

export type UpdateDirectSelectionResponse = DirectChannelState & {
  noticeMessage?: RoomMessage | null;
};

export type InterruptDirectTurnResponse = {
  status: "interrupted" | "not_running";
  sessionId: string | null;
  turnId: string | null;
};

export type DirectStreamStateEvent = {
  type: "direct_state";
  channelId: string;
  activeTurn: DirectActiveTurnSnapshot | null;
};

export type DirectStreamStartedEvent = {
  type: "direct_stream_started";
  channelId: string;
  sessionId: string;
  turnId: string;
  runtime: AgentRuntime;
  model?: string | null;
  status: DirectTurnStatus;
  startedAt: string;
};

export type DirectStreamDeltaEvent = {
  type: "direct_stream_delta";
  channelId: string;
  sessionId: string;
  turnId: string;
  itemId: string;
  delta: string;
  content: string;
};

export type DirectStreamStepEvent = {
  type: "direct_stream_step";
  channelId: string;
  sessionId: string;
  turnId: string;
  step: DirectStepSummary;
};

export type DirectStreamFinishedEvent = {
  type: "direct_stream_finished";
  channelId: string;
  sessionId: string;
  turnId: string;
  runtime: AgentRuntime;
  model?: string | null;
  content: string;
  steps: DirectStepSummary[];
  status: DirectTurnStatus;
  startedAt: string;
  finishedAt: string;
  durationMs?: number | null;
  messageId?: string | null;
  messageSeq?: number | null;
  error?: string | null;
};

export type DirectStreamEvent =
  | DirectStreamStateEvent
  | DirectStreamStartedEvent
  | DirectStreamDeltaEvent
  | DirectStreamStepEvent
  | DirectStreamFinishedEvent;

const DIRECT_STREAM_EVENT_TYPES = new Set<string>([
  "direct_state",
  "direct_stream_started",
  "direct_stream_delta",
  "direct_stream_step",
  "direct_stream_finished",
]);

export function isDirectStreamEvent(raw: unknown): raw is DirectStreamEvent {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
    return false;
  }
  const type = (raw as { type?: unknown }).type;
  return typeof type === "string" && DIRECT_STREAM_EVENT_TYPES.has(type);
}

function directPath(channelId: string, suffix: string): string {
  return `/api/channel/${encodeURIComponent(channelId)}/direct${suffix}`;
}

export async function fetchDirectState(
  channelId: string,
  signal?: AbortSignal,
): Promise<DirectChannelState> {
  const { data } = await apiClient.get<DirectChannelState>(directPath(channelId, "/state"), {
    signal,
    timeout: HTTP_TIMEOUT_MS.fast,
  });
  if (!data || typeof data.channelId !== "string" || typeof data.roomId !== "string") {
    throw new ApiClientError("Invalid direct chat state response.", "contract_mismatch");
  }
  return data;
}

/**
 * Sends a direct message.
 * Note: backend enforces `deny_unknown_fields`, so only allow-listed fields are serialized
 * (no `images` field; images are uploaded separately and embedded as markdown).
 */
export async function sendDirectMessage(
  channelId: string,
  request: SendDirectMessageRequest,
  signal?: AbortSignal,
): Promise<SendDirectMessageResponse> {
  const payload: {
    publicationId?: string;
    content: string;
    runtime: AgentRuntime;
    model?: string;
    reasoningEffort?: string;
    capabilities?: CapabilityReference[];
    replyToMessageId?: string;
    contextRef?: DirectContextRef;
  } = {
    content: request.content,
    runtime: request.runtime,
  };
  if (request.publicationId) {
    payload.publicationId = request.publicationId;
  }
  if (request.model) {
    payload.model = request.model;
  }
  if (request.reasoningEffort) {
    payload.reasoningEffort = request.reasoningEffort;
  }
  if (request.capabilities?.length) {
    payload.capabilities = request.capabilities;
  }
  if (request.replyToMessageId) {
    payload.replyToMessageId = request.replyToMessageId;
  }
  if (request.contextRef) {
    payload.contextRef = {
      roomId: request.contextRef.roomId,
      roomName: request.contextRef.roomName,
      channelId: request.contextRef.channelId,
      channelName: request.contextRef.channelName,
    };
  }
  const { data } = await apiClient.post<SendDirectMessageResponse>(
    directPath(channelId, "/message"),
    payload,
    { signal, timeout: HTTP_TIMEOUT_MS.runtime },
  );
  if (!data?.message?.id || !data.state) {
    throw new ApiClientError("Invalid direct message response.", "contract_mismatch");
  }
  return data;
}

export async function updateDirectSelection(
  channelId: string,
  request: UpdateDirectSelectionRequest,
  signal?: AbortSignal,
): Promise<UpdateDirectSelectionResponse> {
  const payload: {
    runtime: AgentRuntime;
    model?: string;
    reasoningEffort?: string;
  } = {
    runtime: request.runtime,
  };
  if (request.model) {
    payload.model = request.model;
  }
  if (request.reasoningEffort) {
    payload.reasoningEffort = request.reasoningEffort;
  }
  const { data } = await apiClient.patch<UpdateDirectSelectionResponse>(
    directPath(channelId, "/selection"),
    payload,
    { signal, timeout: HTTP_TIMEOUT_MS.runtime },
  );
  if (!data || typeof data.channelId !== "string" || typeof data.roomId !== "string") {
    throw new ApiClientError("Invalid direct selection response.", "contract_mismatch");
  }
  return data;
}

export async function interruptDirectTurn(
  channelId: string,
  signal?: AbortSignal,
): Promise<InterruptDirectTurnResponse> {
  const { data } = await apiClient.post<InterruptDirectTurnResponse>(
    directPath(channelId, "/interrupt"),
    undefined,
    { signal, timeout: HTTP_TIMEOUT_MS.runtime },
  );
  if (!data || (data.status !== "interrupted" && data.status !== "not_running")) {
    throw new ApiClientError("Invalid direct interrupt response.", "contract_mismatch");
  }
  return data;
}

export type DirectStreamStatus = "connecting" | "connected" | "reconnecting" | "stopped";

export type SubscribeDirectStreamOptions = {
  onEvent: (event: DirectStreamEvent) => void;
  onStatus?: (status: DirectStreamStatus) => void;
  fetchImpl?: typeof fetch;
  reconnectDelayMs?: number;
};

function parseSseBlock(rawBlock: string): DirectStreamEvent | undefined {
  let eventName = "";
  const dataLines: string[] = [];
  for (const rawLine of rawBlock.split(/\r?\n/)) {
    if (!rawLine || rawLine.startsWith(":")) {
      continue;
    }
    const colonIndex = rawLine.indexOf(":");
    const field = colonIndex === -1 ? rawLine : rawLine.slice(0, colonIndex);
    let value = colonIndex === -1 ? "" : rawLine.slice(colonIndex + 1);
    if (value.startsWith(" ")) {
      value = value.slice(1);
    }
    if (field === "event") {
      eventName = value.trim();
    } else if (field === "data") {
      dataLines.push(value);
    }
  }
  if (!dataLines.length) {
    return undefined;
  }
  let parsed: unknown;
  try {
    parsed = JSON.parse(dataLines.join("\n"));
  } catch {
    return undefined;
  }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    return undefined;
  }
  const record = parsed as Record<string, unknown>;
  const candidate =
    typeof record.type === "string" ? record : eventName ? { ...record, type: eventName } : record;
  return isDirectStreamEvent(candidate) ? candidate : undefined;
}

function buildDirectStreamRequest(): {
  urlPrefix: (channelId: string) => string;
  headers: Record<string, string>;
} {
  const headers: Record<string, string> = { Accept: "text/event-stream" };
  if (activePeerId.value) {
    return {
      urlPrefix: (channelId) => resolveTargetApiUrl(directPath(channelId, "/stream")),
      headers,
    };
  }
  if (isRemoteMode() && getGateServerDeviceId()) {
    const deviceId = getActiveServerDeviceId();
    if (deviceId) {
      headers[DEVICE_HEADER] = deviceId;
    }
  }
  return {
    urlPrefix: (channelId) => directPath(channelId, "/stream"),
    headers,
  };
}

/**
 * Subscribes to `GET /api/channel/{channelId}/direct/stream` via fetch SSE so remote Gate
 * (`X-Conflua-Device-Id`) and desktop peer proxy URLs work identically across all transports.
 */
export function subscribeDirectStream(
  channelId: string,
  options: SubscribeDirectStreamOptions,
): () => void {
  const remoteTarget = captureRemoteTarget();
  const fetchFn = options.fetchImpl ?? (typeof fetch === "function" ? fetch : undefined);
  const baseDelayMs = options.reconnectDelayMs ?? 1500;

  let stopped = false;
  let controller: AbortController | undefined;
  let reconnectTimer: ReturnType<typeof setTimeout> | undefined;
  let attempt = 0;

  function stop(): void {
    if (stopped) {
      return;
    }
    stopped = true;
    if (reconnectTimer !== undefined) {
      clearTimeout(reconnectTimer);
      reconnectTimer = undefined;
    }
    controller?.abort();
    controller = undefined;
    unsubscribeRevoked();
    unsubscribeInstanceChange();
    options.onStatus?.("stopped");
  }

  const unsubscribeRevoked = onRemoteRevoked(() => {
    stop();
  });
  const unsubscribeInstanceChange = onRemoteInstanceChange(() => {
    stop();
  });

  function scheduleReconnect(): void {
    if (stopped || reconnectTimer !== undefined) {
      return;
    }
    options.onStatus?.("reconnecting");
    const delay = Math.min(30_000, baseDelayMs * 2 ** attempt);
    attempt = Math.min(attempt + 1, 5);
    reconnectTimer = setTimeout(() => {
      reconnectTimer = undefined;
      void connect();
    }, delay);
  }

  async function connect(): Promise<void> {
    if (stopped || !fetchFn) {
      return;
    }
    const currentController = new AbortController();
    controller = currentController;
    options.onStatus?.(attempt === 0 ? "connecting" : "reconnecting");
    try {
      const { urlPrefix, headers } = buildDirectStreamRequest();
      const response = await fetchFn(urlPrefix(channelId), {
        method: "GET",
        headers,
        signal: currentController.signal,
      });
      if (stopped || currentController.signal.aborted) {
        return;
      }
      if (response.status === 401) {
        let code: "grant_revoked" | "grant_missing" = "grant_revoked";
        try {
          const body = (await response.json()) as { code?: unknown };
          if (body.code === "grant_missing") {
            code = "grant_missing";
          }
        } catch {
          // Default to grant_revoked.
        }
        stop();
        notifyRemoteRevoked(code, remoteTarget);
        return;
      }
      if (!response.ok || !response.body) {
        scheduleReconnect();
        return;
      }
      attempt = 0;
      options.onStatus?.("connected");

      const reader = response.body.getReader();
      const decoder = new TextDecoder();
      let buffer = "";
      while (!stopped && !currentController.signal.aborted) {
        const { done, value } = await reader.read();
        if (done) {
          break;
        }
        buffer += decoder.decode(value, { stream: true });
        const blocks = buffer.split(/\r?\n\r?\n/);
        buffer = blocks.pop() ?? "";
        for (const block of blocks) {
          const event = parseSseBlock(block);
          if (event) {
            options.onEvent(event);
          }
        }
      }
      if (!stopped && !currentController.signal.aborted) {
        scheduleReconnect();
      }
    } catch {
      if (!stopped && !currentController.signal.aborted) {
        scheduleReconnect();
      }
    } finally {
      if (controller === currentController) {
        controller = undefined;
      }
    }
  }

  void connect();
  return stop;
}
