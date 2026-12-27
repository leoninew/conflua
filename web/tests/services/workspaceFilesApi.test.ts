import axios from "axios";
import type { AxiosAdapter, InternalAxiosRequestConfig } from "axios";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ApiClientError, apiClient } from "@/services/api";
import {
  buildWorkspaceRawUrl,
  fetchWorkspaceFile,
  fetchWorkspaceGitChanges,
  fetchWorkspaceGitDiff,
  fetchWorkspaceRoots,
  fetchWorkspaceTree,
  searchWorkspaceFiles,
} from "@/services/workspaceFilesApi";
import type {
  WorkspaceFileResponse,
  WorkspaceGitChangesResponse,
  WorkspaceGitDiffResponse,
  WorkspaceRootsResponse,
  WorkspaceSearchResponse,
  WorkspaceTreeResponse,
} from "@/services/workspaceFilesApi";
import { resetRemoteContextForTest, selectDesktopPeer } from "@/services/remoteContext";
import { desktopPeer } from "../fixtures/desktopPeer";

const ROOTS_FIXTURE: WorkspaceRootsResponse = {
  roomId: "room-1",
  roots: [
    {
      rootId: "main",
      kind: "main",
      label: "conflua",
      branch: "develop",
      channelId: null,
      channelName: null,
      path: "D:/repo/conflua",
      isGitRepo: true,
    },
    {
      rootId: "channel:ch-wb",
      kind: "worktree",
      label: "conflua-file-workbench",
      branch: "conflua/file-workbench",
      channelId: "ch-wb",
      channelName: "file-wb",
      path: "D:/repo/conflua-file-workbench",
      isGitRepo: true,
    },
  ],
};

const TREE_FIXTURE: WorkspaceTreeResponse = {
  rootId: "main",
  rootPath: "D:/repo/conflua",
  currentPath: "docs",
  entries: [
    {
      name: "plan",
      path: "docs/plan",
      kind: "dir",
      size: null,
      mtimeMs: null,
      hidden: false,
      ignored: false,
    },
    {
      name: "README.md",
      path: "docs/README.md",
      kind: "file",
      size: 1280,
      mtimeMs: 1700000000000,
      hidden: false,
      ignored: false,
    },
  ],
  truncated: false,
};

const SEARCH_FIXTURE: WorkspaceSearchResponse = {
  query: "middleware",
  matches: [
    {
      rootId: "channel:ch-wb",
      rootLabel: "file-wb",
      path: "src/conflua/interfaces/http/middleware.py",
      name: "middleware.py",
      directory: "src/conflua/interfaces/http",
    },
  ],
  truncated: false,
};

const FILE_FIXTURE: WorkspaceFileResponse = {
  rootId: "main",
  path: "README.md",
  content: "# Conflua\n",
  size: 10,
  mtimeMs: 1700000000000,
  isBinary: false,
  truncated: false,
  encoding: "utf-8",
  lineEnding: "lf",
  languageHint: "markdown",
};

const CHANGES_FIXTURE: WorkspaceGitChangesResponse = {
  roomId: "room-1",
  totalCount: 1,
  roots: [
    {
      rootId: "channel:ch-wb",
      rootLabel: "file-wb",
      kind: "worktree",
      channelId: "ch-wb",
      channelName: "file-wb",
      isGitRepo: true,
      branch: "conflua/file-workbench",
      headSha: "41de43a3abcd",
      files: [
        {
          path: "web/src/services/workspaceFilesApi.ts",
          oldPath: null,
          status: "A",
          insertions: 120,
          deletions: 0,
        },
      ],
      truncated: false,
    },
  ],
};

const DIFF_FIXTURE: WorkspaceGitDiffResponse = {
  rootId: "channel:ch-wb",
  path: "src/conflua/interfaces/http/middleware.py",
  oldPath: null,
  status: "M",
  languageHint: "python",
  originalExists: true,
  modifiedExists: true,
  originalContent: "a = 1\n",
  modifiedContent: "a = 2\n",
  isBinary: false,
  truncated: false,
  unifiedDiff: "@@ -1 +1 @@\n-a = 1\n+a = 2\n",
};

