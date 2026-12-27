import axios from "axios";
import type { RawAxiosHeaders } from "axios";

import { ApiClientError, apiClient } from "@/services/api";
import { resolveRemoteApiUrl } from "@/services/remoteContext";

export type WorkspaceRootKind = "main" | "worktree" | "extra";

export type WorkspaceRoot = {
  rootId: string;
  kind: WorkspaceRootKind;
  label: string;
  branch: string | null;
  channelId: string | null;
  channelName: string | null;
  path: string;
  isGitRepo: boolean;
};

export type WorkspaceRootsResponse = {
  roomId: string;
  roots: WorkspaceRoot[];
};

export type WorkspaceTreeEntry = {
  name: string;
  path: string;
  kind: "dir" | "file";
  size: number | null;
  mtimeMs: number | null;
  hidden: boolean;
  ignored: boolean;
};

export type WorkspaceTreeResponse = {
  rootId: string;
  rootPath: string;
  currentPath: string;
  entries: WorkspaceTreeEntry[];
  truncated: boolean;
};

export type WorkspaceSearchMatch = {
  rootId: string;
  rootLabel: string;
  path: string;
  name: string;
  directory: string;
};

export type WorkspaceSearchResponse = {
  query: string;
  matches: WorkspaceSearchMatch[];
  truncated: boolean;
};

export type WorkspaceFileResponse = {
  rootId: string;
  path: string;
  content: string;
  size: number;
  mtimeMs: number | null;
  isBinary: boolean;
  truncated: boolean;
  encoding: string;
  lineEnding: string;
  languageHint: string;
};

export type WorkspaceChangedFile = {
  path: string;
  oldPath: string | null;
  status: string;
  insertions: number | null;
  deletions: number | null;
};

export type WorkspaceRootChanges = {
  rootId: string;
  rootLabel: string;
  kind: WorkspaceRootKind;
  channelId: string | null;
  channelName: string | null;
  isGitRepo: boolean;
  branch: string | null;
  headSha: string | null;
  files: WorkspaceChangedFile[];
  truncated: boolean;
};

export type WorkspaceGitChangesResponse = {
  roomId: string;
  totalCount: number;
  roots: WorkspaceRootChanges[];
};

export type WorkspaceGitDiffResponse = {
  rootId: string;
  path: string;
  oldPath: string | null;
  status: string;
  languageHint: string;
  originalExists: boolean;
  modifiedExists: boolean;
  originalContent: string;
  modifiedContent: string;
  isBinary: boolean;
  truncated: boolean;
  unifiedDiff: string;
};

export type WorkspaceRequestOptions = {
  signal?: AbortSignal;
};

export type FetchWorkspaceTreeOptions = WorkspaceRequestOptions & {
  rootId?: string;
  path?: string;
  includeHidden?: boolean;
  limit?: number;
};

export type SearchWorkspaceFilesOptions = WorkspaceRequestOptions & {
  query: string;
  rootId?: string;
  limit?: number;
};

export type FetchWorkspaceFileOptions = WorkspaceRequestOptions & {
  rootId?: string;
  path: string;
};

export type FetchWorkspaceGitChangesOptions = WorkspaceRequestOptions & {
  rootId?: string;
};

export type FetchWorkspaceGitDiffOptions = WorkspaceRequestOptions & {
  rootId?: string;
  path: string;
};

function isRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === "object" && !Array.isArray(value);
}

function isNonEmptyString(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0;
}

function isNullableString(value: unknown): value is string | null {
  return value === null || typeof value === "string";
}

function isNullableFiniteNumber(value: unknown): value is number | null {
  return value === null || (typeof value === "number" && Number.isFinite(value));
}

function isFiniteNumber(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value);
}

function isRootKind(value: unknown): value is WorkspaceRootKind {
  return value === "main" || value === "worktree" || value === "extra";
}

function isWorkspaceRoot(value: unknown): value is WorkspaceRoot {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.rootId) &&
    isRootKind(value.kind) &&
    typeof value.label === "string" &&
    isNullableString(value.branch) &&
    isNullableString(value.channelId) &&
    isNullableString(value.channelName) &&
    typeof value.path === "string" &&
    typeof value.isGitRepo === "boolean"
  );
}

function isWorkspaceRootsResponse(value: unknown): value is WorkspaceRootsResponse {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.roomId) &&
    Array.isArray(value.roots) &&
    value.roots.every(isWorkspaceRoot)
  );
}

