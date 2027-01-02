import axios from "axios";
import type { RawAxiosHeaders } from "axios";
import type { MessageDescriptor } from "@/i18n";
import type { Channel } from "@/services/channelApi";
import type { ChangedMember } from "@/services/roomApi";
import {
  DEVICE_HEADER,
  activePeerId,
  captureRemoteTarget,
  resolveTargetApiUrl,
  getActiveServerDeviceId,
  getGateServerDeviceId,
  getRemoteSessionGeneration,
  isRemoteMode,
  isRemoteRevocationError,
  notifyRemoteRevoked,
  type RemoteRevocationTarget,
} from "@/services/remoteContext";
import en from "@/i18n/en";

export type ApiClientErrorKind =
  "contract_mismatch" | "http_error" | "network_error" | "timeout" | "canceled";

export type ApiClientErrorOptions = {
  code?: string;
  requestId?: string;
  retryAfter?: string;
  recovery?: string;
  status?: number;
  outcome?: string;
  phase?: string;
  unarchived?: boolean;
  sessionId?: string;
  bindings?: SessionBinding[];
  removedMember?: ChangedMember;
  groupRemovalPartial?: GroupRemovalPartial;
  channelArchivePartial?: ChannelArchivePartial;
  channelDeletionPartial?: ChannelDeletionPartial;
  roomDeletionPartial?: RoomDeletionPartial;
  gitStderr?: string;
  conflictedFiles?: string[];
};

export type SessionBinding = {
  roomId: string;
  channelId: string;
  memberId: string;
  memberName: string;
};

export type SessionCloseFailure = {
  sessionId: string;
  code: string;
  status: "rejected" | "unknown";
  bindings: SessionBinding[];
};

export type GroupRemovalPartial = {
  groupId: string;
  sessionCloseFailures: SessionCloseFailure[];
};

export type ChannelArchivePartial = {
  channelId: string;
  channel?: Channel;
  sessionCloseFailures: SessionCloseFailure[];
};

export type WorktreeCleanupFailure = {
  stage: "worktree" | "branch";
  code: string;
  message: string;
  path?: string | null;
  branch?: string | null;
};

export type ChannelDeletionPartial = {
  channelId: string;
  sessionCloseFailures: SessionCloseFailure[];
  worktreeCleanupFailure?: WorktreeCleanupFailure;
};

export type RoomDeletionPartial = {
  roomId: string;
  sessionCloseFailures: SessionCloseFailure[];
};

type ApiErrorBody = {
  code: string;
  error: string;
  requestId: string;
  recovery?: unknown;
  outcome?: unknown;
  phase?: unknown;
  unarchived?: unknown;
  sessionId?: unknown;
  bindings?: unknown;
  member?: unknown;
  groupId?: unknown;
  channelId?: unknown;
  channel?: unknown;
  roomId?: unknown;
  sessionCloseFailures?: unknown;
  worktreeCleanupFailure?: unknown;
  details?: unknown;
};

export class ApiClientError extends Error {
  readonly code: string | undefined;
  readonly kind: ApiClientErrorKind;
  readonly requestId: string | undefined;
  readonly retryAfter: string | undefined;
  readonly recovery: string | undefined;
  readonly status: number | undefined;
  readonly outcome: string | undefined;
  readonly phase: string | undefined;
  readonly unarchived: boolean | undefined;
  readonly sessionId: string | undefined;
  readonly bindings: SessionBinding[] | undefined;
  readonly removedMember: ChangedMember | undefined;
  readonly groupRemovalPartial: GroupRemovalPartial | undefined;
  readonly channelArchivePartial: ChannelArchivePartial | undefined;
  readonly channelDeletionPartial: ChannelDeletionPartial | undefined;
  readonly roomDeletionPartial: RoomDeletionPartial | undefined;
  readonly gitStderr: string | undefined;
  readonly conflictedFiles: string[] | undefined;

  constructor(message: string, kind: ApiClientErrorKind, options: ApiClientErrorOptions = {}) {
    super(message);
    this.name = "ApiClientError";
    this.kind = kind;
    this.code = options.code;
    this.requestId = options.requestId;
    this.retryAfter = options.retryAfter;
    this.recovery = options.recovery;
    this.status = options.status;
    this.outcome = options.outcome;
    this.phase = options.phase;
    this.unarchived = options.unarchived;
    this.sessionId = options.sessionId;
    this.bindings = options.bindings;
    this.removedMember = options.removedMember;
    this.groupRemovalPartial = options.groupRemovalPartial;
    this.channelArchivePartial = options.channelArchivePartial;
    this.channelDeletionPartial = options.channelDeletionPartial;
    this.roomDeletionPartial = options.roomDeletionPartial;
    this.gitStderr = options.gitStderr;
    this.conflictedFiles = options.conflictedFiles;
  }
}