describe("workspaceFilesApi", () => {
  const originalAdapter = apiClient.defaults.adapter;

  beforeEach(() => {
    resetRemoteContextForTest();
  });

  afterEach(() => {
    apiClient.defaults.adapter = originalAdapter;
    resetRemoteContextForTest();
  });

  function respond(
    data: unknown,
    status = 200,
    headers: Record<string, string> = { "content-type": "application/json" },
  ) {
    const transport = vi.fn(async (config: InternalAxiosRequestConfig) => ({
      config,
      data,
      status,
      statusText: "",
      headers,
    }));
    apiClient.defaults.adapter = transport as AxiosAdapter;
    return transport;
  }

  it("fetches roots, tree, search, file, git changes, and git diff via pure GET endpoints", async () => {
    let transport = respond(ROOTS_FIXTURE);
    await expect(fetchWorkspaceRoots("room-1")).resolves.toEqual(ROOTS_FIXTURE);
    expect(transport.mock.calls[0][0].method).toBe("get");
    expect(apiClient.getUri(transport.mock.calls[0][0])).toBe("/api/room/room-1/workspace/roots");

    transport = respond(TREE_FIXTURE);
    await expect(
      fetchWorkspaceTree("room-1", {
        rootId: "channel:ch-wb",
        path: "docs",
        includeHidden: true,
        limit: 200,
      }),
    ).resolves.toEqual(TREE_FIXTURE);
    const treeUrl = new URL(apiClient.getUri(transport.mock.calls[0][0]), "https://example.test");
    expect(treeUrl.pathname).toBe("/api/room/room-1/workspace/tree");
    expect(Object.fromEntries(treeUrl.searchParams)).toEqual({
      root_id: "channel:ch-wb",
      path: "docs",
      include_hidden: "true",
      limit: "200",
    });

    transport = respond(SEARCH_FIXTURE);
    await expect(
      searchWorkspaceFiles("room-1", { query: "middleware", limit: 50 }),
    ).resolves.toEqual(SEARCH_FIXTURE);
    const searchUrl = new URL(apiClient.getUri(transport.mock.calls[0][0]), "https://example.test");
    expect(searchUrl.pathname).toBe("/api/room/room-1/workspace/search");
    expect(Object.fromEntries(searchUrl.searchParams)).toEqual({
      q: "middleware",
      limit: "50",
    });

    transport = respond(FILE_FIXTURE);
    await expect(fetchWorkspaceFile("room-1", { path: "README.md" })).resolves.toEqual(
      FILE_FIXTURE,
    );
    const fileUrl = new URL(apiClient.getUri(transport.mock.calls[0][0]), "https://example.test");
    expect(fileUrl.pathname).toBe("/api/room/room-1/workspace/file");
    expect(Object.fromEntries(fileUrl.searchParams)).toEqual({
      root_id: "main",
      path: "README.md",
    });

    transport = respond(CHANGES_FIXTURE);
    await expect(fetchWorkspaceGitChanges("room-1")).resolves.toEqual(CHANGES_FIXTURE);
    expect(apiClient.getUri(transport.mock.calls[0][0])).toBe(
      "/api/room/room-1/workspace/git/changes",
    );

    transport = respond(DIFF_FIXTURE);
    await expect(
      fetchWorkspaceGitDiff("room-1", {
        rootId: "channel:ch-wb",
        path: "src/conflua/interfaces/http/middleware.py",
      }),
    ).resolves.toEqual(DIFF_FIXTURE);
    const diffUrl = new URL(apiClient.getUri(transport.mock.calls[0][0]), "https://example.test");
    expect(diffUrl.pathname).toBe("/api/room/room-1/workspace/git/diff");
    expect(Object.fromEntries(diffUrl.searchParams)).toEqual({
      root_id: "channel:ch-wb",
      path: "src/conflua/interfaces/http/middleware.py",
    });
    expect(diffUrl.searchParams.has("scope")).toBe(false);
  });

  it("routes automatically through desktop peer remote-proxy", async () => {
    selectDesktopPeer(desktopPeer({ targetId: "peer-remote-1" }));
    const transport = respond(ROOTS_FIXTURE);

    await expect(fetchWorkspaceRoots("room/a")).resolves.toEqual(ROOTS_FIXTURE);
    expect(transport.mock.calls[0][0].url).toBe(
      "/local/remote-proxy/peer-remote-1/api/room/room%2Fa/workspace/roots",
    );
  });

  it("builds workspace raw image URLs with optional cache busting and remote proxy routing", () => {
    expect(buildWorkspaceRawUrl("room-1", "main", "docs/img/arch.png")).toBe(
      "/api/room/room-1/workspace/raw?root_id=main&path=docs%2Fimg%2Farch.png",
    );
    expect(buildWorkspaceRawUrl("room-1", "channel:ch-wb", "a.svg", 1700000001)).toBe(
      "/api/room/room-1/workspace/raw?root_id=channel%3Ach-wb&path=a.svg&v=1700000001",
    );
    expect(buildWorkspaceRawUrl("", "main", "a.png")).toBe("");
    expect(buildWorkspaceRawUrl("room-1", "main", "  ")).toBe("");

    selectDesktopPeer(desktopPeer({ targetId: "peer-remote-1" }));
    expect(buildWorkspaceRawUrl("room-1", "main", "assets/logo.png", 42)).toBe(
      "/local/remote-proxy/peer-remote-1/api/room/room-1/workspace/raw?root_id=main&path=assets%2Flogo.png&v=42",
    );
  });

  it("rejects malformed contract payloads and blank roomId", async () => {
    await expect(fetchWorkspaceRoots("  ")).rejects.toMatchObject({
      kind: "contract_mismatch",
    });

    respond({ roomId: "room-1", roots: [{ rootId: "main" }] }, 200, {
      "content-type": "application/json",
      "x-request-id": "req_bad_roots",
    });
    await expect(fetchWorkspaceRoots("room-1")).rejects.toMatchObject({
      name: "ApiClientError",
      kind: "contract_mismatch",
      requestId: "req_bad_roots",
    });

    respond({ ...CHANGES_FIXTURE, roots: [{ ...CHANGES_FIXTURE.roots[0], files: "bad" }] });
    await expect(fetchWorkspaceGitChanges("room-1")).rejects.toMatchObject({
      kind: "contract_mismatch",
    });
  });

  it("propagates backend ApiClientError code and requestId", async () => {
    apiClient.defaults.adapter = vi.fn(async (config: InternalAxiosRequestConfig) => {
      throw new axios.AxiosError("Forbidden", undefined, config, undefined, {
        config,
        data: {
          code: "workspace_path_forbidden",
          error: "Path outside root",
          requestId: "req_ws_403",
        },
        status: 403,
        statusText: "",
        headers: { "content-type": "application/json" },
      });
    }) as AxiosAdapter;

    let caught: unknown;
    try {
      await fetchWorkspaceFile("room-1", { path: "../secret" });
    } catch (error) {
      caught = error;
    }
    expect(caught).toBeInstanceOf(ApiClientError);
    expect(caught).toMatchObject({
      kind: "http_error",
      status: 403,
      code: "workspace_path_forbidden",
      requestId: "req_ws_403",
    });
  });
});