function isWorkspaceTreeEntry(value: unknown): value is WorkspaceTreeEntry {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.name) &&
    isNonEmptyString(value.path) &&
    (value.kind === "dir" || value.kind === "file") &&
    isNullableFiniteNumber(value.size) &&
    isNullableFiniteNumber(value.mtimeMs) &&
    typeof value.hidden === "boolean" &&
    typeof value.ignored === "boolean"
  );
}

function isWorkspaceTreeResponse(value: unknown): value is WorkspaceTreeResponse {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.rootId) &&
    typeof value.rootPath === "string" &&
    typeof value.currentPath === "string" &&
    Array.isArray(value.entries) &&
    value.entries.every(isWorkspaceTreeEntry) &&
    typeof value.truncated === "boolean"
  );
}

function isWorkspaceSearchMatch(value: unknown): value is WorkspaceSearchMatch {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.rootId) &&
    typeof value.rootLabel === "string" &&
    isNonEmptyString(value.path) &&
    isNonEmptyString(value.name) &&
    typeof value.directory === "string"
  );
}

function isWorkspaceSearchResponse(value: unknown): value is WorkspaceSearchResponse {
  if (!isRecord(value)) {
    return false;
  }
  return (
    typeof value.query === "string" &&
    Array.isArray(value.matches) &&
    value.matches.every(isWorkspaceSearchMatch) &&
    typeof value.truncated === "boolean"
  );
}

function isWorkspaceFileResponse(value: unknown): value is WorkspaceFileResponse {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.rootId) &&
    isNonEmptyString(value.path) &&
    typeof value.content === "string" &&
    isFiniteNumber(value.size) &&
    isNullableFiniteNumber(value.mtimeMs) &&
    typeof value.isBinary === "boolean" &&
    typeof value.truncated === "boolean" &&
    typeof value.encoding === "string" &&
    typeof value.lineEnding === "string" &&
    typeof value.languageHint === "string"
  );
}

function isWorkspaceChangedFile(value: unknown): value is WorkspaceChangedFile {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.path) &&
    isNullableString(value.oldPath) &&
    isNonEmptyString(value.status) &&
    isNullableFiniteNumber(value.insertions) &&
    isNullableFiniteNumber(value.deletions)
  );
}

function isWorkspaceRootChanges(value: unknown): value is WorkspaceRootChanges {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.rootId) &&
    typeof value.rootLabel === "string" &&
    isRootKind(value.kind) &&
    isNullableString(value.channelId) &&
    isNullableString(value.channelName) &&
    typeof value.isGitRepo === "boolean" &&
    isNullableString(value.branch) &&
    isNullableString(value.headSha) &&
    Array.isArray(value.files) &&
    value.files.every(isWorkspaceChangedFile) &&
    typeof value.truncated === "boolean"
  );
}

function isWorkspaceGitChangesResponse(value: unknown): value is WorkspaceGitChangesResponse {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.roomId) &&
    isFiniteNumber(value.totalCount) &&
    Array.isArray(value.roots) &&
    value.roots.every(isWorkspaceRootChanges)
  );
}

function isWorkspaceGitDiffResponse(value: unknown): value is WorkspaceGitDiffResponse {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.rootId) &&
    isNonEmptyString(value.path) &&
    isNullableString(value.oldPath) &&
    isNonEmptyString(value.status) &&
    typeof value.languageHint === "string" &&
    typeof value.originalExists === "boolean" &&
    typeof value.modifiedExists === "boolean" &&
    typeof value.originalContent === "string" &&
    typeof value.modifiedContent === "string" &&
    typeof value.isBinary === "boolean" &&
    typeof value.truncated === "boolean" &&
    typeof value.unifiedDiff === "string"
  );
}

function responseRequestId(headers: unknown): string | undefined {
  const value = axios.AxiosHeaders.from(headers as RawAxiosHeaders | undefined).get("X-Request-Id");
  return typeof value === "string" ? value : undefined;
}

function workspaceBaseUrl(roomId: string): string {
  const trimmed = roomId.trim();
  if (!trimmed) {
    throw new ApiClientError("Room ID is required.", "contract_mismatch");
  }
  return `/api/room/${encodeURIComponent(trimmed)}/workspace`;
}

function ensureContract<T>(
  data: unknown,
  guard: (value: unknown) => value is T,
  message: string,
  headers: unknown,
  status: number,
): T {
  if (!guard(data)) {
    throw new ApiClientError(message, "contract_mismatch", {
      requestId: responseRequestId(headers),
      status,
    });
  }
  return data;
}