export function isUnknownWrite(caught: unknown): boolean {
  return (
    !(caught instanceof ApiClientError) ||
    caught.outcome === "unknown" ||
    (caught.outcome !== "rejected" &&
      (caught.kind !== "http_error" || caught.status === undefined || caught.status >= 500))
  );
}

const MODEL_RECOVERY_CODES = new Set([
  "check_codex_cli",
  "check_antigravity_cli",
  "check_grok_cli",
  "check_grok_login",
  "check_claude_cli",
  "check_claude_login",
]);

export function describeApiError(caught: unknown, fallback: string): MessageDescriptor {
  if (caught instanceof ApiClientError) {
    const code = caught.code;
    if (
      code === "session_model_unavailable" &&
      caught.recovery &&
      MODEL_RECOVERY_CODES.has(caught.recovery)
    ) {
      return { key: `errors.${caught.recovery}`, requestId: caught.requestId };
    }
    const key = code && Object.hasOwn(en.errors, code) ? `errors.${code}` : fallback;
    return { key, requestId: caught.requestId };
  }
  return { key: fallback };
}

declare module "axios" {
  export interface AxiosRequestConfig {
    local?: boolean;
  }
}

export const HTTP_TIMEOUT_MS = {
  fast: 15_000,
  runtime: 60_000,
  batchRuntime: 120_000,
} as const;

export const apiClient = axios.create({
  timeout: HTTP_TIMEOUT_MS.fast,
  responseType: "json",
  transitional: { silentJSONParsing: false },
});

const requestRemoteTargets = new WeakMap<object, RemoteRevocationTarget>();
const businessGenerations = new WeakMap<object, number>();

apiClient.interceptors.request.use(
  (config) => {
    if (config.url?.startsWith("/api/")) {
      businessGenerations.set(config, getRemoteSessionGeneration());
      if (activePeerId.value && !config.local) {
        config.url = resolveTargetApiUrl(config.url);
        config.headers.delete(DEVICE_HEADER);
        requestRemoteTargets.set(config, captureRemoteTarget());
        return config;
      }
    }
    if (!isRemoteMode()) {
      return config;
    }
    const headers = axios.AxiosHeaders.from(config.headers);
    const explicitHeader = headers.get(DEVICE_HEADER);
    const targetServerDeviceId =
      typeof explicitHeader === "string" && explicitHeader.trim()
        ? explicitHeader.trim()
        : getActiveServerDeviceId();
    if (!targetServerDeviceId) {
      return config;
    }
    if (getGateServerDeviceId() && !headers.has(DEVICE_HEADER)) {
      headers.set(DEVICE_HEADER, targetServerDeviceId);
    }
    config.headers = headers;
    requestRemoteTargets.set(config, {
      serverDeviceId: targetServerDeviceId,
      generation: getRemoteSessionGeneration(),
    });
    return config;
  },
  undefined,
  { synchronous: true },
);

function isPairingControlUrl(url: unknown): boolean {
  return typeof url === "string" && /^(?:https?:\/\/[^/]+)?\/(gate|lan)(\/|$)/.test(url);
}

apiClient.interceptors.response.use(
  (response) => {
    const generation = businessGenerations.get(response.config);
    if (generation !== undefined && generation !== getRemoteSessionGeneration()) {
      throw new ApiClientError("Workspace changed during request.", "canceled");
    }
    if (
      response.status === 204 ||
      response.status === 205 ||
      response.config.method === "head" ||
      isJsonContentType(headerValue(response.headers, "content-type"))
    ) {
      return response;
    }

    return Promise.reject(
      new ApiClientError("Unexpected API success response.", "contract_mismatch", {
        requestId:
          headerValue(response.headers, "X-Request-Id") ??
          headerValue(response.config.headers, "X-Request-Id"),
        status: response.status,
      }),
    );
  },
  (caught: unknown) => {
    const normalized = normalizeApiError(caught);
    const requestConfig = axios.isAxiosError(caught) ? caught.config : undefined;
    const target = requestConfig ? requestRemoteTargets.get(requestConfig) : undefined;
    if (normalized.kind === "http_error" && isRemoteRevocationError(normalized)) {
      if (target && !isPairingControlUrl(requestConfig?.url)) {
        notifyRemoteRevoked(normalized.code, target);
      }
      return Promise.reject(normalized);
    }
    const generation = requestConfig ? businessGenerations.get(requestConfig) : undefined;
    if (generation !== undefined && generation !== getRemoteSessionGeneration()) {
      throw new ApiClientError("Workspace changed during request.", "canceled");
    }
    return Promise.reject(normalized);
  },
);

