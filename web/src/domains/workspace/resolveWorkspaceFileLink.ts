import { ApiClientError } from "@/services/api";
import {
  fetchWorkspaceFile,
  searchWorkspaceFiles,
  type WorkspaceFileResponse,
  type WorkspaceSearchMatch,
} from "@/services/workspaceFilesApi";
import { normalizeRelativePath } from "./workspacePaths";

const FALLBACK_SEARCH_LIMIT = 30;

export type ResolveWorkspaceFileLinkParams = {
  roomId: string;
  preferredRootId: string;
  path: string;
  signal?: AbortSignal;
};

export type ResolveWorkspaceFileLinkResult =
  | {
      kind: "resolved";
      rootId: string;
      path: string;
      fileData: WorkspaceFileResponse;
    }
  | {
      kind: "ambiguous";
      query: string;
      matches: WorkspaceSearchMatch[];
    }
  | {
      kind: "not_found";
      path: string;
    }
  | {
      kind: "error";
      path: string;
      error: unknown;
    };

export function isWorkspaceFileNotFoundError(error: unknown): boolean {
  if (!(error instanceof ApiClientError)) {
    return false;
  }
  return (
    error.code === "workspace_file_not_found" ||
    error.code === "workspace_root_not_found" ||
    error.code === "workspace_root_unavailable" ||
    (error.kind === "http_error" && error.status === 404)
  );
}

export function isWorkspaceRequestCanceledError(error: unknown): boolean {
  if (error instanceof ApiClientError && error.kind === "canceled") {
    return true;
  }
  return error instanceof Error && error.name === "AbortError";
}

function dedupeMatches(matches: readonly WorkspaceSearchMatch[]): WorkspaceSearchMatch[] {
  const seen = new Set<string>();
  const unique: WorkspaceSearchMatch[] = [];
  for (const match of matches) {
    const normalizedPath = normalizeRelativePath(match.path);
    const key = `${match.rootId}\0${normalizedPath.toLowerCase()}`;
    if (seen.has(key)) {
      continue;
    }
    seen.add(key);
    unique.push({
      ...match,
      path: normalizedPath,
    });
  }
  return unique;
}

export async function resolveWorkspaceFileLink(
  params: ResolveWorkspaceFileLinkParams,
): Promise<ResolveWorkspaceFileLinkResult> {
  const roomId = params.roomId.trim();
  const preferredRootId = params.preferredRootId.trim() || "main";
  const normalizedPath = normalizeRelativePath(params.path.trim());
  if (!roomId || !normalizedPath) {
    return { kind: "not_found", path: normalizedPath };
  }

  try {
    const fileData = await fetchWorkspaceFile(roomId, {
      rootId: preferredRootId,
      path: normalizedPath,
      signal: params.signal,
    });
    return {
      kind: "resolved",
      rootId: preferredRootId,
      path: normalizeRelativePath(fileData.path) || normalizedPath,
      fileData,
    };
  } catch (error) {
    if (params.signal?.aborted || isWorkspaceRequestCanceledError(error)) {
      throw error;
    }
    if (!isWorkspaceFileNotFoundError(error)) {
      return { kind: "error", path: normalizedPath, error };
    }
  }

  let searchMatches: WorkspaceSearchMatch[] = [];
  try {
    const searchResponse = await searchWorkspaceFiles(roomId, {
      query: normalizedPath,
      limit: FALLBACK_SEARCH_LIMIT,
      signal: params.signal,
    });
    searchMatches = searchResponse.matches;
  } catch (error) {
    if (params.signal?.aborted || isWorkspaceRequestCanceledError(error)) {
      throw error;
    }
    return { kind: "not_found", path: normalizedPath };
  }

  const targetLower = normalizedPath.toLowerCase();
  const suffixMatches = dedupeMatches(
    searchMatches.filter((match) => {
      const candidatePath = normalizeRelativePath(match.path).toLowerCase();
      return candidatePath === targetLower || candidatePath.endsWith(`/${targetLower}`);
    }),
  );

  if (suffixMatches.length === 0) {
    return { kind: "not_found", path: normalizedPath };
  }

  const preferredMatches = suffixMatches.filter((match) => match.rootId === preferredRootId);
  const candidates = preferredMatches.length > 0 ? preferredMatches : suffixMatches;

  if (candidates.length > 1) {
    return {
      kind: "ambiguous",
      query: normalizedPath,
      matches: candidates,
    };
  }

  const matched = candidates[0]!;
  try {
    const fileData = await fetchWorkspaceFile(roomId, {
      rootId: matched.rootId,
      path: matched.path,
      signal: params.signal,
    });
    return {
      kind: "resolved",
      rootId: matched.rootId,
      path: normalizeRelativePath(fileData.path) || matched.path,
      fileData,
    };
  } catch (error) {
    if (params.signal?.aborted || isWorkspaceRequestCanceledError(error)) {
      throw error;
    }
    if (isWorkspaceFileNotFoundError(error)) {
      return { kind: "not_found", path: normalizedPath };
    }
    return { kind: "error", path: matched.path, error };
  }
}