export function buildWorkspaceRawUrl(
  roomId: string,
  rootId: string,
  path: string,
  cacheBust?: number | string | null,
): string {
  const trimmedRoom = roomId.trim();
  const trimmedPath = path.trim();
  if (!trimmedRoom || !trimmedPath) {
    return "";
  }
  const params = new URLSearchParams({
    root_id: rootId.trim() || "main",
    path: trimmedPath,
  });
  if (cacheBust !== undefined && cacheBust !== null) {
    const token = String(cacheBust).trim();
    if (token) {
      params.set("v", token);
    }
  }
  const raw = `/api/room/${encodeURIComponent(trimmedRoom)}/workspace/raw?${params.toString()}`;
  return resolveRemoteApiUrl(raw);
}

export async function fetchWorkspaceRoots(
  roomId: string,
  options: WorkspaceRequestOptions = {},
): Promise<WorkspaceRootsResponse> {
  const response = await apiClient.get<unknown>(`${workspaceBaseUrl(roomId)}/roots`, {
    signal: options.signal,
  });
  return ensureContract(
    response.data,
    isWorkspaceRootsResponse,
    "Unexpected workspace roots response.",
    response.headers,
    response.status,
  );
}

export async function fetchWorkspaceTree(
  roomId: string,
  options: FetchWorkspaceTreeOptions = {},
): Promise<WorkspaceTreeResponse> {
  const rootId = options.rootId?.trim() || "main";
  const path = options.path ?? "";
  const response = await apiClient.get<unknown>(`${workspaceBaseUrl(roomId)}/tree`, {
    signal: options.signal,
    params: {
      root_id: rootId,
      path,
      ...(options.includeHidden !== undefined ? { include_hidden: options.includeHidden } : {}),
      ...(options.limit !== undefined ? { limit: options.limit } : {}),
    },
  });
  return ensureContract(
    response.data,
    isWorkspaceTreeResponse,
    "Unexpected workspace tree response.",
    response.headers,
    response.status,
  );
}

export async function searchWorkspaceFiles(
  roomId: string,
  options: SearchWorkspaceFilesOptions,
): Promise<WorkspaceSearchResponse> {
  const rootId = options.rootId?.trim();
  const response = await apiClient.get<unknown>(`${workspaceBaseUrl(roomId)}/search`, {
    signal: options.signal,
    params: {
      q: options.query,
      ...(rootId ? { root_id: rootId } : {}),
      ...(options.limit !== undefined ? { limit: options.limit } : {}),
    },
  });
  return ensureContract(
    response.data,
    isWorkspaceSearchResponse,
    "Unexpected workspace search response.",
    response.headers,
    response.status,
  );
}

export async function fetchWorkspaceFile(
  roomId: string,
  options: FetchWorkspaceFileOptions,
): Promise<WorkspaceFileResponse> {
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.get<unknown>(`${workspaceBaseUrl(roomId)}/file`, {
    signal: options.signal,
    params: {
      root_id: rootId,
      path: options.path,
    },
  });
  return ensureContract(
    response.data,
    isWorkspaceFileResponse,
    "Unexpected workspace file response.",
    response.headers,
    response.status,
  );
}

export async function fetchWorkspaceGitChanges(
  roomId: string,
  options: FetchWorkspaceGitChangesOptions = {},
): Promise<WorkspaceGitChangesResponse> {
  const rootId = options.rootId?.trim();
  const response = await apiClient.get<unknown>(`${workspaceBaseUrl(roomId)}/git/changes`, {
    signal: options.signal,
    params: {
      ...(rootId ? { root_id: rootId } : {}),
    },
  });
  return ensureContract(
    response.data,
    isWorkspaceGitChangesResponse,
    "Unexpected workspace git changes response.",
    response.headers,
    response.status,
  );
}

export async function fetchWorkspaceGitDiff(
  roomId: string,
  options: FetchWorkspaceGitDiffOptions,
): Promise<WorkspaceGitDiffResponse> {
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.get<unknown>(`${workspaceBaseUrl(roomId)}/git/diff`, {
    signal: options.signal,
    params: {
      root_id: rootId,
      path: options.path,
    },
  });
  return ensureContract(
    response.data,
    isWorkspaceGitDiffResponse,
    "Unexpected workspace git diff response.",
    response.headers,
    response.status,
  );
}