function normalizeApiError(caught: unknown): ApiClientError {
  if (caught instanceof ApiClientError) {
    return caught;
  }

  if (!axios.isAxiosError(caught) || !caught.response) {
    const options = {
      requestId: axios.isAxiosError(caught)
        ? headerValue(caught.config?.headers, "X-Request-Id")
        : undefined,
    };

    if (axios.isCancel(caught)) {
      return new ApiClientError("Request canceled.", "canceled", options);
    }
    if (
      axios.isAxiosError(caught) &&
      (caught.code === axios.AxiosError.ECONNABORTED || caught.code === axios.AxiosError.ETIMEDOUT)
    ) {
      return new ApiClientError("Request timed out.", "timeout", options);
    }
    return new ApiClientError("Network request failed.", "network_error", options);
  }

  const { data, headers, status } = caught.response;
  const requestId =
    headerValue(headers, "X-Request-Id") ??
    (isApiErrorBody(data) ? data.requestId : undefined) ??
    headerValue(caught.config?.headers, "X-Request-Id");

  const options = { requestId, retryAfter: headerValue(headers, "Retry-After"), status };

  if (!isJsonContentType(headerValue(headers, "content-type")) || !isApiErrorBody(data)) {
    return new ApiClientError(
      status < 400 ? "Unexpected API success response." : "Unexpected API error response.",
      "contract_mismatch",
      options,
    );
  }

  return new ApiClientError(data.error, "http_error", {
    code: data.code,
    recovery: typeof data.recovery === "string" ? data.recovery : undefined,
    outcome: typeof data.outcome === "string" ? data.outcome : undefined,
    phase: typeof data.phase === "string" ? data.phase : undefined,
    unarchived: typeof data.unarchived === "boolean" ? data.unarchived : undefined,
    sessionId: typeof data.sessionId === "string" ? data.sessionId : undefined,
    bindings: Array.isArray(data.bindings) ? data.bindings.filter(isSessionBinding) : undefined,
    removedMember: isRemovedMember(data.member) ? data.member : undefined,
    groupRemovalPartial:
      data.code === "member_group_removal_partial" &&
      data.outcome === "partial" &&
      typeof data.groupId === "string" &&
      isNonEmptySessionCloseFailures(data.sessionCloseFailures)
        ? { groupId: data.groupId, sessionCloseFailures: data.sessionCloseFailures }
        : undefined,
    channelArchivePartial:
      data.code === "channel_archive_partial" &&
      data.outcome === "partial" &&
      typeof data.channelId === "string" &&
      isNonEmptySessionCloseFailures(data.sessionCloseFailures)
        ? {
            channelId: data.channelId,
            ...(isArchivedChannel(data.channel) ? { channel: data.channel } : {}),
            sessionCloseFailures: data.sessionCloseFailures,
          }
        : undefined,
    channelDeletionPartial: parseChannelDeletionPartial(data),
    roomDeletionPartial:
      data.code === "room_delete_partial" &&
      data.outcome === "partial" &&
      typeof data.roomId === "string" &&
      isNonEmptySessionCloseFailures(data.sessionCloseFailures)
        ? { roomId: data.roomId, sessionCloseFailures: data.sessionCloseFailures }
        : undefined,
    ...(status >= 400 && status < 500 ? parseGitErrorDetails(data.details) : {}),
    ...options,
  });
}

function parseGitErrorDetails(
  value: unknown,
): Pick<ApiClientErrorOptions, "gitStderr" | "conflictedFiles"> {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return {};
  }
  const details = value as Record<string, unknown>;
  const gitStderr =
    typeof details.gitStderr === "string" && details.gitStderr.trim().length > 0
      ? details.gitStderr
      : undefined;
  const conflictedFiles = Array.isArray(details.conflictedFiles)
    ? details.conflictedFiles.filter((item): item is string => typeof item === "string")
    : undefined;
  return {
    ...(gitStderr !== undefined ? { gitStderr } : {}),
    ...(conflictedFiles !== undefined ? { conflictedFiles } : {}),
  };
}

