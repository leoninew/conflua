import axios from "axios";
import type { RawAxiosHeaders } from "axios";

import { ApiClientError, apiClient } from "@/services/api";

export type DirectoryRoot = {
  name: string;
  path: string;
};

export type DirectoryEntry = {
  name: string;
  path: string;
  hidden: boolean;
};

export type DirectoryListing = {
  currentPath: string;
  rawCurrentPath: string;
  parentPath: string | null;
  homePath: string;
  roots: DirectoryRoot[];
  entries: DirectoryEntry[];
  truncated: boolean;
  fallbackFrom: string | null;
};

export type FetchDirectoriesOptions = {
  path?: string;
  includeHidden?: boolean;
  limit?: number;
  signal?: AbortSignal;
};

function isNonEmptyString(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === "object" && !Array.isArray(value);
}

function isDirectoryRoot(value: unknown): value is DirectoryRoot {
  if (!isRecord(value)) {
    return false;
  }
  return isNonEmptyString(value.name) && isNonEmptyString(value.path);
}

function isDirectoryEntry(value: unknown): value is DirectoryEntry {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.name) &&
    isNonEmptyString(value.path) &&
    typeof value.hidden === "boolean"
  );
}

function isDirectoryListing(value: unknown): value is DirectoryListing {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.currentPath) &&
    isNonEmptyString(value.rawCurrentPath) &&
    (value.parentPath === null || isNonEmptyString(value.parentPath)) &&
    isNonEmptyString(value.homePath) &&
    Array.isArray(value.roots) &&
    value.roots.every(isDirectoryRoot) &&
    Array.isArray(value.entries) &&
    value.entries.every(isDirectoryEntry) &&
    typeof value.truncated === "boolean" &&
    (value.fallbackFrom === null || isNonEmptyString(value.fallbackFrom))
  );
}

function responseRequestId(headers: unknown): string | undefined {
  const value = axios.AxiosHeaders.from(headers as RawAxiosHeaders | undefined).get("X-Request-Id");
  return typeof value === "string" ? value : undefined;
}

export async function fetchDirectories(
  options: FetchDirectoriesOptions = {},
): Promise<DirectoryListing> {
  const trimmedPath = options.path?.trim();
  const response = await apiClient.get<unknown>("/api/filesystem/directories", {
    signal: options.signal,
    params: {
      ...(trimmedPath ? { path: trimmedPath } : {}),
      ...(options.includeHidden !== undefined ? { include_hidden: options.includeHidden } : {}),
      ...(options.limit !== undefined ? { limit: options.limit } : {}),
    },
  });

  if (!isDirectoryListing(response.data)) {
    throw new ApiClientError("Unexpected directory listing response.", "contract_mismatch", {
      requestId: responseRequestId(response.headers),
      status: response.status,
    });
  }

  return response.data;
}
