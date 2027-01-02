import axios from "axios";
import type { AxiosAdapter, InternalAxiosRequestConfig } from "axios";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ApiClientError, HTTP_TIMEOUT_MS, apiClient } from "@/services/api";
import {
  WORKSPACE_GIT_COMPARE_WORKING,
  buildWorkspaceRawUrl,
  fetchWorkspaceFile,
  fetchWorkspaceGitChanges,
  fetchWorkspaceGitCommitDetail,
  fetchWorkspaceGitCommitDiff,
  fetchWorkspaceGitCommitFile,
  fetchWorkspaceGitCompare,
  fetchWorkspaceGitCompareDiff,
  fetchWorkspaceGitDiff,
  fetchWorkspaceGitLog,
  fetchWorkspaceGitRefs,
  fetchWorkspaceGitRemotes,
  fetchWorkspaceGitStashDetail,
  fetchWorkspaceGitStashDiff,
  fetchWorkspaceGitStashes,
  fetchWorkspaceGitTagDetail,
  fetchWorkspaceRoots,
  fetchWorkspaceTree,
  postWorkspaceGitAbort,
  postWorkspaceGitCheckout,
  postWorkspaceGitCherryPick,
  postWorkspaceGitCommit,
  postWorkspaceGitContinue,
  postWorkspaceGitCreateBranch,
  postWorkspaceGitCreateTag,
  postWorkspaceGitDeleteBranch,
  postWorkspaceGitDeleteRemoteBranch,
  postWorkspaceGitDeleteTag,
  postWorkspaceGitDiscard,
  postWorkspaceGitFetch,
  postWorkspaceGitMerge,
  postWorkspaceGitPull,
  postWorkspaceGitPush,
  postWorkspaceGitPushBranch,
  postWorkspaceGitPushTag,
  postWorkspaceGitRebase,
  postWorkspaceGitRenameBranch,
  postWorkspaceGitReset,
  postWorkspaceGitRevert,
  postWorkspaceGitStage,
  postWorkspaceGitStashApply,
  postWorkspaceGitStashBranch,
  postWorkspaceGitStashDrop,
  postWorkspaceGitStashPop,
  postWorkspaceGitStashPush,
  postWorkspaceGitUnstage,
  searchWorkspaceFiles,
} from "@/services/workspaceFilesApi";
import type {
  WorkspaceFileResponse,
  WorkspaceGitChangesResponse,
  WorkspaceGitCommitDetailResponse,
  WorkspaceGitCommitDiffResponse,
  WorkspaceGitCommitFileResponse,
  WorkspaceGitCompareDiffResponse,
  WorkspaceGitCompareResponse,
  WorkspaceGitDiffResponse,
  WorkspaceGitLogResponse,
  WorkspaceGitRefsResponse,
  WorkspaceGitRemotesResponse,
  WorkspaceGitStashDetailResponse,
  WorkspaceGitStashDiffResponse,
  WorkspaceGitStashesResponse,
  WorkspaceGitTagDetailResponse,
  WorkspaceGitWriteResult,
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

const GIT_REFS_FIXTURE: WorkspaceGitRefsResponse = {
  rootId: "channel:ch-wb",
  headBranch: "conflua/git-graph",
  headSha: "d571d62c0123456789abcdef0123456789abcdef",
  isDetached: false,
  refs: [
    {
      name: "conflua/git-graph",
      fullName: "refs/heads/conflua/git-graph",
      kind: "local",
      commitSha: "d571d62c0123456789abcdef0123456789abcdef",
      isHead: true,
      upstream: null,
      remote: null,
    },
    {
      name: "origin/develop",
      fullName: "refs/remotes/origin/develop",
      kind: "remote",
      commitSha: "5f88f5900123456789abcdef0123456789abcdef",
      isHead: false,
      upstream: null,
      remote: "origin",
    },
    {
      name: "v1.0.0",
      fullName: "refs/tags/v1.0.0",
      kind: "tag",
      commitSha: "5f88f5900123456789abcdef0123456789abcdef",
      isHead: false,
      upstream: null,
      remote: null,
    },
  ],
};

const GIT_LOG_FIXTURE: WorkspaceGitLogResponse = {
  rootId: "channel:ch-wb",
  headSha: "d571d62c0123456789abcdef0123456789abcdef",
  headBranch: "conflua/git-graph",
  isDetached: false,
  commits: [
    {
      sha: "d571d62c0123456789abcdef0123456789abcdef",
      shortSha: "d571d62c",
      parents: ["5f88f5900123456789abcdef0123456789abcdef"],
      subject: "refactor(gate): simplify admin overview UI",
      authorName: "Leon",
      authorEmail: "leon@example.com",
      authoredAt: "2027-01-01T12:00:00+08:00",
      committerName: "Leon",
      committerEmail: "leon@example.com",
      committedAt: "2027-01-01T12:00:00+08:00",
      refs: [
        {
          name: "conflua/git-graph",
          fullName: "refs/heads/conflua/git-graph",
          kind: "local",
          isHead: true,
          remote: null,
        },
      ],
      isHead: true,
    },
  ],
  hasMore: true,
  nextSkip: 100,
};

const GIT_COMMIT_DETAIL_FIXTURE: WorkspaceGitCommitDetailResponse = {
  rootId: "channel:ch-wb",
  sha: "d571d62c0123456789abcdef0123456789abcdef",
  shortSha: "d571d62c",
  parents: ["5f88f5900123456789abcdef0123456789abcdef"],
  subject: "refactor(gate): simplify admin overview UI",
  body: "Optional commit message body",
  authorName: "Leon",
  authorEmail: "leon@example.com",
  authoredAt: "2027-01-01T12:00:00+08:00",
  committerName: "Leon",
  committerEmail: "leon@example.com",
  committedAt: "2027-01-01T12:00:00+08:00",
  refs: [],
  isHead: true,
  files: [
    {
      path: "web/src/services/workspaceFilesApi.ts",
      oldPath: null,
      status: "M",
      insertions: 12,
      deletions: 4,
      isBinary: false,
    },
    {
      path: "assets/logo.png",
      oldPath: null,
      status: "A",
      insertions: null,
      deletions: null,
      isBinary: true,
    },
  ],
  totalFiles: 2,
  truncated: false,
  stats: {
    insertions: 12,
    deletions: 4,
  },
};

const GIT_COMMIT_DIFF_FIXTURE: WorkspaceGitCommitDiffResponse = {
  rootId: "channel:ch-wb",
  sha: "d571d62c0123456789abcdef0123456789abcdef",
  parentSha: "5f88f5900123456789abcdef0123456789abcdef",
  path: "web/src/services/workspaceFilesApi.ts",
  oldPath: "web/src/services/oldWorkspaceFilesApi.ts",
  status: "R",
  languageHint: "typescript",
  originalExists: true,
  modifiedExists: true,
  originalContent: "export const a = 1;\n",
  modifiedContent: "export const a = 2;\n",
  isBinary: false,
  truncated: false,
  unifiedDiff: "@@ -1 +1 @@\n-export const a = 1;\n+export const a = 2;\n",
};

const GIT_COMMIT_FILE_FIXTURE: WorkspaceGitCommitFileResponse = {
  rootId: "main",
  sha: "d571d62c0123456789abcdef0123456789abcdef",
  shortSha: "d571d62c",
  path: "crates/conflua-workspace/src/git.rs",
  content: "pub fn ok() {}\n",
  size: 15,
  isBinary: false,
  truncated: false,
  encoding: "utf-8",
  lineEnding: "lf",
  languageHint: "rust",
};

const GIT_COMPARE_FIXTURE: WorkspaceGitCompareResponse = {
  rootId: "main",
  baseSha: "5f88f5900123456789abcdef0123456789abcdef",
  headSha: "d571d62c0123456789abcdef0123456789abcdef",
  headIsWorking: false,
  baseCommit: {
    ...GIT_LOG_FIXTURE.commits[0]!,
    sha: "5f88f5900123456789abcdef0123456789abcdef",
    shortSha: "5f88f590",
    isHead: false,
    refs: [],
  },
  headCommit: GIT_LOG_FIXTURE.commits[0]!,
  files: [
    {
      path: "web/src/services/workspaceFilesApi.ts",
      oldPath: null,
      status: "M",
      insertions: 18,
      deletions: 3,
      isBinary: false,
    },
  ],
  totalFiles: 1,
  truncated: false,
  stats: { insertions: 18, deletions: 3 },
};

const GIT_COMPARE_DIFF_FIXTURE: WorkspaceGitCompareDiffResponse = {
  rootId: "main",
  baseSha: "5f88f5900123456789abcdef0123456789abcdef",
  headSha: "d571d62c0123456789abcdef0123456789abcdef",
  headIsWorking: false,
  path: "web/src/services/workspaceFilesApi.ts",
  oldPath: "web/src/services/old.ts",
  status: "R",
  languageHint: "typescript",
  originalExists: true,
  modifiedExists: true,
  originalContent: "export const a = 1;\n",
  modifiedContent: "export const a = 2;\n",
  isBinary: false,
  truncated: false,
  unifiedDiff: "@@ -1 +1 @@\n-export const a = 1;\n+export const a = 2;\n",
};

const GIT_REMOTES_FIXTURE: WorkspaceGitRemotesResponse = {
  rootId: "main",
  remotes: [
    {
      name: "origin",
      fetchUrl: "https://example.com/org/conflua.git",
      pushUrl: "https://example.com/org/conflua.git",
    },
    {
      name: "upstream",
      fetchUrl: "git@example.com:upstream/conflua.git",
      pushUrl: "git@example.com:upstream/conflua.git",
    },
  ],
};

const GIT_STASHES_FIXTURE: WorkspaceGitStashesResponse = {
  rootId: "main",
  stashes: [
    {
      index: 0,
      selector: "stash@{0}",
      sha: "aaaa1111bbbb2222cccc3333dddd4444eeee5555",
      shortSha: "aaaa1111",
      parentSha: "5f88f5900123456789abcdef0123456789abcdef",
      branchName: "develop",
      createdAt: "2027-01-02T16:30:00+08:00",
      message: "On develop: wip work",
    },
  ],
};

const GIT_STASH_DETAIL_FIXTURE: WorkspaceGitStashDetailResponse = {
  rootId: "main",
  ...GIT_STASHES_FIXTURE.stashes[0]!,
  files: [
    {
      path: "src/app.ts",
      oldPath: null,
      status: "M",
      insertions: 6,
      deletions: 2,
      isBinary: false,
    },
    {
      path: "scratch.txt",
      oldPath: null,
      status: "?",
      insertions: 3,
      deletions: 0,
      isBinary: false,
    },
  ],
  totalFiles: 2,
  truncated: false,
  stats: { insertions: 9, deletions: 2 },
};

const GIT_STASH_DIFF_FIXTURE: WorkspaceGitStashDiffResponse = {
  rootId: "main",
  index: 0,
  selector: "stash@{0}",
  sha: "aaaa1111bbbb2222cccc3333dddd4444eeee5555",
  parentSha: "5f88f5900123456789abcdef0123456789abcdef",
  path: "src/app.ts",
  oldPath: "src/legacy.ts",
  status: "R",
  languageHint: "typescript",
  originalExists: true,
  modifiedExists: true,
  originalContent: "const oldVal = 1;\n",
  modifiedContent: "const newVal = 2;\n",
  isBinary: false,
  truncated: false,
  unifiedDiff: "@@ -1 +1 @@\n-const oldVal = 1;\n+const newVal = 2;\n",
};

const GIT_TAG_DETAIL_FIXTURE: WorkspaceGitTagDetailResponse = {
  rootId: "main",
  name: "release/v1.0.0",
  fullName: "refs/tags/release/v1.0.0",
  isAnnotated: true,
  targetSha: "d571d62c0123456789abcdef0123456789abcdef",
  targetShortSha: "d571d62c",
  taggerName: "Leon",
  taggerEmail: "leon@example.com",
  taggedAt: "2027-01-02T16:30:00+08:00",
  message: "Release v1.0.0",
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

  it("fetches git refs, log, commit detail, and commit diff with locked query contracts", async () => {
    const controller = new AbortController();

    let transport = respond(GIT_REFS_FIXTURE);
    await expect(
      fetchWorkspaceGitRefs("room-1", { rootId: "channel:ch-wb", signal: controller.signal }),
    ).resolves.toEqual(GIT_REFS_FIXTURE);
    expect(transport.mock.calls[0][0].method).toBe("get");
    expect(transport.mock.calls[0][0].signal).toBe(controller.signal);
    const refsUrl = new URL(apiClient.getUri(transport.mock.calls[0][0]), "https://example.test");
    expect(refsUrl.pathname).toBe("/api/room/room-1/workspace/git/refs");
    expect(Object.fromEntries(refsUrl.searchParams)).toEqual({ root_id: "channel:ch-wb" });

    transport = respond(GIT_LOG_FIXTURE);
    await expect(
      fetchWorkspaceGitLog("room-1", {
        rootId: "channel:ch-wb",
        branch: "refs/heads/conflua/git-graph",
        includeRemotes: false,
        query: "d571d62c",
        limit: 50,
        skip: 100,
        signal: controller.signal,
      }),
    ).resolves.toEqual(GIT_LOG_FIXTURE);
    expect(transport.mock.calls[0][0].method).toBe("get");
    expect(transport.mock.calls[0][0].signal).toBe(controller.signal);
    const logUrl = new URL(apiClient.getUri(transport.mock.calls[0][0]), "https://example.test");
    expect(logUrl.pathname).toBe("/api/room/room-1/workspace/git/log");
    expect(Object.fromEntries(logUrl.searchParams)).toEqual({
      root_id: "channel:ch-wb",
      branch: "refs/heads/conflua/git-graph",
      include_remotes: "false",
      q: "d571d62c",
      limit: "50",
      skip: "100",
    });

    // Optional blank branch/query are omitted and root_id defaults to "main"
    transport = respond({
      ...GIT_LOG_FIXTURE,
      rootId: "main",
      headBranch: null,
      headSha: null,
      commits: [],
      hasMore: false,
      nextSkip: 0,
    });
    await expect(
      fetchWorkspaceGitLog("room-1", { branch: "  ", query: "  " }),
    ).resolves.toMatchObject({
      rootId: "main",
      commits: [],
      hasMore: false,
      nextSkip: 0,
    });
    const defaultLogUrl = new URL(
      apiClient.getUri(transport.mock.calls[0][0]),
      "https://example.test",
    );
    expect(Object.fromEntries(defaultLogUrl.searchParams)).toEqual({ root_id: "main" });

    transport = respond(GIT_COMMIT_DETAIL_FIXTURE);
    await expect(
      fetchWorkspaceGitCommitDetail("room-1", {
        rootId: "channel:ch-wb",
        sha: "d571d62c0123456789abcdef0123456789abcdef",
        signal: controller.signal,
      }),
    ).resolves.toEqual(GIT_COMMIT_DETAIL_FIXTURE);
    const detailUrl = new URL(apiClient.getUri(transport.mock.calls[0][0]), "https://example.test");
    expect(detailUrl.pathname).toBe(
      "/api/room/room-1/workspace/git/commits/d571d62c0123456789abcdef0123456789abcdef",
    );
    expect(Object.fromEntries(detailUrl.searchParams)).toEqual({ root_id: "channel:ch-wb" });

    transport = respond(GIT_COMMIT_DIFF_FIXTURE);
    await expect(
      fetchWorkspaceGitCommitDiff("room-1", {
        rootId: "channel:ch-wb",
        sha: "d571d62c",
        path: "web/src/services/workspaceFilesApi.ts",
        oldPath: "web/src/services/oldWorkspaceFilesApi.ts",
        signal: controller.signal,
      }),
    ).resolves.toEqual(GIT_COMMIT_DIFF_FIXTURE);
    const diffUrl = new URL(apiClient.getUri(transport.mock.calls[0][0]), "https://example.test");
    expect(diffUrl.pathname).toBe("/api/room/room-1/workspace/git/commits/d571d62c/diff");
    expect(Object.fromEntries(diffUrl.searchParams)).toEqual({
      root_id: "channel:ch-wb",
      path: "web/src/services/workspaceFilesApi.ts",
      old_path: "web/src/services/oldWorkspaceFilesApi.ts",
    });

    // Root commit diff permits null parentSha and omits blank old_path
    transport = respond({
      ...GIT_COMMIT_DIFF_FIXTURE,
      parentSha: null,
      oldPath: null,
      status: "A",
      originalExists: false,
      originalContent: "",
    });
    await expect(
      fetchWorkspaceGitCommitDiff("room-1", {
        sha: "abc1234",
        path: "README.md",
        oldPath: "   ",
      }),
    ).resolves.toMatchObject({
      parentSha: null,
      originalExists: false,
      modifiedExists: true,
    });
    const rootDiffUrl = new URL(
      apiClient.getUri(transport.mock.calls[0][0]),
      "https://example.test",
    );
    expect(Object.fromEntries(rootDiffUrl.searchParams)).toEqual({
      root_id: "main",
      path: "README.md",
    });
  });

  it("routes git graph requests through desktop peer remote-proxy", async () => {
    selectDesktopPeer(desktopPeer({ targetId: "peer-remote-1" }));

    const refsTransport = respond(GIT_REFS_FIXTURE);
    await fetchWorkspaceGitRefs("room/1", { rootId: "main" });
    expect(refsTransport.mock.calls[0][0].url).toBe(
      "/local/remote-proxy/peer-remote-1/api/room/room%2F1/workspace/git/refs",
    );

    const logTransport = respond(GIT_LOG_FIXTURE);
    await fetchWorkspaceGitLog("room/1", { rootId: "main" });
    expect(logTransport.mock.calls[0][0].url).toBe(
      "/local/remote-proxy/peer-remote-1/api/room/room%2F1/workspace/git/log",
    );

    const detailTransport = respond(GIT_COMMIT_DETAIL_FIXTURE);
    await fetchWorkspaceGitCommitDetail("room/1", { sha: "d571d62c" });
    expect(detailTransport.mock.calls[0][0].url).toBe(
      "/local/remote-proxy/peer-remote-1/api/room/room%2F1/workspace/git/commits/d571d62c",
    );

    const diffTransport = respond(GIT_COMMIT_DIFF_FIXTURE);
    await fetchWorkspaceGitCommitDiff("room/1", { sha: "d571d62c", path: "README.md" });
    expect(diffTransport.mock.calls[0][0].url).toBe(
      "/local/remote-proxy/peer-remote-1/api/room/room%2F1/workspace/git/commits/d571d62c/diff",
    );
  });

  it("rejects malformed git graph payloads, blank sha, and propagates backend git error codes", async () => {
    await expect(fetchWorkspaceGitCommitDetail("room-1", { sha: "   " })).rejects.toMatchObject({
      kind: "contract_mismatch",
    });
    await expect(
      fetchWorkspaceGitCommitDiff("room-1", { sha: "", path: "README.md" }),
    ).rejects.toMatchObject({
      kind: "contract_mismatch",
    });

    respond(
      {
        ...GIT_REFS_FIXTURE,
        refs: [{ ...GIT_REFS_FIXTURE.refs[0], kind: "stash" }],
      },
      200,
      { "content-type": "application/json", "x-request-id": "req_bad_refs" },
    );
    await expect(fetchWorkspaceGitRefs("room-1")).rejects.toMatchObject({
      kind: "contract_mismatch",
      requestId: "req_bad_refs",
    });

    respond({ ...GIT_LOG_FIXTURE, nextSkip: -1 });
    await expect(fetchWorkspaceGitLog("room-1")).rejects.toMatchObject({
      kind: "contract_mismatch",
    });

    respond({ ...GIT_LOG_FIXTURE, nextSkip: 1.5 });
    await expect(fetchWorkspaceGitLog("room-1")).rejects.toMatchObject({
      kind: "contract_mismatch",
    });

    respond({ ...GIT_COMMIT_DETAIL_FIXTURE, stats: { insertions: 1 } });
    await expect(
      fetchWorkspaceGitCommitDetail("room-1", { sha: "d571d62c" }),
    ).rejects.toMatchObject({
      kind: "contract_mismatch",
    });

    respond({ ...GIT_COMMIT_DIFF_FIXTURE, parentSha: 123 });
    await expect(
      fetchWorkspaceGitCommitDiff("room-1", { sha: "d571d62c", path: "README.md" }),
    ).rejects.toMatchObject({
      kind: "contract_mismatch",
    });

    apiClient.defaults.adapter = vi.fn(async (config: InternalAxiosRequestConfig) => {
      throw new axios.AxiosError("Invalid ref", undefined, config, undefined, {
        config,
        data: {
          code: "workspace_git_invalid_ref",
          error: "Invalid git ref",
          requestId: "req_git_422",
        },
        status: 422,
        statusText: "",
        headers: { "content-type": "application/json" },
      });
    }) as AxiosAdapter;

    await expect(fetchWorkspaceGitLog("room-1", { branch: "--all" })).rejects.toMatchObject({
      kind: "http_error",
      status: 422,
      code: "workspace_git_invalid_ref",
      requestId: "req_git_422",
    });
  });

  it("validates P2-T1 extended read fields and posts fetch/pull/push with runtime timeout", async () => {
    const extendedRefs: WorkspaceGitRefsResponse = {
      ...GIT_REFS_FIXTURE,
      upstream: "origin/conflua/git-graph",
      ahead: 2,
      behind: 1,
      inProgressOp: "merge",
      busyAgents: [
        {
          memberId: "m-1",
          name: "Backend",
          channelId: "ch-1",
          channelName: "git-graph",
        },
      ],
    };
    respond(extendedRefs);
    await expect(fetchWorkspaceGitRefs("room-1", { rootId: "channel:ch-wb" })).resolves.toEqual(
      extendedRefs,
    );

    const extendedChanges: WorkspaceGitChangesResponse = {
      ...CHANGES_FIXTURE,
      roots: [
        {
          ...CHANGES_FIXTURE.roots[0]!,
          upstream: "origin/conflua/file-workbench",
          ahead: 1,
          behind: 0,
          inProgressOp: null,
          stagedCount: 1,
          unstagedCount: 0,
          conflictedCount: 0,
          busyAgents: [],
          files: [
            {
              ...CHANGES_FIXTURE.roots[0]!.files[0]!,
              indexStatus: "A",
              worktreeStatus: " ",
              staged: true,
              unstaged: false,
              conflicted: false,
            },
          ],
        },
      ],
    };
    respond(extendedChanges);
    await expect(fetchWorkspaceGitChanges("room-1")).resolves.toEqual(extendedChanges);

    // Malformed extended fields are rejected
    respond({ ...extendedRefs, inProgressOp: "bisect" });
    await expect(fetchWorkspaceGitRefs("room-1")).rejects.toMatchObject({
      kind: "contract_mismatch",
    });
    respond({ ...extendedRefs, ahead: -1 });
    await expect(fetchWorkspaceGitRefs("room-1")).rejects.toMatchObject({
      kind: "contract_mismatch",
    });
    respond({ ...extendedRefs, busyAgents: [{ memberId: "m-1" }] });
    await expect(fetchWorkspaceGitRefs("room-1")).rejects.toMatchObject({
      kind: "contract_mismatch",
    });

    const writeResult: WorkspaceGitWriteResult = {
      rootId: "channel:ch-wb",
      operation: "fetch",
      summary: "Fetched origin",
      output: "",
      headBranch: "conflua/git-graph",
      headSha: "d571d62c",
      upstream: "origin/conflua/git-graph",
      ahead: 2,
      behind: 1,
      inProgressOp: null,
      conflictedFiles: [],
    };
    const controller = new AbortController();

    let transport = respond(writeResult);
    await expect(
      postWorkspaceGitFetch("room-1", {
        rootId: "channel:ch-wb",
        remote: "origin",
        prune: true,
        signal: controller.signal,
      }),
    ).resolves.toEqual(writeResult);
    expect(transport.mock.calls[0][0].method).toBe("post");
    expect(transport.mock.calls[0][0].timeout).toBe(HTTP_TIMEOUT_MS.runtime);
    expect(transport.mock.calls[0][0].signal).toBe(controller.signal);
    expect(transport.mock.calls[0][0].url).toBe("/api/room/room-1/workspace/git/fetch");
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "channel:ch-wb",
      remote: "origin",
      prune: true,
    });

    transport = respond({ ...writeResult, operation: "pull" });
    await postWorkspaceGitPull("room-1", { rootId: "main" });
    expect(transport.mock.calls[0][0].timeout).toBe(HTTP_TIMEOUT_MS.runtime);
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "main",
      mode: "ff-only",
    });

    transport = respond({ ...writeResult, operation: "pull" });
    await postWorkspaceGitPull("room-1", { rootId: "main", mode: "merge" });
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "main",
      mode: "merge",
    });

    selectDesktopPeer(desktopPeer({ targetId: "peer-remote-1" }));
    transport = respond({ ...writeResult, operation: "push" });
    await postWorkspaceGitPush("room/1", {
      rootId: "channel:ch-wb",
      setUpstream: true,
    });
    expect(transport.mock.calls[0][0].url).toBe(
      "/local/remote-proxy/peer-remote-1/api/room/room%2F1/workspace/git/push",
    );
    expect(transport.mock.calls[0][0].timeout).toBe(HTTP_TIMEOUT_MS.runtime);
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "channel:ch-wb",
      setUpstream: true,
    });

    // Malformed write result rejected
    respond({ rootId: "main", operation: "push" });
    await expect(postWorkspaceGitPush("room-1")).rejects.toMatchObject({
      kind: "contract_mismatch",
    });

    // Error details (gitStderr, conflictedFiles) propagated cleanly
    apiClient.defaults.adapter = vi.fn(async (config: InternalAxiosRequestConfig) => {
      throw new axios.AxiosError("Non-fast-forward", undefined, config, undefined, {
        config,
        data: {
          code: "workspace_git_non_fast_forward",
          error: "Not possible to fast-forward",
          details: {
            gitStderr: "fatal: Not possible to fast-forward, aborting.",
            conflictedFiles: ["src/a.ts"],
          },
          requestId: "req_ff_409",
        },
        status: 409,
        statusText: "",
        headers: { "content-type": "application/json" },
      });
    }) as AxiosAdapter;
    await expect(postWorkspaceGitPull("room-1")).rejects.toMatchObject({
      kind: "http_error",
      status: 409,
      code: "workspace_git_non_fast_forward",
      gitStderr: "fatal: Not possible to fast-forward, aborting.",
      conflictedFiles: ["src/a.ts"],
      requestId: "req_ff_409",
    });
  });

  it("posts stage, unstage, discard, and commit with strict client guards", async () => {
    const baseResult: WorkspaceGitWriteResult = {
      rootId: "main",
      operation: "stage",
      summary: "ok",
      output: "",
      headBranch: "develop",
      headSha: "d571d62c",
      upstream: "origin/develop",
      ahead: 0,
      behind: 0,
      inProgressOp: null,
      conflictedFiles: [],
    };

    let transport = respond(baseResult);
    await expect(
      postWorkspaceGitStage("room-1", { rootId: "main", paths: ["src/a.ts"] }),
    ).resolves.toEqual(baseResult);
    expect(transport.mock.calls[0][0].method).toBe("post");
    expect(transport.mock.calls[0][0].url).toBe("/api/room/room-1/workspace/git/stage");
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "main",
      paths: ["src/a.ts"],
    });

    transport = respond({ ...baseResult, operation: "unstage" });
    await postWorkspaceGitUnstage("room-1", { rootId: "main", all: true });
    expect(transport.mock.calls[0][0].url).toBe("/api/room/room-1/workspace/git/unstage");
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "main",
      all: true,
    });

    // Discard rejects empty or blank paths client-side and never includes `all`
    await expect(postWorkspaceGitDiscard("room-1", { paths: [] })).rejects.toMatchObject({
      kind: "contract_mismatch",
    });
    await expect(postWorkspaceGitDiscard("room-1", { paths: ["   "] })).rejects.toMatchObject({
      kind: "contract_mismatch",
    });

    selectDesktopPeer(desktopPeer({ targetId: "peer-remote-1" }));
    transport = respond({ ...baseResult, operation: "discard" });
    await postWorkspaceGitDiscard("room/1", { rootId: "channel:ch-wb", paths: ["src/a.ts"] });
    expect(transport.mock.calls[0][0].url).toBe(
      "/local/remote-proxy/peer-remote-1/api/room/room%2F1/workspace/git/discard",
    );
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "channel:ch-wb",
      paths: ["src/a.ts"],
    });

    // Commit rejects blank message client-side
    await expect(postWorkspaceGitCommit("room-1", { message: "   " })).rejects.toMatchObject({
      kind: "contract_mismatch",
    });

    resetRemoteContextForTest();
    transport = respond({ ...baseResult, operation: "commit" });
    await postWorkspaceGitCommit("room-1", { rootId: "main", message: "feat: commit\n\nbody" });
    expect(transport.mock.calls[0][0].url).toBe("/api/room/room-1/workspace/git/commit");
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "main",
      message: "feat: commit\n\nbody",
    });

    // 422 nothing to commit propagates cleanly
    apiClient.defaults.adapter = vi.fn(async (config: InternalAxiosRequestConfig) => {
      throw new axios.AxiosError("Nothing to commit", undefined, config, undefined, {
        config,
        data: {
          code: "workspace_git_nothing_to_commit",
          error: "No staged changes",
          details: { gitStderr: "nothing to commit" },
          requestId: "req_empty_commit",
        },
        status: 422,
        statusText: "",
        headers: { "content-type": "application/json" },
      });
    }) as AxiosAdapter;
    await expect(
      postWorkspaceGitCommit("room-1", { message: "feat: empty" }),
    ).rejects.toMatchObject({
      kind: "http_error",
      status: 422,
      code: "workspace_git_nothing_to_commit",
      gitStderr: "nothing to commit",
      requestId: "req_empty_commit",
    });
  });

  it("posts checkout, branch create/delete, merge, cherry-pick, and abort with contract checks", async () => {
    const baseResult: WorkspaceGitWriteResult = {
      rootId: "main",
      operation: "checkout",
      summary: "ok",
      output: "",
      headBranch: "develop",
      headSha: "d571d62c",
      upstream: "origin/develop",
      ahead: 0,
      behind: 0,
      inProgressOp: null,
      conflictedFiles: [],
    };

    // Client-side required param guards
    await expect(postWorkspaceGitCheckout("room-1", { ref: "   " })).rejects.toMatchObject({
      kind: "contract_mismatch",
    });
    await expect(postWorkspaceGitCreateBranch("room-1", { name: "" })).rejects.toMatchObject({
      kind: "contract_mismatch",
    });
    await expect(postWorkspaceGitDeleteBranch("room-1", { name: "  " })).rejects.toMatchObject({
      kind: "contract_mismatch",
    });
    await expect(postWorkspaceGitMerge("room-1", { ref: "" })).rejects.toMatchObject({
      kind: "contract_mismatch",
    });
    await expect(postWorkspaceGitCherryPick("room-1", { sha: " " })).rejects.toMatchObject({
      kind: "contract_mismatch",
    });

    // Checkout
    let transport = respond(baseResult);
    await expect(
      postWorkspaceGitCheckout("room-1", { rootId: "main", ref: "feat/demo" }),
    ).resolves.toEqual(baseResult);
    expect(transport.mock.calls[0][0].method).toBe("post");
    expect(transport.mock.calls[0][0].url).toBe("/api/room/room-1/workspace/git/checkout");
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "main",
      ref: "feat/demo",
    });

    // Create branch
    transport = respond({ ...baseResult, operation: "create-branch" });
    await postWorkspaceGitCreateBranch("room-1", {
      rootId: "main",
      name: "feat/new",
      startPoint: "aaaa1111",
      checkout: true,
    });
    expect(transport.mock.calls[0][0].url).toBe("/api/room/room-1/workspace/git/branches");
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "main",
      name: "feat/new",
      startPoint: "aaaa1111",
      checkout: true,
    });

    // Safe delete branch (never includes force flag)
    transport = respond({ ...baseResult, operation: "delete-branch" });
    await postWorkspaceGitDeleteBranch("room-1", { rootId: "main", name: "feat/old" });
    expect(transport.mock.calls[0][0].url).toBe("/api/room/room-1/workspace/git/branch/delete");
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "main",
      name: "feat/old",
    });

    // Merge over remote peer proxy
    selectDesktopPeer(desktopPeer({ targetId: "peer-remote-2" }));
    transport = respond({ ...baseResult, operation: "merge" });
    await postWorkspaceGitMerge("room/2", { rootId: "channel:ch-wb", ref: "origin/main" });
    expect(transport.mock.calls[0][0].url).toBe(
      "/local/remote-proxy/peer-remote-2/api/room/room%2F2/workspace/git/merge",
    );
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "channel:ch-wb",
      ref: "origin/main",
    });

    // Cherry-pick
    resetRemoteContextForTest();
    transport = respond({ ...baseResult, operation: "cherry-pick" });
    await postWorkspaceGitCherryPick("room-1", { rootId: "main", sha: "cccc3333" });
    expect(transport.mock.calls[0][0].url).toBe("/api/room/room-1/workspace/git/cherry-pick");
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "main",
      sha: "cccc3333",
    });

    // Abort
    transport = respond({ ...baseResult, operation: "abort" });
    await postWorkspaceGitAbort("room-1", { rootId: "main" });
    expect(transport.mock.calls[0][0].url).toBe("/api/room/room-1/workspace/git/abort");
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "main",
    });

    // 409 conflict & details propagation
    apiClient.defaults.adapter = vi.fn(async (config: InternalAxiosRequestConfig) => {
      throw new axios.AxiosError("Conflict", undefined, config, undefined, {
        config,
        data: {
          code: "workspace_git_conflict",
          error: "Merge conflict",
          details: {
            gitStderr: "CONFLICT (content): Merge conflict in src/app.ts",
            conflictedFiles: ["src/app.ts"],
          },
          requestId: "req_merge_conflict",
        },
        status: 409,
        statusText: "",
        headers: { "content-type": "application/json" },
      });
    }) as AxiosAdapter;
    await expect(postWorkspaceGitMerge("room-1", { ref: "feat/conflict" })).rejects.toMatchObject({
      kind: "http_error",
      status: 409,
      code: "workspace_git_conflict",
      gitStderr: "CONFLICT (content): Merge conflict in src/app.ts",
      conflictedFiles: ["src/app.ts"],
      requestId: "req_merge_conflict",
    });

    // 422 merge commit unsupported on cherry-pick
    apiClient.defaults.adapter = vi.fn(async (config: InternalAxiosRequestConfig) => {
      throw new axios.AxiosError("Unsupported", undefined, config, undefined, {
        config,
        data: {
          code: "workspace_git_merge_commit_unsupported",
          error: "Merge commits unsupported",
          details: { gitStderr: "error: commit is a merge but no -m option was given." },
          requestId: "req_cp_merge",
        },
        status: 422,
        statusText: "",
        headers: { "content-type": "application/json" },
      });
    }) as AxiosAdapter;
    await expect(postWorkspaceGitCherryPick("room-1", { sha: "dddd4444" })).rejects.toMatchObject({
      kind: "http_error",
      status: 422,
      code: "workspace_git_merge_commit_unsupported",
      gitStderr: "error: commit is a merge but no -m option was given.",
      requestId: "req_cp_merge",
    });
  });

  it("sends Stage 1 git log multi-branch, order, first_parent, author, path, and parent_index contracts", async () => {
    const controller = new AbortController();

    let transport = respond(GIT_LOG_FIXTURE);
    await expect(
      fetchWorkspaceGitLog("room-1", {
        rootId: "channel:ch-wb",
        branches: [" develop ", "main", "develop", "   ", "origin/main"],
        includeRemotes: true,
        order: "author-date",
        firstParent: true,
        author: "  Leon  ",
        path: "  web/src/services/workspaceFilesApi.ts  ",
        query: "feat",
        limit: 50,
        skip: 0,
        signal: controller.signal,
      }),
    ).resolves.toEqual(GIT_LOG_FIXTURE);

    const logUrl = new URL(apiClient.getUri(transport.mock.calls[0][0]), "https://example.test");
    expect(logUrl.pathname).toBe("/api/room/room-1/workspace/git/log");
    expect(Object.fromEntries(logUrl.searchParams)).toEqual({
      root_id: "channel:ch-wb",
      branches: "develop,main,origin/main",
      include_remotes: "true",
      q: "feat",
      author: "Leon",
      path: "web/src/services/workspaceFilesApi.ts",
      order: "author-date",
      first_parent: "true",
      limit: "50",
      skip: "0",
    });

    // Blank branches / author / path are omitted
    transport = respond(GIT_LOG_FIXTURE);
    await fetchWorkspaceGitLog("room-1", {
      branches: [" ", ""],
      author: "  ",
      path: "  ",
      order: "date",
      firstParent: false,
    });
    const cleanLogUrl = new URL(
      apiClient.getUri(transport.mock.calls[0][0]),
      "https://example.test",
    );
    expect(Object.fromEntries(cleanLogUrl.searchParams)).toEqual({
      root_id: "main",
      order: "date",
      first_parent: "false",
    });

    // Commit detail & diff with parent_index and new response fields
    const mergeDetail: WorkspaceGitCommitDetailResponse = {
      ...GIT_COMMIT_DETAIL_FIXTURE,
      parents: [
        "5f88f5900123456789abcdef0123456789abcdef",
        "9a11b22c0123456789abcdef0123456789abcdef",
      ],
      parentIndex: 1,
      parentSha: "9a11b22c0123456789abcdef0123456789abcdef",
    };
    transport = respond(mergeDetail);
    await expect(
      fetchWorkspaceGitCommitDetail("room-1", {
        rootId: "main",
        sha: "d571d62c",
        parentIndex: 1,
        signal: controller.signal,
      }),
    ).resolves.toEqual(mergeDetail);
    const detailUrl = new URL(apiClient.getUri(transport.mock.calls[0][0]), "https://example.test");
    expect(Object.fromEntries(detailUrl.searchParams)).toEqual({
      root_id: "main",
      parent_index: "1",
    });

    const mergeDiff: WorkspaceGitCommitDiffResponse = {
      ...GIT_COMMIT_DIFF_FIXTURE,
      parentIndex: 1,
      parentSha: "9a11b22c0123456789abcdef0123456789abcdef",
    };
    transport = respond(mergeDiff);
    await expect(
      fetchWorkspaceGitCommitDiff("room-1", {
        rootId: "main",
        sha: "d571d62c",
        path: "web/src/services/workspaceFilesApi.ts",
        parentIndex: 1,
      }),
    ).resolves.toEqual(mergeDiff);
    const diffUrl = new URL(apiClient.getUri(transport.mock.calls[0][0]), "https://example.test");
    expect(Object.fromEntries(diffUrl.searchParams)).toEqual({
      root_id: "main",
      path: "web/src/services/workspaceFilesApi.ts",
      parent_index: "1",
    });

    // Rejects invalid client-side and server-side parentIndex / parentSha
    await expect(
      fetchWorkspaceGitCommitDetail("room-1", { sha: "d571d62c", parentIndex: -1 }),
    ).rejects.toMatchObject({ kind: "contract_mismatch" });
    await expect(
      fetchWorkspaceGitCommitDiff("room-1", { sha: "d571d62c", path: "a.ts", parentIndex: 1.5 }),
    ).rejects.toMatchObject({ kind: "contract_mismatch" });

    respond({ ...mergeDetail, parentIndex: -1 });
    await expect(
      fetchWorkspaceGitCommitDetail("room-1", { sha: "d571d62c" }),
    ).rejects.toMatchObject({ kind: "contract_mismatch" });

    respond({ ...mergeDetail, parentSha: 42 });
    await expect(
      fetchWorkspaceGitCommitDetail("room-1", { sha: "d571d62c" }),
    ).rejects.toMatchObject({ kind: "contract_mismatch" });

    respond({ ...mergeDiff, parentIndex: 0.5 });
    await expect(
      fetchWorkspaceGitCommitDiff("room-1", { sha: "d571d62c", path: "a.ts" }),
    ).rejects.toMatchObject({ kind: "contract_mismatch" });
  });

  it("fetches commit file snapshots, compare summaries, and compare diffs with strict guards and proxy routing", async () => {
    const controller = new AbortController();

    // Commit file snapshot
    let transport = respond(GIT_COMMIT_FILE_FIXTURE);
    await expect(
      fetchWorkspaceGitCommitFile("room-1", {
        rootId: "main",
        sha: "d571d62c",
        path: "crates/conflua-workspace/src/git.rs",
        signal: controller.signal,
      }),
    ).resolves.toEqual(GIT_COMMIT_FILE_FIXTURE);
    const fileUrl = new URL(apiClient.getUri(transport.mock.calls[0][0]), "https://example.test");
    expect(fileUrl.pathname).toBe("/api/room/room-1/workspace/git/commits/d571d62c/file");
    expect(Object.fromEntries(fileUrl.searchParams)).toEqual({
      root_id: "main",
      path: "crates/conflua-workspace/src/git.rs",
    });

    // Commit-to-commit compare
    transport = respond(GIT_COMPARE_FIXTURE);
    await expect(
      fetchWorkspaceGitCompare("room-1", {
        rootId: "channel:ch-wb",
        base: "5f88f590",
        head: "d571d62c",
        signal: controller.signal,
      }),
    ).resolves.toEqual(GIT_COMPARE_FIXTURE);
    const compareUrl = new URL(
      apiClient.getUri(transport.mock.calls[0][0]),
      "https://example.test",
    );
    expect(compareUrl.pathname).toBe("/api/room/room-1/workspace/git/compare");
    expect(Object.fromEntries(compareUrl.searchParams)).toEqual({
      root_id: "channel:ch-wb",
      base: "5f88f590",
      head: "d571d62c",
    });

    // Commit-to-WORKING compare
    const workingCompare: WorkspaceGitCompareResponse = {
      ...GIT_COMPARE_FIXTURE,
      headSha: null,
      headIsWorking: true,
      headCommit: null,
    };
    transport = respond(workingCompare);
    await expect(
      fetchWorkspaceGitCompare("room-1", {
        base: "5f88f590",
        head: WORKSPACE_GIT_COMPARE_WORKING,
      }),
    ).resolves.toEqual(workingCompare);
    const workingUrl = new URL(
      apiClient.getUri(transport.mock.calls[0][0]),
      "https://example.test",
    );
    expect(Object.fromEntries(workingUrl.searchParams)).toEqual({
      root_id: "main",
      base: "5f88f590",
      head: "WORKING",
    });

    // Compare diff (with optional old_path) and WORKING mode
    transport = respond(GIT_COMPARE_DIFF_FIXTURE);
    await expect(
      fetchWorkspaceGitCompareDiff("room-1", {
        rootId: "main",
        base: "5f88f590",
        head: "d571d62c",
        path: "web/src/services/workspaceFilesApi.ts",
        oldPath: "web/src/services/old.ts",
        signal: controller.signal,
      }),
    ).resolves.toEqual(GIT_COMPARE_DIFF_FIXTURE);
    const compareDiffUrl = new URL(
      apiClient.getUri(transport.mock.calls[0][0]),
      "https://example.test",
    );
    expect(compareDiffUrl.pathname).toBe("/api/room/room-1/workspace/git/compare/diff");
    expect(Object.fromEntries(compareDiffUrl.searchParams)).toEqual({
      root_id: "main",
      base: "5f88f590",
      head: "d571d62c",
      path: "web/src/services/workspaceFilesApi.ts",
      old_path: "web/src/services/old.ts",
    });

    const workingDiff: WorkspaceGitCompareDiffResponse = {
      ...GIT_COMPARE_DIFF_FIXTURE,
      headSha: null,
      headIsWorking: true,
      oldPath: null,
    };
    transport = respond(workingDiff);
    await expect(
      fetchWorkspaceGitCompareDiff("room-1", {
        base: "5f88f590",
        head: WORKSPACE_GIT_COMPARE_WORKING,
        path: "web/src/services/workspaceFilesApi.ts",
        oldPath: "  ",
      }),
    ).resolves.toEqual(workingDiff);

    // Remote proxy routing for all three new endpoints
    selectDesktopPeer(desktopPeer({ targetId: "peer-remote-3" }));
    const fileProxy = respond(GIT_COMMIT_FILE_FIXTURE);
    await fetchWorkspaceGitCommitFile("room/3", { sha: "d571d62c", path: "a.rs" });
    expect(fileProxy.mock.calls[0][0].url).toBe(
      "/local/remote-proxy/peer-remote-3/api/room/room%2F3/workspace/git/commits/d571d62c/file",
    );

    const compareProxy = respond(GIT_COMPARE_FIXTURE);
    await fetchWorkspaceGitCompare("room/3", { base: "5f88f590", head: "d571d62c" });
    expect(compareProxy.mock.calls[0][0].url).toBe(
      "/local/remote-proxy/peer-remote-3/api/room/room%2F3/workspace/git/compare",
    );

    const compareDiffProxy = respond(GIT_COMPARE_DIFF_FIXTURE);
    await fetchWorkspaceGitCompareDiff("room/3", {
      base: "5f88f590",
      head: "d571d62c",
      path: "a.ts",
    });
    expect(compareDiffProxy.mock.calls[0][0].url).toBe(
      "/local/remote-proxy/peer-remote-3/api/room/room%2F3/workspace/git/compare/diff",
    );

    // Client-side required parameter guards
    resetRemoteContextForTest();
    await expect(
      fetchWorkspaceGitCommitFile("room-1", { sha: "  ", path: "a.rs" }),
    ).rejects.toMatchObject({ kind: "contract_mismatch" });
    await expect(
      fetchWorkspaceGitCommitFile("room-1", { sha: "d571d62c", path: "" }),
    ).rejects.toMatchObject({ kind: "contract_mismatch" });
    await expect(
      fetchWorkspaceGitCompare("room-1", { base: "", head: "d571d62c" }),
    ).rejects.toMatchObject({ kind: "contract_mismatch" });
    await expect(
      fetchWorkspaceGitCompare("room-1", { base: "5f88f590", head: "  " }),
    ).rejects.toMatchObject({ kind: "contract_mismatch" });
    await expect(
      fetchWorkspaceGitCompareDiff("room-1", { base: "5f88f590", head: "d571d62c", path: " " }),
    ).rejects.toMatchObject({ kind: "contract_mismatch" });

    // Server-side contract guard mismatches
    respond({ ...GIT_COMMIT_FILE_FIXTURE, size: -5 });
    await expect(
      fetchWorkspaceGitCommitFile("room-1", { sha: "d571d62c", path: "a.rs" }),
    ).rejects.toMatchObject({ kind: "contract_mismatch" });

    // headIsWorking=true requires headSha=null and headCommit=null
    respond({ ...workingCompare, headSha: "d571d62c" });
    await expect(
      fetchWorkspaceGitCompare("room-1", { base: "5f88f590", head: "WORKING" }),
    ).rejects.toMatchObject({ kind: "contract_mismatch" });

    // headIsWorking=false requires non-empty headSha and valid headCommit
    respond({ ...GIT_COMPARE_FIXTURE, headCommit: null });
    await expect(
      fetchWorkspaceGitCompare("room-1", { base: "5f88f590", head: "d571d62c" }),
    ).rejects.toMatchObject({ kind: "contract_mismatch" });

    // Compare diff headIsWorking consistency guard
    respond({ ...workingDiff, headSha: "d571d62c" });
    await expect(
      fetchWorkspaceGitCompareDiff("room-1", { base: "5f88f590", head: "WORKING", path: "a.ts" }),
    ).rejects.toMatchObject({ kind: "contract_mismatch" });
  });

  it("fetches Stage 2 remotes, stashes, stash detail/diff, and tag detail with strict guards and proxy routing", async () => {
    const controller = new AbortController();

    // 1. Remotes
    let transport = respond(GIT_REMOTES_FIXTURE);
    await expect(
      fetchWorkspaceGitRemotes("room-1", { rootId: "channel:ch-wb", signal: controller.signal }),
    ).resolves.toEqual(GIT_REMOTES_FIXTURE);
    const remotesUrl = new URL(
      apiClient.getUri(transport.mock.calls[0][0]),
      "https://example.test",
    );
    expect(remotesUrl.pathname).toBe("/api/room/room-1/workspace/git/remotes");
    expect(Object.fromEntries(remotesUrl.searchParams)).toEqual({ root_id: "channel:ch-wb" });

    // 2. Stashes list
    transport = respond(GIT_STASHES_FIXTURE);
    await expect(
      fetchWorkspaceGitStashes("room-1", { rootId: "main", signal: controller.signal }),
    ).resolves.toEqual(GIT_STASHES_FIXTURE);
    const stashesUrl = new URL(
      apiClient.getUri(transport.mock.calls[0][0]),
      "https://example.test",
    );
    expect(stashesUrl.pathname).toBe("/api/room/room-1/workspace/git/stashes");
    expect(Object.fromEntries(stashesUrl.searchParams)).toEqual({ root_id: "main" });

    // 3. Stash detail
    transport = respond(GIT_STASH_DETAIL_FIXTURE);
    await expect(
      fetchWorkspaceGitStashDetail("room-1", {
        rootId: "main",
        index: 0,
        signal: controller.signal,
      }),
    ).resolves.toEqual(GIT_STASH_DETAIL_FIXTURE);
    const stashDetailUrl = new URL(
      apiClient.getUri(transport.mock.calls[0][0]),
      "https://example.test",
    );
    expect(stashDetailUrl.pathname).toBe("/api/room/room-1/workspace/git/stashes/0");
    expect(Object.fromEntries(stashDetailUrl.searchParams)).toEqual({ root_id: "main" });

    // 4. Stash diff (with optional old_path)
    transport = respond(GIT_STASH_DIFF_FIXTURE);
    await expect(
      fetchWorkspaceGitStashDiff("room-1", {
        rootId: "main",
        index: 0,
        path: "src/app.ts",
        oldPath: "src/legacy.ts",
        signal: controller.signal,
      }),
    ).resolves.toEqual(GIT_STASH_DIFF_FIXTURE);
    const stashDiffUrl = new URL(
      apiClient.getUri(transport.mock.calls[0][0]),
      "https://example.test",
    );
    expect(stashDiffUrl.pathname).toBe("/api/room/room-1/workspace/git/stashes/0/diff");
    expect(Object.fromEntries(stashDiffUrl.searchParams)).toEqual({
      root_id: "main",
      path: "src/app.ts",
      old_path: "src/legacy.ts",
    });

    // 5. Tag detail (supports slash in tag name via query parameter + lightweight nullable fields)
    transport = respond(GIT_TAG_DETAIL_FIXTURE);
    await expect(
      fetchWorkspaceGitTagDetail("room-1", {
        rootId: "main",
        name: "release/v1.0.0",
        signal: controller.signal,
      }),
    ).resolves.toEqual(GIT_TAG_DETAIL_FIXTURE);
    const tagUrl = new URL(apiClient.getUri(transport.mock.calls[0][0]), "https://example.test");
    expect(tagUrl.pathname).toBe("/api/room/room-1/workspace/git/tag");
    expect(Object.fromEntries(tagUrl.searchParams)).toEqual({
      root_id: "main",
      name: "release/v1.0.0",
    });

    const lightweightTag: WorkspaceGitTagDetailResponse = {
      ...GIT_TAG_DETAIL_FIXTURE,
      isAnnotated: false,
      taggerName: null,
      taggerEmail: null,
      taggedAt: null,
      message: "",
    };
    respond(lightweightTag);
    await expect(fetchWorkspaceGitTagDetail("room-1", { name: "v0.1.0" })).resolves.toEqual(
      lightweightTag,
    );

    // Remote proxy routing for Stage 2 GET endpoints
    selectDesktopPeer(desktopPeer({ targetId: "peer-remote-4" }));
    const remoteProxy = respond(GIT_REMOTES_FIXTURE);
    await fetchWorkspaceGitRemotes("room/4");
    expect(remoteProxy.mock.calls[0][0].url).toBe(
      "/local/remote-proxy/peer-remote-4/api/room/room%2F4/workspace/git/remotes",
    );

    const stashProxy = respond(GIT_STASH_DETAIL_FIXTURE);
    await fetchWorkspaceGitStashDetail("room/4", { index: 2 });
    expect(stashProxy.mock.calls[0][0].url).toBe(
      "/local/remote-proxy/peer-remote-4/api/room/room%2F4/workspace/git/stashes/2",
    );

    const tagProxy = respond(GIT_TAG_DETAIL_FIXTURE);
    await fetchWorkspaceGitTagDetail("room/4", { name: "release/v1.0.0" });
    expect(tagProxy.mock.calls[0][0].url).toBe(
      "/local/remote-proxy/peer-remote-4/api/room/room%2F4/workspace/git/tag",
    );

    resetRemoteContextForTest();

    // Client-side guards (index bounds 0..=999, required path/name)
    await expect(fetchWorkspaceGitStashDetail("room-1", { index: -1 })).rejects.toMatchObject({
      kind: "contract_mismatch",
    });
    await expect(fetchWorkspaceGitStashDetail("room-1", { index: 1000 })).rejects.toMatchObject({
      kind: "contract_mismatch",
    });
    await expect(fetchWorkspaceGitStashDetail("room-1", { index: 1.5 })).rejects.toMatchObject({
      kind: "contract_mismatch",
    });
    await expect(
      fetchWorkspaceGitStashDiff("room-1", { index: 0, path: "  " }),
    ).rejects.toMatchObject({ kind: "contract_mismatch" });
    await expect(fetchWorkspaceGitTagDetail("room-1", { name: "   " })).rejects.toMatchObject({
      kind: "contract_mismatch",
    });

    // Server-side contract guard mismatches
    respond({ rootId: "main", remotes: [{ name: "", fetchUrl: "a", pushUrl: "b" }] });
    await expect(fetchWorkspaceGitRemotes("room-1")).rejects.toMatchObject({
      kind: "contract_mismatch",
    });

    respond({
      ...GIT_STASHES_FIXTURE,
      stashes: [{ ...GIT_STASHES_FIXTURE.stashes[0], index: -1 }],
    });
    await expect(fetchWorkspaceGitStashes("room-1")).rejects.toMatchObject({
      kind: "contract_mismatch",
    });

    respond({ ...GIT_STASH_DETAIL_FIXTURE, totalFiles: -1 });
    await expect(fetchWorkspaceGitStashDetail("room-1", { index: 0 })).rejects.toMatchObject({
      kind: "contract_mismatch",
    });

    respond({ ...GIT_STASH_DIFF_FIXTURE, parentSha: "" });
    await expect(
      fetchWorkspaceGitStashDiff("room-1", { index: 0, path: "src/app.ts" }),
    ).rejects.toMatchObject({ kind: "contract_mismatch" });

    respond({ ...GIT_TAG_DETAIL_FIXTURE, isAnnotated: "yes" });
    await expect(fetchWorkspaceGitTagDetail("room-1", { name: "v1.0.0" })).rejects.toMatchObject({
      kind: "contract_mismatch",
    });
  });

  it("supports Stage 2 backward-compatible extensions on commit, checkout, delete branch, and push", async () => {
    const okResult: WorkspaceGitWriteResult = {
      rootId: "main",
      operation: "commit",
      summary: "ok",
      output: "",
      headBranch: "develop",
      headSha: "d571d62c",
      upstream: "origin/develop",
      ahead: 1,
      behind: 0,
      inProgressOp: null,
      conflictedFiles: [],
    };

    // commit --amend
    let transport = respond(okResult);
    await postWorkspaceGitCommit("room-1", {
      rootId: "main",
      message: "fix: amend message",
      amend: true,
    });
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "main",
      message: "fix: amend message",
      amend: true,
    });

    // checkout --detach
    transport = respond({ ...okResult, operation: "checkout", headBranch: null });
    await postWorkspaceGitCheckout("room-1", {
      rootId: "channel:ch-wb",
      ref: "d571d62c",
      detach: true,
    });
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "channel:ch-wb",
      ref: "d571d62c",
      detach: true,
    });

    // delete branch -D (force: true)
    transport = respond({ ...okResult, operation: "branch-delete" });
    await postWorkspaceGitDeleteBranch("room-1", {
      rootId: "main",
      name: "feat/unmerged",
      force: true,
    });
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "main",
      name: "feat/unmerged",
      force: true,
    });

    // push --force-with-lease (never bare force) with runtime timeout
    transport = respond({ ...okResult, operation: "push" });
    await postWorkspaceGitPush("room-1", {
      rootId: "main",
      remote: "origin",
      setUpstream: true,
      forceWithLease: true,
    });
    const pushBody = JSON.parse(String(transport.mock.calls[0][0].data)) as Record<string, unknown>;
    expect(pushBody).toEqual({
      rootId: "main",
      remote: "origin",
      setUpstream: true,
      forceWithLease: true,
    });
    expect(pushBody).not.toHaveProperty("force");
    expect(transport.mock.calls[0][0].timeout).toBe(HTTP_TIMEOUT_MS.runtime);
  });

  it("sends Stage 2 stash, tag, branch, revert, rebase, reset, and continue POST contracts with timeouts and guards", async () => {
    const makeResult = (operation: string): WorkspaceGitWriteResult => ({
      rootId: "main",
      operation,
      summary: `completed ${operation}`,
      output: "",
      headBranch: "develop",
      headSha: "d571d62c",
      upstream: "origin/develop",
      ahead: 0,
      behind: 0,
      inProgressOp: null,
      conflictedFiles: [],
    });

    // Stash write endpoints
    let transport = respond(makeResult("stash-push"));
    await postWorkspaceGitStashPush("room-1", {
      rootId: "main",
      message: "  wip feature  ",
      includeUntracked: true,
    });
    expect(transport.mock.calls[0][0].url).toBe("/api/room/room-1/workspace/git/stash/push");
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "main",
      message: "wip feature",
      includeUntracked: true,
    });

    transport = respond(makeResult("stash-apply"));
    await postWorkspaceGitStashApply("room-1", { rootId: "main", index: 0 });
    expect(transport.mock.calls[0][0].url).toBe("/api/room/room-1/workspace/git/stash/apply");
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "main",
      index: 0,
    });

    transport = respond(makeResult("stash-pop"));
    await postWorkspaceGitStashPop("room-1", { index: 1 });
    expect(transport.mock.calls[0][0].url).toBe("/api/room/room-1/workspace/git/stash/pop");
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "main",
      index: 1,
    });

    transport = respond(makeResult("stash-drop"));
    await postWorkspaceGitStashDrop("room-1", { index: 2 });
    expect(transport.mock.calls[0][0].url).toBe("/api/room/room-1/workspace/git/stash/drop");
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "main",
      index: 2,
    });

    transport = respond(makeResult("stash-branch"));
    await postWorkspaceGitStashBranch("room-1", { index: 0, name: "feat/from-stash" });
    expect(transport.mock.calls[0][0].url).toBe("/api/room/room-1/workspace/git/stash/branch");
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "main",
      index: 0,
      name: "feat/from-stash",
    });

    // Tag write endpoints (all remote-capable -> runtime timeout)
    transport = respond(makeResult("tag-create"));
    await postWorkspaceGitCreateTag("room-1", {
      name: "release/v1.0.0",
      targetSha: "d571d62c",
      annotated: true,
      message: "Release notes",
      push: true,
      remote: "origin",
    });
    expect(transport.mock.calls[0][0].url).toBe("/api/room/room-1/workspace/git/tags");
    expect(transport.mock.calls[0][0].timeout).toBe(HTTP_TIMEOUT_MS.runtime);
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "main",
      name: "release/v1.0.0",
      targetSha: "d571d62c",
      annotated: true,
      message: "Release notes",
      push: true,
      remote: "origin",
    });

    transport = respond(makeResult("tag-delete"));
    await postWorkspaceGitDeleteTag("room-1", {
      name: "release/v1.0.0",
      deleteRemote: true,
      remote: "origin",
    });
    expect(transport.mock.calls[0][0].url).toBe("/api/room/room-1/workspace/git/tag/delete");
    expect(transport.mock.calls[0][0].timeout).toBe(HTTP_TIMEOUT_MS.runtime);
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "main",
      name: "release/v1.0.0",
      deleteRemote: true,
      remote: "origin",
    });

    transport = respond(makeResult("tag-push"));
    await postWorkspaceGitPushTag("room-1", { name: "release/v1.0.0", remote: "upstream" });
    expect(transport.mock.calls[0][0].url).toBe("/api/room/room-1/workspace/git/tag/push");
    expect(transport.mock.calls[0][0].timeout).toBe(HTTP_TIMEOUT_MS.runtime);
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "main",
      name: "release/v1.0.0",
      remote: "upstream",
    });

    // Branch rename / push / delete remote
    transport = respond(makeResult("branch-rename"));
    await postWorkspaceGitRenameBranch("room-1", {
      oldName: "feat/old",
      newName: "feat/new",
    });
    expect(transport.mock.calls[0][0].url).toBe("/api/room/room-1/workspace/git/branch/rename");
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "main",
      oldName: "feat/old",
      newName: "feat/new",
    });

    transport = respond(makeResult("branch-push"));
    await postWorkspaceGitPushBranch("room-1", {
      name: "feat/new",
      remote: "origin",
      setUpstream: true,
      forceWithLease: true,
    });
    expect(transport.mock.calls[0][0].url).toBe("/api/room/room-1/workspace/git/branch/push");
    expect(transport.mock.calls[0][0].timeout).toBe(HTTP_TIMEOUT_MS.runtime);
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "main",
      name: "feat/new",
      remote: "origin",
      setUpstream: true,
      forceWithLease: true,
    });

    transport = respond(makeResult("remote-branch-delete"));
    await postWorkspaceGitDeleteRemoteBranch("room-1", {
      remote: "origin",
      branch: "feat/stale",
    });
    expect(transport.mock.calls[0][0].url).toBe(
      "/api/room/room-1/workspace/git/remote-branch/delete",
    );
    expect(transport.mock.calls[0][0].timeout).toBe(HTTP_TIMEOUT_MS.runtime);
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "main",
      remote: "origin",
      branch: "feat/stale",
    });

    // Revert, Rebase, Reset, Continue
    transport = respond(makeResult("revert"));
    await postWorkspaceGitRevert("room-1", { sha: "d571d62c" });
    expect(transport.mock.calls[0][0].url).toBe("/api/room/room-1/workspace/git/revert");
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "main",
      sha: "d571d62c",
    });

    transport = respond(makeResult("rebase"));
    await postWorkspaceGitRebase("room-1", { ref: "origin/develop" });
    expect(transport.mock.calls[0][0].url).toBe("/api/room/room-1/workspace/git/rebase");
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "main",
      ref: "origin/develop",
    });

    transport = respond(makeResult("reset"));
    await postWorkspaceGitReset("room-1", { sha: "5f88f590", mode: "mixed" });
    expect(transport.mock.calls[0][0].url).toBe("/api/room/room-1/workspace/git/reset");
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "main",
      sha: "5f88f590",
      mode: "mixed",
    });

    transport = respond(makeResult("continue"));
    await postWorkspaceGitContinue("room-1", { rootId: "channel:ch-wb" });
    expect(transport.mock.calls[0][0].url).toBe("/api/room/room-1/workspace/git/continue");
    expect(JSON.parse(String(transport.mock.calls[0][0].data))).toEqual({
      rootId: "channel:ch-wb",
    });

    // Client-side validation guards
    await expect(postWorkspaceGitStashApply("room-1", { index: -1 })).rejects.toMatchObject({
      kind: "contract_mismatch",
    });
    await expect(
      postWorkspaceGitStashBranch("room-1", { index: 0, name: "  " }),
    ).rejects.toMatchObject({ kind: "contract_mismatch" });
    await expect(
      postWorkspaceGitCreateTag("room-1", { name: "v1.0.0", annotated: true, message: "   " }),
    ).rejects.toMatchObject({ kind: "contract_mismatch" });
    await expect(
      postWorkspaceGitRenameBranch("room-1", { oldName: "a", newName: "" }),
    ).rejects.toMatchObject({ kind: "contract_mismatch" });
    await expect(
      postWorkspaceGitDeleteRemoteBranch("room-1", { remote: " ", branch: "feat" }),
    ).rejects.toMatchObject({ kind: "contract_mismatch" });
    await expect(
      postWorkspaceGitReset("room-1", {
        sha: "5f88f590",
        mode: "invalid" as unknown as "soft",
      }),
    ).rejects.toMatchObject({ kind: "contract_mismatch" });

    // Semantic error propagation for new Stage 2 error codes
    apiClient.defaults.adapter = vi.fn(async (config: InternalAxiosRequestConfig) => {
      throw new axios.AxiosError("Not Found", "ERR_BAD_REQUEST", config, undefined, {
        config,
        data: {
          code: "workspace_git_stash_not_found",
          error: "Stash stash@{9} was not found.",
          requestId: "req_stash_404",
        },
        status: 404,
        statusText: "",
        headers: { "content-type": "application/json" },
      });
    }) as AxiosAdapter;
    await expect(postWorkspaceGitStashPop("room-1", { index: 9 })).rejects.toMatchObject({
      kind: "http_error",
      status: 404,
      code: "workspace_git_stash_not_found",
      requestId: "req_stash_404",
    });

    apiClient.defaults.adapter = vi.fn(async (config: InternalAxiosRequestConfig) => {
      throw new axios.AxiosError("Conflict", "ERR_BAD_REQUEST", config, undefined, {
        config,
        data: {
          code: "workspace_git_tag_exists",
          error: "Tag v1.0.0 already exists.",
          requestId: "req_tag_409",
        },
        status: 409,
        statusText: "",
        headers: { "content-type": "application/json" },
      });
    }) as AxiosAdapter;
    await expect(postWorkspaceGitCreateTag("room-1", { name: "v1.0.0" })).rejects.toMatchObject({
      kind: "http_error",
      status: 409,
      code: "workspace_git_tag_exists",
      requestId: "req_tag_409",
    });
  });

  it("validates optional checkedOutWorktree metadata on git refs, log, and commit detail responses", async () => {
    const channelWorktree = {
      rootId: "channel:ch-wt",
      channelId: "ch-wt",
      channelName: "feat-collab",
      label: "conflua-feat-collab",
      isMain: false,
      isCurrentRoot: false,
    };
    const externalWorktree = {
      rootId: null,
      channelId: null,
      channelName: null,
      label: "external-wt",
      isMain: false,
      isCurrentRoot: false,
    };

    const refsWithWorktree: WorkspaceGitRefsResponse = {
      ...GIT_REFS_FIXTURE,
      refs: [
        { ...GIT_REFS_FIXTURE.refs[0]!, checkedOutWorktree: channelWorktree },
        { ...GIT_REFS_FIXTURE.refs[1]!, checkedOutWorktree: null },
      ],
    };
    respond(refsWithWorktree);
    await expect(fetchWorkspaceGitRefs("room-1", { rootId: "main" })).resolves.toEqual(
      refsWithWorktree,
    );

    const logWithWorktree: WorkspaceGitLogResponse = {
      ...GIT_LOG_FIXTURE,
      commits: [
        {
          ...GIT_LOG_FIXTURE.commits[0]!,
          refs: [{ ...GIT_LOG_FIXTURE.commits[0]!.refs[0]!, checkedOutWorktree: externalWorktree }],
        },
      ],
    };
    respond(logWithWorktree);
    await expect(fetchWorkspaceGitLog("room-1", { rootId: "main" })).resolves.toEqual(
      logWithWorktree,
    );

    const detailWithWorktree: WorkspaceGitCommitDetailResponse = {
      ...GIT_COMMIT_DETAIL_FIXTURE,
      refs: [
        {
          name: "feat/collab",
          fullName: "refs/heads/feat/collab",
          kind: "local",
          isHead: false,
          remote: null,
          checkedOutWorktree: channelWorktree,
        },
      ],
    };
    respond(detailWithWorktree);
    await expect(
      fetchWorkspaceGitCommitDetail("room-1", { rootId: "main", sha: "d571d62c" }),
    ).resolves.toEqual(detailWithWorktree);

    // Rejects malformed checkedOutWorktree payloads
    respond({
      ...GIT_REFS_FIXTURE,
      refs: [
        {
          ...GIT_REFS_FIXTURE.refs[0]!,
          checkedOutWorktree: { ...channelWorktree, label: "" },
        },
      ],
    });
    await expect(fetchWorkspaceGitRefs("room-1", { rootId: "main" })).rejects.toMatchObject({
      kind: "contract_mismatch",
    });

    respond({
      ...GIT_LOG_FIXTURE,
      commits: [
        {
          ...GIT_LOG_FIXTURE.commits[0]!,
          refs: [
            {
              ...GIT_LOG_FIXTURE.commits[0]!.refs[0]!,
              checkedOutWorktree: { ...channelWorktree, isCurrentRoot: "no" },
            },
          ],
        },
      ],
    });
    await expect(fetchWorkspaceGitLog("room-1", { rootId: "main" })).rejects.toMatchObject({
      kind: "contract_mismatch",
    });
  });
});