function isArchivedChannel(value: unknown): value is Channel {
  if (!value || typeof value !== "object") {
    return false;
  }
  const channel = value as Record<string, unknown>;
  return (
    typeof channel.id === "string" &&
    typeof channel.roomId === "string" &&
    typeof channel.name === "string" &&
    channel.status === "archived"
  );
}

function isRemovedMember(value: unknown): value is ChangedMember {
  if (!value || typeof value !== "object") {
    return false;
  }
  const member = value as Record<string, unknown>;
  return (
    typeof member.id === "string" &&
    typeof member.deletedAt === "string" &&
    !!member.deletedAt &&
    (member.sessionId === null || typeof member.sessionId === "string") &&
    !!member.metadata &&
    typeof member.metadata === "object"
  );
}

function isSessionBinding(value: unknown): value is SessionBinding {
  if (!value || typeof value !== "object") {
    return false;
  }
  const binding = value as Record<string, unknown>;
  return ["roomId", "channelId", "memberId", "memberName"].every(
    (key) => typeof binding[key] === "string",
  );
}

export function isSessionCloseFailure(value: unknown): value is SessionCloseFailure {
  if (!value || typeof value !== "object") {
    return false;
  }
  const failure = value as Record<string, unknown>;
  return (
    typeof failure.sessionId === "string" &&
    typeof failure.code === "string" &&
    (failure.status === "rejected" || failure.status === "unknown") &&
    Array.isArray(failure.bindings) &&
    failure.bindings.every(isSessionBinding)
  );
}

export function isWorktreeCleanupFailure(value: unknown): value is WorktreeCleanupFailure {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return false;
  }
  const failure = value as Record<string, unknown>;
  return (
    (failure.stage === "worktree" || failure.stage === "branch") &&
    typeof failure.code === "string" &&
    failure.code.trim() !== "" &&
    typeof failure.message === "string" &&
    (failure.path === undefined || failure.path === null || typeof failure.path === "string") &&
    (failure.branch === undefined || failure.branch === null || typeof failure.branch === "string")
  );
}

function isSessionCloseFailures(value: unknown): value is SessionCloseFailure[] {
  return Array.isArray(value) && value.every(isSessionCloseFailure);
}

function isNonEmptySessionCloseFailures(value: unknown): value is SessionCloseFailure[] {
  return isSessionCloseFailures(value) && value.length > 0;
}

function parseChannelDeletionPartial(data: ApiErrorBody): ChannelDeletionPartial | undefined {
  if (
    data.code !== "channel_delete_partial" ||
    data.outcome !== "partial" ||
    typeof data.channelId !== "string"
  ) {
    return undefined;
  }
  const sessionCloseFailures =
    data.sessionCloseFailures === undefined
      ? []
      : isSessionCloseFailures(data.sessionCloseFailures)
        ? data.sessionCloseFailures
        : undefined;
  if (sessionCloseFailures === undefined) {
    return undefined;
  }
  let worktreeCleanupFailure: WorktreeCleanupFailure | undefined;
  if (data.worktreeCleanupFailure !== undefined && data.worktreeCleanupFailure !== null) {
    if (!isWorktreeCleanupFailure(data.worktreeCleanupFailure)) {
      return undefined;
    }
    worktreeCleanupFailure = data.worktreeCleanupFailure;
  }
  if (sessionCloseFailures.length === 0 && worktreeCleanupFailure === undefined) {
    return undefined;
  }
  return {
    channelId: data.channelId,
    sessionCloseFailures,
    ...(worktreeCleanupFailure ? { worktreeCleanupFailure } : {}),
  };
}

function isJsonContentType(contentType: string | undefined): boolean {
  const mediaType = contentType?.split(";", 1)[0].trim().toLowerCase();
  return mediaType === "application/json" || mediaType?.endsWith("+json") === true;
}

function headerValue(headers: unknown, name: string): string | undefined {
  const value = axios.AxiosHeaders.from(headers as RawAxiosHeaders | undefined).get(name);
  return typeof value === "string" ? value : undefined;
}

function isApiErrorBody(value: unknown): value is ApiErrorBody {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return false;
  }

  const body = value as Record<string, unknown>;
  return (
    typeof body.code === "string" &&
    body.code.trim() !== "" &&
    typeof body.error === "string" &&
    body.error.trim() !== "" &&
    typeof body.requestId === "string" &&
    body.requestId.trim() !== ""
  );
}
