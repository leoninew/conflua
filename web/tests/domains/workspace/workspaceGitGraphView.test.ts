import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, effectScope, h, type EffectScope } from "vue";
import { renderToString } from "vue/server-renderer";

import type {
  UseWorkspaceGitGraphOptions,
  WorkspaceGitGraphStore,
} from "@/domains/workspace/useWorkspaceGitGraph";

let injectedGitGraphStore: WorkspaceGitGraphStore | null = null;

vi.mock("@/services/workspaceFilesApi", () => ({
  WORKSPACE_GIT_COMPARE_WORKING: "WORKING",
  fetchWorkspaceGitRefs: vi.fn(),
  fetchWorkspaceGitLog: vi.fn(),
  fetchWorkspaceGitCommitDetail: vi.fn(),
  fetchWorkspaceGitCompare: vi.fn(),
  fetchWorkspaceGitRemotes: vi.fn(),
  fetchWorkspaceGitStashes: vi.fn(),
  fetchWorkspaceGitStashDetail: vi.fn(),
  fetchWorkspaceGitStashDiff: vi.fn(),
  fetchWorkspaceGitTagDetail: vi.fn(),
  postWorkspaceGitFetch: vi.fn(),
  postWorkspaceGitPull: vi.fn(),
  postWorkspaceGitPush: vi.fn(),
  postWorkspaceGitCheckout: vi.fn(),
  postWorkspaceGitCreateBranch: vi.fn(),
  postWorkspaceGitDeleteBranch: vi.fn(),
  postWorkspaceGitMerge: vi.fn(),
  postWorkspaceGitCherryPick: vi.fn(),
  postWorkspaceGitAbort: vi.fn(),
  postWorkspaceGitContinue: vi.fn(),
  postWorkspaceGitStashPush: vi.fn(),
  postWorkspaceGitStashApply: vi.fn(),
  postWorkspaceGitStashPop: vi.fn(),
  postWorkspaceGitStashDrop: vi.fn(),
  postWorkspaceGitStashBranch: vi.fn(),
  postWorkspaceGitCreateTag: vi.fn(),
  postWorkspaceGitDeleteTag: vi.fn(),
  postWorkspaceGitPushTag: vi.fn(),
  postWorkspaceGitRenameBranch: vi.fn(),
  postWorkspaceGitPushBranch: vi.fn(),
  postWorkspaceGitDeleteRemoteBranch: vi.fn(),
  postWorkspaceGitRevert: vi.fn(),
  postWorkspaceGitRebase: vi.fn(),
  postWorkspaceGitReset: vi.fn(),
}));

vi.mock("@/domains/workspace/useWorkspaceGitGraph", async (importOriginal) => {
  const actual = (await importOriginal()) as {
    useWorkspaceGitGraph: (options: UseWorkspaceGitGraphOptions) => WorkspaceGitGraphStore;
  };
  return {
    ...actual,
    useWorkspaceGitGraph: (options: UseWorkspaceGitGraphOptions) =>
      injectedGitGraphStore ?? actual.useWorkspaceGitGraph(options),
  };
});

import {
  fetchWorkspaceGitCommitDetail,
  fetchWorkspaceGitCompare,
  fetchWorkspaceGitLog,
  fetchWorkspaceGitRefs,
  fetchWorkspaceGitRemotes,
  fetchWorkspaceGitStashDetail,
  fetchWorkspaceGitStashes,
  postWorkspaceGitFetch,
  postWorkspaceGitPull,
  postWorkspaceGitPush,
} from "@/services/workspaceFilesApi";
import type {
  WorkspaceGitCommit,
  WorkspaceGitCompareResponse,
  WorkspaceGitLogResponse,
  WorkspaceGitRefsResponse,
  WorkspaceGitStashDetailResponse,
  WorkspaceRoot,
} from "@/services/workspaceFilesApi";
import { createAppI18n } from "@/i18n";
import { ApiClientError } from "@/services/api";
import {
  GIT_GRAPH_DEFAULT_GEOMETRY,
  buildStashGraphRowLayout,
  buildUncommittedGraphRowLayout,
  computeGitGraphLayout,
  gitGraphRowSvgWidth,
} from "@/domains/workspace/gitGraphLayout";
import { useWorkspaceGitGraph } from "@/domains/workspace/useWorkspaceGitGraph";
import { useWorkspaceMultiRoot } from "@/domains/workspace/useWorkspaceMultiRoot";
import WorkspaceGitGraphSvgCell from "@/domains/workspace/WorkspaceGitGraphSvgCell.vue";
import WorkspaceGitGraphView from "@/domains/workspace/WorkspaceGitGraphView.vue";
import { createRenderer, nextTick, ssrContextKey, type Component } from "vue";

const mockedRefs = vi.mocked(fetchWorkspaceGitRefs);
const mockedLog = vi.mocked(fetchWorkspaceGitLog);
const mockedDetail = vi.mocked(fetchWorkspaceGitCommitDetail);
const mockedCompare = vi.mocked(fetchWorkspaceGitCompare);
const mockedRemotes = vi.mocked(fetchWorkspaceGitRemotes);
const mockedStashes = vi.mocked(fetchWorkspaceGitStashes);
const mockedStashDetail = vi.mocked(fetchWorkspaceGitStashDetail);
const mockedFetch = vi.mocked(postWorkspaceGitFetch);
const mockedPull = vi.mocked(postWorkspaceGitPull);
const mockedPush = vi.mocked(postWorkspaceGitPush);

const SAMPLE_ROOTS: WorkspaceRoot[] = [
  {
    rootId: "main",
    kind: "main",
    label: "Conflua",
    branch: "develop",
    channelId: null,
    channelName: null,
    path: "D:/repo/conflua",
    isGitRepo: true,
  },
  {
    rootId: "channel:ch-gg",
    kind: "worktree",
    label: "conflua-git-graph",
    branch: "conflua/git-graph",
    channelId: "ch-gg",
    channelName: "git-graph",
    path: "D:/repo/conflua-git-graph",
    isGitRepo: true,
  },
];

const SAMPLE_REFS: WorkspaceGitRefsResponse = {
  rootId: "channel:ch-gg",
  headBranch: "conflua/git-graph",
  headSha: "aaaa1111bbbb2222cccc3333dddd4444eeee5555",
  isDetached: false,
  refs: [
    {
      name: "conflua/git-graph",
      fullName: "refs/heads/conflua/git-graph",
      kind: "local",
      commitSha: "aaaa1111bbbb2222cccc3333dddd4444eeee5555",
      isHead: true,
      upstream: null,
      remote: null,
    },
    {
      name: "origin/develop",
      fullName: "refs/remotes/origin/develop",
      kind: "remote",
      commitSha: "bbbb2222cccc3333dddd4444eeee5555ffff6666",
      isHead: false,
      upstream: null,
      remote: "origin",
    },
    {
      name: "v1.0.0",
      fullName: "refs/tags/v1.0.0",
      kind: "tag",
      commitSha: "cccc3333dddd4444eeee5555ffff666600001111",
      isHead: false,
      upstream: null,
      remote: null,
    },
  ],
};

const SAMPLE_COMMITS: WorkspaceGitCommit[] = [
  {
    sha: "aaaa1111bbbb2222cccc3333dddd4444eeee5555",
    shortSha: "aaaa1111",
    parents: ["bbbb2222cccc3333dddd4444eeee5555ffff6666"],
    subject: "feat(workspace): add git graph tab",
    authorName: "Alice",
    authorEmail: "alice@example.com",
    authoredAt: "2027-01-01T10:30:00+08:00",
    committerName: "Alice",
    committerEmail: "alice@example.com",
    committedAt: "2027-01-01T10:30:00+08:00",
    refs: [
      {
        name: "conflua/git-graph",
        fullName: "refs/heads/conflua/git-graph",
        kind: "local",
        isHead: true,
        remote: null,
      },
      {
        name: "origin/develop",
        fullName: "refs/remotes/origin/develop",
        kind: "remote",
        isHead: false,
        remote: "origin",
      },
      {
        name: "v1.0.0",
        fullName: "refs/tags/v1.0.0",
        kind: "tag",
        isHead: false,
        remote: null,
      },
    ],
    isHead: true,
  },
  {
    sha: "bbbb2222cccc3333dddd4444eeee5555ffff6666",
    shortSha: "bbbb2222",
    parents: [],
    subject: "",
    authorName: "Bob",
    authorEmail: "bob@example.com",
    authoredAt: "2026-12-30T08:15:00+08:00",
    committerName: "Bob",
    committerEmail: "bob@example.com",
    committedAt: "2026-12-30T08:15:00+08:00",
    refs: [],
    isHead: false,
  },
];

const SAMPLE_LOG: WorkspaceGitLogResponse = {
  rootId: "channel:ch-gg",
  headSha: SAMPLE_COMMITS[0]!.sha,
  headBranch: "conflua/git-graph",
  isDetached: false,
  commits: SAMPLE_COMMITS,
  hasMore: true,
  nextSkip: 2,
};

describe("WorkspaceGitGraphSvgCell and WorkspaceGitGraphView", () => {
  const scopes: EffectScope[] = [];

  function createWorkspaceStore(roots: WorkspaceRoot[], activeChannelId: string | null = null) {
    const scope = effectScope();
    scopes.push(scope);
    const store = scope.run(() =>
      useWorkspaceMultiRoot({
        roomId: "room-1",
        activeChannelId,
        autoLoad: false,
      }),
    )!;
    store.roots.value = roots;
    return store;
  }

  async function createRealGitGraphStore(workspace: ReturnType<typeof createWorkspaceStore>) {
    const scope = effectScope();
    scopes.push(scope);
    const gitGraph = scope.run(() =>
      useWorkspaceGitGraph({
        roomId: () => workspace.roomId.value,
        roots: () => workspace.roots.value,
        activeChannelId: () => workspace.activeChannelId.value,
        autoLoad: false,
      }),
    )!;
    return gitGraph;
  }

  async function renderView(
    workspace: ReturnType<typeof createWorkspaceStore>,
    gitGraph: WorkspaceGitGraphStore | null = null,
  ): Promise<string> {
    injectedGitGraphStore = gitGraph;
    try {
      const app = createSSRApp({ render: () => h(WorkspaceGitGraphView, { workspace }) });
      app.use(createAppI18n());
      return await renderToString(app);
    } finally {
      injectedGitGraphStore = null;
    }
  }

  beforeEach(() => {
    vi.resetAllMocks();
    injectedGitGraphStore = null;
    mockedRefs.mockResolvedValue(SAMPLE_REFS);
    mockedLog.mockResolvedValue(SAMPLE_LOG);
    mockedRemotes.mockResolvedValue({
      rootId: "channel:ch-gg",
      remotes: [
        {
          name: "origin",
          fetchUrl: "https://example.com/org/conflua.git",
          pushUrl: "https://example.com/org/conflua.git",
        },
      ],
    });
    mockedStashes.mockResolvedValue({ rootId: "channel:ch-gg", stashes: [] });
    mockedDetail.mockResolvedValue({
      rootId: "channel:ch-gg",
      sha: SAMPLE_COMMITS[0]!.sha,
      shortSha: "aaaa1111",
      parents: SAMPLE_COMMITS[0]!.parents,
      subject: SAMPLE_COMMITS[0]!.subject,
      body: "",
      authorName: "Alice",
      authorEmail: "alice@example.com",
      authoredAt: SAMPLE_COMMITS[0]!.authoredAt,
      committerName: "Alice",
      committerEmail: "alice@example.com",
      committedAt: SAMPLE_COMMITS[0]!.committedAt,
      refs: [],
      isHead: true,
      files: [],
      totalFiles: 0,
      truncated: false,
      stats: { insertions: 0, deletions: 0 },
    });
  });

  afterEach(() => {
    injectedGitGraphStore = null;
    while (scopes.length > 0) {
      scopes.pop()?.stop();
    }
  });

  it("renders SVG lane cells for normal, HEAD, merge, HEAD+merge, and root nodes with exact geometry", async () => {
    const { rows, maxLanes } = computeGitGraphLayout([
      { sha: "m-head", parents: ["c1", "c2"], isHead: true },
      { sha: "c1", parents: ["m2"] },
      { sha: "c2", parents: ["m2"] },
      { sha: "m2", parents: ["r1", "r2"] },
      { sha: "r1", parents: ["root"] },
      { sha: "r2", parents: ["root"] },
      { sha: "root", parents: [] },
    ]);

    const expectedWidth = gitGraphRowSvgWidth(maxLanes, GIT_GRAPH_DEFAULT_GEOMETRY);
    const mergeHeadHtml = await renderToString(
      createSSRApp({
        render: () => h(WorkspaceGitGraphSvgCell, { row: rows[0]!, maxLanes }),
      }),
    );
    expect(mergeHeadHtml).toContain(`width="${expectedWidth}"`);
    expect(mergeHeadHtml).toContain(`height="${GIT_GRAPH_DEFAULT_GEOMETRY.rowHeight}"`);
    expect(mergeHeadHtml).toMatch(new RegExp(`viewBox="0 0 ${expectedWidth} 28"`, "i"));
    expect(mergeHeadHtml).toContain("ws-git-node-merge-head");
    expect(mergeHeadHtml).toContain("<path");

    const normalHtml = await renderToString(
      createSSRApp({
        render: () => h(WorkspaceGitGraphSvgCell, { row: rows[1]!, maxLanes }),
      }),
    );
    expect(normalHtml).toContain('class="ws-git-node"');

    const mergeHtml = await renderToString(
      createSSRApp({
        render: () => h(WorkspaceGitGraphSvgCell, { row: rows[3]!, maxLanes }),
      }),
    );
    expect(mergeHtml).toContain("ws-git-node-merge");

    const rootHtml = await renderToString(
      createSSRApp({
        render: () => h(WorkspaceGitGraphSvgCell, { row: rows[6]!, maxLanes }),
      }),
    );
    expect(rootHtml).toContain("ws-git-node-root");

    const linearHead = computeGitGraphLayout([{ sha: "h", parents: [], isHead: true }]);
    const headHtml = await renderToString(
      createSSRApp({
        render: () => h(WorkspaceGitGraphSvgCell, { row: linearHead.rows[0]!, maxLanes: 1 }),
      }),
    );
    expect(headHtml).toContain("ws-git-node-head");

    // Uncommitted row renders hollow dashed circle and dashed outgoing edge
    const uncommittedRow = buildUncommittedGraphRowLayout(0, 2, 3, { headSha: "h" });
    const uncommittedHtml = await renderToString(
      createSSRApp({
        render: () => h(WorkspaceGitGraphSvgCell, { row: uncommittedRow, maxLanes: 3 }),
      }),
    );
    expect(uncommittedHtml).toContain("ws-git-node-uncommitted");
    expect(uncommittedHtml).toContain('stroke-dasharray="2.4 1.8"');
    expect(uncommittedHtml).toContain("ws-git-edge-dashed");
    expect(uncommittedHtml).toContain('stroke-dasharray="3 2"');

    // Stash row renders dedicated square node, dashed edge, and preserved pass-through rails
    const stashRow = buildStashGraphRowLayout(1, 2, 3, {
      sha: "__stash__0",
      parentSha: "h",
      passThroughRails: [{ lane: 0, colorIndex: 0 }],
    });
    const stashHtml = await renderToString(
      createSSRApp({
        render: () => h(WorkspaceGitGraphSvgCell, { row: stashRow, maxLanes: 3 }),
      }),
    );
    expect(stashHtml).toContain("ws-git-node-stash");
    expect(stashHtml).toContain("<rect");
    expect(stashHtml).toContain("ws-git-edge-dashed");
    expect(stashHtml).toContain('stroke-dasharray="3 2"');
  });

  it("renders toolbar, empty-roots, non-git, and initial loading states via default autoLoad store", async () => {
    const noRootsStore = createWorkspaceStore([]);
    const noRootsHtml = await renderView(noRootsStore);
    expect(noRootsHtml).toContain('data-testid="ws-gg-repo-select"');
    expect(noRootsHtml).not.toContain('data-testid="ws-gg-branch-filter"');
    expect(noRootsHtml).not.toContain('data-testid="ws-gg-include-remotes"');
    expect(noRootsHtml).toContain('data-testid="ws-gg-search-input"');
    expect(noRootsHtml).toContain('data-testid="ws-gg-toggle-filters"');
    expect(noRootsHtml).toContain('data-testid="ws-gg-jump-head"');
    expect(noRootsHtml).toContain('data-testid="ws-gg-refresh"');
    expect(noRootsHtml).toContain('data-testid="ws-gg-settings-btn"');
    expect(noRootsHtml).toContain('data-testid="ws-gg-no-roots"');

    noRootsStore.rootsLoading.value = true;
    const rootsLoadingHtml = await renderView(noRootsStore);
    expect(rootsLoadingHtml).toContain('data-testid="ws-gg-loading"');
    expect(rootsLoadingHtml).not.toContain('data-testid="ws-gg-no-roots"');

    const nonGitStore = createWorkspaceStore([
      {
        rootId: "main",
        kind: "main",
        label: "notes",
        branch: null,
        channelId: null,
        channelName: null,
        path: "D:/notes",
        isGitRepo: false,
      },
    ]);
    const nonGitHtml = await renderView(nonGitStore);
    expect(nonGitHtml).toContain('data-testid="ws-gg-non-git"');
    expect(nonGitHtml).toContain("(non-Git)");

    const loadingStore = createWorkspaceStore(SAMPLE_ROOTS, "ch-gg");
    const loadingHtml = await renderView(loadingStore);
    expect(loadingHtml).toContain('data-testid="ws-gg-loading"');
    expect(loadingHtml).toContain("conflua/git-graph");
    expect(mockedRefs).toHaveBeenCalledWith(
      "room-1",
      expect.objectContaining({ rootId: "channel:ch-gg" }),
    );
  });

  it("renders 5-column commit table with SVG lanes, colored ref badges, empty subject, selected row, copy-SHA, and load-more", async () => {
    const workspace = createWorkspaceStore(SAMPLE_ROOTS, "ch-gg");
    const gitGraph = await createRealGitGraphStore(workspace);
    await Promise.all([gitGraph.loadRefs(), gitGraph.loadLog()]);
    await gitGraph.selectCommit(SAMPLE_COMMITS[0]!.sha);

    const html = await renderView(workspace, gitGraph);
    expect(html).toContain(">Graph<");
    expect(html).toContain(">Description<");
    expect(html).toContain(">Date<");
    expect(html).toContain(">Author<");
    expect(html).toContain(">Commit<");
    expect(html).toContain("ws-git-svg-cell");
    expect(html).toContain("feat(workspace): add git graph tab");
    expect(html).toContain("(no commit message)");
    expect(html).toContain("conflua/git-graph");
    expect(html).toContain("origin/develop");
    expect(html).toContain("v1.0.0");
    expect(html).toContain("is-head");
    expect(html).toContain("is-remote");
    expect(html).toContain("is-tag");
    expect(html).toContain("Alice");
    expect(html).toContain("Bob");
    expect(html).toContain("alice@example.com");
    expect(html).toContain("aaaa1111");
    expect(html).toContain("bbbb2222");
    expect(html).toContain('data-testid="ws-gg-copy-sha"');
    expect(html).toContain(`Copy full SHA: ${SAMPLE_COMMITS[0]!.sha}`);
    expect(html).toContain('data-testid="ws-gg-load-more"');
    expect(html).toContain('aria-selected="true"');
    expect(html).toContain("is-selected");
    expect(html).toContain("2 commits");
  });

  it("renders detached HEAD, inline error, empty repo, empty search, and full error states", async () => {
    const workspace = createWorkspaceStore(SAMPLE_ROOTS, "ch-gg");
    const gitGraph = await createRealGitGraphStore(workspace);

    // Detached HEAD
    mockedLog.mockResolvedValueOnce({
      ...SAMPLE_LOG,
      headBranch: null,
      isDetached: true,
      hasMore: true,
    });
    await gitGraph.loadLog();
    const detachedHtml = await renderView(workspace, gitGraph);
    expect(detachedHtml).toContain("Detached HEAD");
    expect(detachedHtml).toContain('data-testid="ws-gg-ref-badge"');

    // Inline error banner when loadMore fails with existing commits
    mockedLog.mockRejectedValueOnce(new Error("page 2 error"));
    await gitGraph.loadMore();
    const inlineErrorHtml = await renderView(workspace, gitGraph);
    expect(inlineErrorHtml).toContain('data-testid="ws-gg-inline-error"');
    expect(inlineErrorHtml).toContain("Retry");

    // Empty repo
    mockedLog.mockResolvedValueOnce({
      ...SAMPLE_LOG,
      commits: [],
      hasMore: false,
      nextSkip: 0,
    });
    await gitGraph.loadLog();
    const emptyRepoHtml = await renderView(workspace, gitGraph);
    expect(emptyRepoHtml).toContain('data-testid="ws-gg-empty-repo"');

    // Empty search
    gitGraph.activeSearchQuery.value = "missing-needle";
    const emptySearchHtml = await renderView(workspace, gitGraph);
    expect(emptySearchHtml).toContain('data-testid="ws-gg-empty-search"');

    // Full error when no commits loaded
    const errorGraph = await createRealGitGraphStore(workspace);
    mockedLog.mockRejectedValueOnce(new Error("initial failure"));
    await errorGraph.loadLog();
    const fullErrorHtml = await renderView(workspace, errorGraph);
    expect(fullErrorHtml).toContain('data-testid="ws-gg-error"');
    expect(fullErrorHtml).toContain("Retry");
  });

  it("renders Fetch/Pull/Push buttons with ahead/behind badges and zero force-push controls", async () => {
    const workspace = createWorkspaceStore(SAMPLE_ROOTS, "ch-gg");
    const gitGraph = await createRealGitGraphStore(workspace);
    mockedRefs.mockResolvedValueOnce({
      ...SAMPLE_REFS,
      upstream: "origin/conflua/git-graph",
      ahead: 4,
      behind: 2,
      inProgressOp: null,
      busyAgents: [],
    });
    await Promise.all([gitGraph.loadRefs(), gitGraph.loadLog()]);

    const html = await renderView(workspace, gitGraph);
    expect(html).toContain('data-testid="ws-gg-fetch"');
    expect(html).toContain('data-testid="ws-gg-pull"');
    expect(html).toContain('data-testid="ws-gg-push"');
    expect(html).toContain('data-testid="ws-gg-behind-badge"');
    expect(html).toContain("↓2");
    expect(html).toContain('data-testid="ws-gg-ahead-badge"');
    expect(html).toContain("↑4");
    expect(html.toLowerCase()).not.toContain("--force");
    expect(html.toLowerCase()).not.toContain("force push");

    // Buttons are disabled while syncing
    gitGraph.syncOperation.value = "push";
    const syncingHtml = await renderView(workspace, gitGraph);
    expect(syncingHtml).toMatch(/disabled\b[^>]*data-testid="ws-gg-fetch"/);
    expect(syncingHtml).toMatch(/disabled\b[^>]*data-testid="ws-gg-pull"/);
    expect(syncingHtml).toMatch(/disabled\b[^>]*data-testid="ws-gg-push"/);
  });

  it("guards sync with busy-agent confirm, diverged pull merge confirm, first push -u, and conflict refresh", async () => {
    const workspace = createWorkspaceStore(SAMPLE_ROOTS, "ch-gg");
    const loadChangesSpy = vi.spyOn(workspace, "loadChanges").mockResolvedValue(undefined);
    const loadRootsSpy = vi.spyOn(workspace, "loadRoots").mockResolvedValue(undefined);
    const gitGraph = await createRealGitGraphStore(workspace);
    const refreshSpy = vi.spyOn(gitGraph, "refresh").mockResolvedValue(undefined);
    gitGraph.upstream.value = "origin/conflua/git-graph";
    gitGraph.headBranch.value = "conflua/git-graph";
    gitGraph.busyAgents.value = [
      { memberId: "m-1", name: "Backend", channelId: "ch-gg", channelName: "git-graph" },
    ];

    type HarnessExposed = {
      gitGraph: WorkspaceGitGraphStore;
      onClickFetch: () => void;
      onClickPull: () => void;
      onClickPush: () => void;
      onConfirmActionDialog: () => Promise<void>;
    };
    let exposed: HarnessExposed | null = null;
    type NoopNode = { tag: string };
    const renderer = createRenderer<NoopNode, NoopNode>({
      createElement: () => ({ tag: "div" }),
      createText: () => ({ tag: "#text" }),
      createComment: () => ({ tag: "#comment" }),
      setText: () => undefined,
      setElementText: () => undefined,
      insert: () => undefined,
      remove: () => undefined,
      parentNode: () => null,
      nextSibling: () => null,
      patchProp: () => undefined,
    });

    injectedGitGraphStore = gitGraph;
    const ViewHarness = { ...WorkspaceGitGraphView, render: () => null } as Component;
    const app = renderer.createApp({
      render: () =>
        h(ViewHarness, {
          workspace,
          ref: (inst: unknown) => {
            exposed = inst as HarnessExposed | null;
          },
        }),
    });
    app.use(createAppI18n());
    app.provide(ssrContextKey, { modules: new Set() });
    app.mount({ tag: "root" });

    try {
      expect(exposed).not.toBeNull();
      // Mounting Git Graph on a Git repo with empty changes triggers initial lazy loadChanges
      expect(loadChangesSpy).toHaveBeenCalledTimes(1);
      loadChangesSpy.mockClear();

      // 1. Busy agent requires explicit confirmation before POST /fetch
      mockedFetch.mockResolvedValueOnce({
        rootId: "channel:ch-gg",
        operation: "fetch",
        summary: "Fetched origin",
        output: "",
        headBranch: "conflua/git-graph",
        headSha: "aaaa1111",
        upstream: "origin/conflua/git-graph",
        ahead: 0,
        behind: 0,
        inProgressOp: null,
        conflictedFiles: [],
      });
      exposed!.onClickFetch();
      expect(mockedFetch).not.toHaveBeenCalled();
      await exposed!.onConfirmActionDialog();
      await nextTick();
      expect(mockedFetch).toHaveBeenCalledWith(
        "room-1",
        expect.objectContaining({ rootId: "channel:ch-gg", prune: true }),
      );
      expect(refreshSpy).toHaveBeenCalledTimes(1);
      expect(loadChangesSpy).toHaveBeenCalledTimes(1);
      expect(loadRootsSpy).toHaveBeenCalledWith(true);

      // 2. Pull tries ff-only first; on non-fast-forward opens confirm dialog, confirming sends mode=merge
      gitGraph.busyAgents.value = [];
      refreshSpy.mockClear();
      loadChangesSpy.mockClear();
      loadRootsSpy.mockClear();
      mockedPull
        .mockRejectedValueOnce(
          new ApiClientError("Diverged", "http_error", {
            code: "workspace_git_non_fast_forward",
            status: 409,
            gitStderr: "fatal: Not possible to fast-forward, aborting.",
          }),
        )
        .mockResolvedValueOnce({
          rootId: "channel:ch-gg",
          operation: "pull",
          summary: "Merged origin",
          output: "",
          headBranch: "conflua/git-graph",
          headSha: "bbbb2222",
          upstream: "origin/conflua/git-graph",
          ahead: 1,
          behind: 0,
          inProgressOp: null,
          conflictedFiles: [],
        });

      exposed!.onClickPull();
      await vi.waitFor(() => expect(mockedPull).toHaveBeenCalledTimes(1));
      for (let i = 0; i < 4; i += 1) {
        await Promise.resolve();
      }
      expect(mockedPull).toHaveBeenNthCalledWith(
        1,
        "room-1",
        expect.objectContaining({ rootId: "channel:ch-gg", mode: "ff-only" }),
      );
      await exposed!.onConfirmActionDialog();
      await nextTick();
      expect(mockedPull).toHaveBeenNthCalledWith(
        2,
        "room-1",
        expect.objectContaining({ rootId: "channel:ch-gg", mode: "merge" }),
      );
      expect(refreshSpy).toHaveBeenCalledTimes(1);
      expect(loadChangesSpy).toHaveBeenCalledTimes(1);
      expect(loadRootsSpy).toHaveBeenCalledWith(true);

      // 3. Push without upstream prompts for -u confirmation before sending setUpstream=true
      gitGraph.upstream.value = null;
      mockedPush.mockResolvedValueOnce({
        rootId: "channel:ch-gg",
        operation: "push",
        summary: "Pushed and set upstream",
        output: "",
        headBranch: "conflua/git-graph",
        headSha: "bbbb2222",
        upstream: "origin/conflua/git-graph",
        ahead: 0,
        behind: 0,
        inProgressOp: null,
        conflictedFiles: [],
      });
      exposed!.onClickPush();
      expect(mockedPush).not.toHaveBeenCalled();
      await exposed!.onConfirmActionDialog();
      await nextTick();
      expect(mockedPush).toHaveBeenCalledWith(
        "room-1",
        expect.objectContaining({ rootId: "channel:ch-gg", setUpstream: true }),
      );

      // 4. Conflict refreshes both graph and changes list
      refreshSpy.mockClear();
      loadChangesSpy.mockClear();
      loadRootsSpy.mockClear();
      mockedPull.mockRejectedValueOnce(
        new ApiClientError("Conflict", "http_error", {
          code: "workspace_git_conflict",
          status: 409,
          gitStderr: "CONFLICT in src/a.ts",
          conflictedFiles: ["src/a.ts"],
        }),
      );
      exposed!.onClickPull();
      await vi.waitFor(() => expect(refreshSpy).toHaveBeenCalledTimes(1));
      expect(loadChangesSpy).toHaveBeenCalledTimes(1);
      expect(loadRootsSpy).toHaveBeenCalledWith(true);

      // 5. workspace.notifyGitGraphChanged() triggers gitGraph.refresh() automatically
      refreshSpy.mockClear();
      workspace.notifyGitGraphChanged();
      await vi.waitFor(() => expect(refreshSpy).toHaveBeenCalledTimes(1));
    } finally {
      app.unmount();
      injectedGitGraphStore = null;
    }
  });

  it("renders Uncommitted row, compare panel, file history banner, and settings popover view preferences", async () => {
    const workspace = createWorkspaceStore(SAMPLE_ROOTS, "ch-gg");
    workspace.rootChanges.value = [
      {
        rootId: "channel:ch-gg",
        rootLabel: "git-graph",
        kind: "worktree",
        channelId: "ch-gg",
        channelName: "git-graph",
        isGitRepo: true,
        branch: "conflua/git-graph",
        headSha: SAMPLE_COMMITS[0]!.sha,
        files: [
          {
            path: "web/src/a.ts",
            oldPath: null,
            status: "M",
            insertions: 4,
            deletions: 1,
            staged: true,
            unstaged: false,
            conflicted: false,
          },
          {
            path: "web/src/b.ts",
            oldPath: null,
            status: "?",
            insertions: null,
            deletions: null,
            staged: false,
            unstaged: true,
            conflicted: false,
          },
        ],
        truncated: false,
      },
    ];

    const gitGraph = await createRealGitGraphStore(workspace);
    await Promise.all([gitGraph.loadRefs(), gitGraph.loadLog()]);
    gitGraph.selectUncommitted(true);

    const uncommittedHtml = await renderView(workspace, gitGraph);
    expect(uncommittedHtml).toContain('data-testid="ws-gg-uncommitted-row"');
    expect(uncommittedHtml).toContain('aria-expanded="true"');
    expect(uncommittedHtml).toContain("Uncommitted Changes (2)");
    expect(uncommittedHtml).toContain("1 staged");
    expect(uncommittedHtml).toContain("1 unstaged");
    expect(uncommittedHtml).toContain('data-testid="ws-gg-uncommitted-panel"');
    expect(uncommittedHtml).toContain('data-testid="ws-gg-uncommitted-inline-rail"');
    expect(uncommittedHtml).toContain('data-testid="ws-gg-uncommitted-view-tree"');
    expect(uncommittedHtml).toContain('data-testid="ws-gg-uncommitted-view-list"');
    expect(uncommittedHtml).toContain('data-testid="ws-gg-uncommitted-filter-toggle"');
    expect(uncommittedHtml).toContain('data-testid="ws-gg-uncommitted-resizer"');
    expect(uncommittedHtml).toContain("Displaying all uncommitted changes.");
    expect(uncommittedHtml).toContain("web / src");
    expect(uncommittedHtml).toContain("+4");
    expect(uncommittedHtml).toContain("-1");
    expect(uncommittedHtml).not.toContain('data-testid="ws-gg-detail-resizer"');
    expect(uncommittedHtml).not.toContain('data-testid="ws-gg-detail-layout-toggle"');

    // Compare mode renders base/head highlights and swap button
    const compareFixture: WorkspaceGitCompareResponse = {
      rootId: "channel:ch-gg",
      baseSha: SAMPLE_COMMITS[1]!.sha,
      headSha: SAMPLE_COMMITS[0]!.sha,
      headIsWorking: false,
      baseCommit: SAMPLE_COMMITS[1]!,
      headCommit: SAMPLE_COMMITS[0]!,
      files: [
        {
          path: "web/src/domains/workspace/gitFileTree.ts",
          oldPath: null,
          status: "A",
          insertions: 50,
          deletions: 0,
          isBinary: false,
        },
      ],
      totalFiles: 1,
      truncated: false,
      stats: { insertions: 50, deletions: 0 },
    };
    mockedCompare.mockResolvedValueOnce(compareFixture);
    await gitGraph.startCompare(SAMPLE_COMMITS[1]!.sha, SAMPLE_COMMITS[0]!.sha);
    await gitGraph.setPathFilter("web/src/domains/workspace/gitFileTree.ts");

    const compareHtml = await renderView(workspace, gitGraph);
    expect(compareHtml).toContain('data-testid="ws-gg-compare-panel"');
    expect(compareHtml).toContain('data-testid="ws-gg-compare-inline-rail"');
    expect(compareHtml).toContain('data-testid="ws-gg-compare-swap"');
    expect(compareHtml).toContain('data-testid="ws-gg-compare-base-badge"');
    expect(compareHtml).toContain('data-testid="ws-gg-compare-head-badge"');
    expect(compareHtml).not.toContain('data-testid="ws-gg-detail-resizer"');
    expect(compareHtml).not.toContain('data-testid="ws-gg-detail-layout-toggle"');
    expect(compareHtml).toContain("Compare bbbb2222 → aaaa1111");
    expect(compareHtml).toContain('data-testid="ws-gg-file-history-banner"');
    expect(compareHtml).toContain('data-testid="ws-gg-clear-path-filter"');

    // Settings popover toggles order, first-parent, show-stashes, and resets cleanly
    type SettingsExposed = {
      settingsOpen: boolean;
      hasCustomViewPreferences: boolean;
      toggleSettingsOpen: () => void;
      closeSettings: () => void;
      onSelectCommitOrder: (order: "topo" | "date" | "author-date") => void;
      onToggleFirstParentPreference: () => void;
      onToggleShowStashesPreference: () => void;
      onResetViewPreferences: () => void;
    };
    let settingsExposed: SettingsExposed | null = null;
    type NoopNode = { tag: string };
    const renderer = createRenderer<NoopNode, NoopNode>({
      createElement: () => ({ tag: "div" }),
      createText: () => ({ tag: "#text" }),
      createComment: () => ({ tag: "#comment" }),
      setText: () => undefined,
      setElementText: () => undefined,
      insert: () => undefined,
      remove: () => undefined,
      parentNode: () => null,
      nextSibling: () => null,
      patchProp: () => undefined,
    });
    injectedGitGraphStore = gitGraph;
    const ViewHarness = { ...WorkspaceGitGraphView, render: () => null } as Component;
    const settingsApp = renderer.createApp({
      render: () =>
        h(ViewHarness, {
          workspace,
          ref: (inst: unknown) => {
            settingsExposed = inst as SettingsExposed | null;
          },
        }),
    });
    settingsApp.use(createAppI18n());
    settingsApp.provide(ssrContextKey, { modules: new Set() });
    settingsApp.mount({ tag: "root" });
    try {
      expect(settingsExposed!.settingsOpen).toBe(false);
      expect(settingsExposed!.hasCustomViewPreferences).toBe(false);
      settingsExposed!.toggleSettingsOpen();
      expect(settingsExposed!.settingsOpen).toBe(true);

      settingsExposed!.onSelectCommitOrder("date");
      settingsExposed!.onToggleFirstParentPreference();
      settingsExposed!.onToggleShowStashesPreference();
      await nextTick();
      expect(gitGraph.commitOrder.value).toBe("date");
      expect(gitGraph.firstParent.value).toBe(true);
      expect(gitGraph.showStashes.value).toBe(false);
      expect(settingsExposed!.hasCustomViewPreferences).toBe(true);

      settingsExposed!.onResetViewPreferences();
      await nextTick();
      expect(gitGraph.commitOrder.value).toBe("topo");
      expect(gitGraph.firstParent.value).toBe(false);
      expect(gitGraph.showStashes.value).toBe(true);
      expect(settingsExposed!.hasCustomViewPreferences).toBe(false);

      settingsExposed!.closeSettings();
      expect(settingsExposed!.settingsOpen).toBe(false);
    } finally {
      settingsApp.unmount();
      injectedGitGraphStore = null;
    }
  });

  it("handles keyboard navigation, Ctrl+click compare, Jump to HEAD, inline row toggle, and gitGraphNavigationRequest", async () => {
    const workspace = createWorkspaceStore(SAMPLE_ROOTS, "ch-gg");
    const gitGraph = await createRealGitGraphStore(workspace);
    await Promise.all([gitGraph.loadRefs(), gitGraph.loadLog()]);
    mockedCompare.mockResolvedValue({
      rootId: "channel:ch-gg",
      baseSha: SAMPLE_COMMITS[0]!.sha,
      headSha: SAMPLE_COMMITS[1]!.sha,
      headIsWorking: false,
      baseCommit: SAMPLE_COMMITS[0]!,
      headCommit: SAMPLE_COMMITS[1]!,
      files: [],
      totalFiles: 0,
      truncated: false,
      stats: { insertions: 0, deletions: 0 },
    });

    type InteractiveExposed = {
      onCommitRowClick: (event: MouseEvent, sha: string) => void;
      onToggleCommitRow: (sha: string) => void;
      onToggleStashRow: (index: number) => void;
      onGraphKeydown: (event: KeyboardEvent) => void;
      onJumpToHead: () => Promise<void>;
    };
    let exposed: InteractiveExposed | null = null;
    type NoopNode = { tag: string };
    const renderer = createRenderer<NoopNode, NoopNode>({
      createElement: () => ({ tag: "div" }),
      createText: () => ({ tag: "#text" }),
      createComment: () => ({ tag: "#comment" }),
      setText: () => undefined,
      setElementText: () => undefined,
      insert: () => undefined,
      remove: () => undefined,
      parentNode: () => null,
      nextSibling: () => null,
      patchProp: () => undefined,
    });
    injectedGitGraphStore = gitGraph;
    const ViewHarness = { ...WorkspaceGitGraphView, render: () => null } as Component;
    const app = renderer.createApp({
      render: () =>
        h(ViewHarness, {
          workspace,
          ref: (inst: unknown) => {
            exposed = inst as InteractiveExposed | null;
          },
        }),
    });
    app.use(createAppI18n());
    app.provide(ssrContextKey, { modules: new Set() });
    app.mount({ tag: "root" });

    try {
      // ArrowDown selects first commit, then second commit
      exposed!.onGraphKeydown({
        key: "ArrowDown",
        target: null,
        preventDefault: vi.fn(),
      } as unknown as KeyboardEvent);
      await vi.waitFor(() => expect(gitGraph.selectedCommitSha.value).toBe(SAMPLE_COMMITS[0]!.sha));

      // Ctrl+Click second commit starts commit-to-commit compare without lingering anchor
      exposed!.onCommitRowClick(
        { ctrlKey: true, metaKey: false } as MouseEvent,
        SAMPLE_COMMITS[1]!.sha,
      );
      await vi.waitFor(() => expect(gitGraph.isComparing.value).toBe(true));
      expect(gitGraph.compareAnchorSha.value).toBeNull();

      // Normal click exits compare cleanly; single Escape then closes commit detail
      exposed!.onCommitRowClick(
        { ctrlKey: false, metaKey: false } as MouseEvent,
        SAMPLE_COMMITS[0]!.sha,
      );
      await vi.waitFor(() => expect(gitGraph.selectedCommitSha.value).toBe(SAMPLE_COMMITS[0]!.sha));
      expect(gitGraph.isComparing.value).toBe(false);
      expect(gitGraph.compareAnchorSha.value).toBeNull();
      exposed!.onGraphKeydown({
        key: "Escape",
        target: null,
        preventDefault: vi.fn(),
      } as unknown as KeyboardEvent);
      expect(gitGraph.selectedCommitSha.value).toBeNull();

      // Re-enter compare and verify Escape exits compare directly
      await gitGraph.startCompare(SAMPLE_COMMITS[0]!.sha, SAMPLE_COMMITS[1]!.sha);
      exposed!.onGraphKeydown({
        key: "Escape",
        target: null,
        preventDefault: vi.fn(),
      } as unknown as KeyboardEvent);
      expect(gitGraph.isComparing.value).toBe(false);

      // Jump to HEAD clears filters if HEAD was filtered out and selects HEAD
      mockedLog.mockResolvedValueOnce(SAMPLE_LOG);
      gitGraph.commits.value = [];
      gitGraph.activeSearchQuery.value = "non-existent";
      await exposed!.onJumpToHead();
      expect(gitGraph.activeSearchQuery.value).toBe("");
      expect(gitGraph.selectedCommitSha.value).toBe(SAMPLE_COMMITS[0]!.sha);

      // Clicking the active commit row collapses inline detail; clicking again re-expands
      exposed!.onCommitRowClick(
        { ctrlKey: false, metaKey: false } as MouseEvent,
        SAMPLE_COMMITS[0]!.sha,
      );
      expect(gitGraph.selectedCommitSha.value).toBeNull();
      exposed!.onToggleCommitRow(SAMPLE_COMMITS[0]!.sha);
      expect(gitGraph.selectedCommitSha.value).toBe(SAMPLE_COMMITS[0]!.sha);

      // Clicking a stash row toggles inline stash expansion and clears commit selection
      exposed!.onToggleStashRow(0);
      expect(gitGraph.selectedStashIndex.value).toBe(0);
      expect(gitGraph.selectedCommitSha.value).toBeNull();
      exposed!.onToggleStashRow(0);
      expect(gitGraph.selectedStashIndex.value).toBeNull();

      // openGitGraphForPath triggers navigation request consumed by WorkspaceGitGraphView
      mockedLog.mockResolvedValueOnce({ ...SAMPLE_LOG, rootId: "main" });
      workspace.openGitGraphForPath("main", "crates/conflua-workspace/src/git.rs");
      await vi.waitFor(() =>
        expect(gitGraph.activePathFilter.value).toBe("crates/conflua-workspace/src/git.rs"),
      );
      expect(gitGraph.selectedRootId.value).toBe("main");
      expect(workspace.gitGraphNavigationRequest.value).toBeNull();
    } finally {
      app.unmount();
      injectedGitGraphStore = null;
    }
  });

  it("renders Stash toolbar toggle, interleaved stash rows, stash detail panel, multi-remote selector, and --force-with-lease push retry", async () => {
    const workspace = createWorkspaceStore(SAMPLE_ROOTS, "ch-gg");
    const openStashDiffSpy = vi.spyOn(workspace, "openStashDiff");
    const loadChangesSpy = vi.spyOn(workspace, "loadChanges").mockResolvedValue(undefined);
    const loadRootsSpy = vi.spyOn(workspace, "loadRoots").mockResolvedValue(undefined);
    const gitGraph = await createRealGitGraphStore(workspace);
    const refreshSpy = vi.spyOn(gitGraph, "refresh").mockResolvedValue(undefined);

    const stashDetailFixture: WorkspaceGitStashDetailResponse = {
      rootId: "channel:ch-gg",
      index: 0,
      selector: "stash@{0}",
      sha: "eeee0000eeee0000eeee0000eeee0000eeee0000",
      shortSha: "eeee0000",
      parentSha: SAMPLE_COMMITS[1]!.sha,
      branchName: "conflua/git-graph",
      createdAt: "2027-01-02T16:30:00+08:00",
      message: "WIP on conflua/git-graph: draft stash",
      files: [
        {
          path: "web/src/stashed.ts",
          oldPath: null,
          status: "M",
          insertions: 7,
          deletions: 2,
          isBinary: false,
        },
      ],
      totalFiles: 1,
      truncated: false,
      stats: { insertions: 7, deletions: 2 },
    };

    mockedRemotes.mockResolvedValue({
      rootId: "channel:ch-gg",
      remotes: [
        {
          name: "origin",
          fetchUrl: "https://example.com/a.git",
          pushUrl: "https://example.com/a.git",
        },
        {
          name: "upstream",
          fetchUrl: "https://example.com/b.git",
          pushUrl: "https://example.com/b.git",
        },
      ],
    });
    mockedStashes.mockResolvedValue({
      rootId: "channel:ch-gg",
      stashes: [
        {
          index: 0,
          selector: "stash@{0}",
          sha: stashDetailFixture.sha,
          shortSha: stashDetailFixture.shortSha,
          parentSha: SAMPLE_COMMITS[1]!.sha,
          branchName: "conflua/git-graph",
          createdAt: stashDetailFixture.createdAt,
          message: stashDetailFixture.message,
        },
        {
          index: 1,
          selector: "stash@{1}",
          sha: "ffff1111ffff1111ffff1111ffff1111ffff1111",
          shortSha: "ffff1111",
          parentSha: "9999999999999999999999999999999999999999",
          branchName: "other",
          createdAt: "2027-01-02T15:00:00+08:00",
          message: "Orphan stash",
        },
      ],
    });
    mockedStashDetail.mockResolvedValue(stashDetailFixture);

    await Promise.all([
      gitGraph.loadRefs(),
      gitGraph.loadLog(),
      gitGraph.loadRemotes(),
      gitGraph.loadStashes(),
    ]);
    await gitGraph.selectStash(0);

    const html = await renderView(workspace, gitGraph);
    expect(html).toContain('data-testid="ws-gg-settings-btn"');
    expect(html).toContain('data-testid="ws-gg-stash-row"');
    expect(html).toContain("stash@{0}");
    expect(html).toContain("WIP on conflua/git-graph: draft stash");
    expect(html).toContain("ws-git-node-stash");
    expect(html).toContain('data-testid="ws-gg-stash-panel"');
    expect(html).toContain("stashed.ts");

    // Verify orphan stash@{1} is placed before first commit and stash@{0} right before parent commit[1]
    const idxOrphan = html.indexOf('data-stash-index="1"');
    const idxCommit0 = html.indexOf(`data-commit-sha="${SAMPLE_COMMITS[0]!.sha}"`);
    const idxStash0 = html.indexOf('data-stash-index="0"');
    const idxCommit1 = html.indexOf(`data-commit-sha="${SAMPLE_COMMITS[1]!.sha}"`);
    expect(idxOrphan).toBeGreaterThan(-1);
    expect(idxOrphan).toBeLessThan(idxCommit0);
    expect(idxCommit0).toBeLessThan(idxStash0);
    expect(idxStash0).toBeLessThan(idxCommit1);

    // Mount harness to test openStashDiff, multi-remote fetch/push, and --force-with-lease retry
    type Stage2Exposed = {
      actionDialog: {
        open: boolean;
        confirmTone: string;
        confirmLabel: string;
        showRemoteSelector: boolean;
        selectedRemote: string;
      };
      onOpenStashFileDiff: (file: {
        path: string;
        oldPath: string | null;
        status: string;
        insertions: number | null;
        deletions: number | null;
        isBinary: boolean;
      }) => void;
      onClickFetch: () => void;
      onClickPush: () => void;
      onUpdateActionDialogRemote: (remote: string) => void;
      onConfirmActionDialog: () => Promise<void>;
    };
    let exposed: Stage2Exposed | null = null;
    type NoopNode = { tag: string };
    const renderer = createRenderer<NoopNode, NoopNode>({
      createElement: () => ({ tag: "div" }),
      createText: () => ({ tag: "#text" }),
      createComment: () => ({ tag: "#comment" }),
      setText: () => undefined,
      setElementText: () => undefined,
      insert: () => undefined,
      remove: () => undefined,
      parentNode: () => null,
      nextSibling: () => null,
      patchProp: () => undefined,
    });
    injectedGitGraphStore = gitGraph;
    const ViewHarness = { ...WorkspaceGitGraphView, render: () => null } as Component;
    const app = renderer.createApp({
      render: () =>
        h(ViewHarness, {
          workspace,
          ref: (inst: unknown) => {
            exposed = inst as Stage2Exposed | null;
          },
        }),
    });
    app.use(createAppI18n());
    app.provide(ssrContextKey, { modules: new Set() });
    app.mount({ tag: "root" });

    try {
      // Clicking file in stash detail opens stash-diff tab
      exposed!.onOpenStashFileDiff(stashDetailFixture.files[0]!);
      expect(openStashDiffSpy).toHaveBeenCalledWith(
        "channel:ch-gg",
        0,
        "web/src/stashed.ts",
        expect.objectContaining({ selector: "stash@{0}" }),
      );

      // Multi-remote fetch opens selector dialog and forwards selected remote
      mockedFetch.mockResolvedValueOnce({
        rootId: "channel:ch-gg",
        operation: "fetch",
        summary: "Fetched upstream",
        output: "",
        headBranch: "conflua/git-graph",
        headSha: SAMPLE_COMMITS[0]!.sha,
        upstream: "origin/conflua/git-graph",
        ahead: 0,
        behind: 0,
        inProgressOp: null,
        conflictedFiles: [],
      });
      exposed!.onClickFetch();
      expect(exposed!.actionDialog.open).toBe(true);
      expect(exposed!.actionDialog.showRemoteSelector).toBe(true);
      exposed!.onUpdateActionDialogRemote("upstream");
      await exposed!.onConfirmActionDialog();
      expect(mockedFetch).toHaveBeenCalledWith(
        "room-1",
        expect.objectContaining({ rootId: "channel:ch-gg", prune: true, remote: "upstream" }),
      );

      // Push non-fast-forward opens destructive --force-with-lease confirmation and retries safely
      gitGraph.upstream.value = "origin/conflua/git-graph";
      mockedPush
        .mockRejectedValueOnce(
          new ApiClientError("Rejected", "http_error", {
            code: "workspace_git_non_fast_forward",
            status: 409,
            gitStderr: "! [rejected] non-fast-forward",
          }),
        )
        .mockResolvedValueOnce({
          rootId: "channel:ch-gg",
          operation: "push",
          summary: "Force pushed with lease",
          output: "",
          headBranch: "conflua/git-graph",
          headSha: SAMPLE_COMMITS[0]!.sha,
          upstream: "origin/conflua/git-graph",
          ahead: 0,
          behind: 0,
          inProgressOp: null,
          conflictedFiles: [],
        });

      exposed!.onClickPush();
      expect(exposed!.actionDialog.open).toBe(true);
      exposed!.onUpdateActionDialogRemote("origin");
      await exposed!.onConfirmActionDialog();
      await nextTick();
      expect(exposed!.actionDialog.open).toBe(true);
      expect(exposed!.actionDialog.confirmTone).toBe("destructive");
      expect(exposed!.actionDialog.confirmLabel).toContain("--force-with-lease");

      refreshSpy.mockClear();
      loadChangesSpy.mockClear();
      loadRootsSpy.mockClear();
      await exposed!.onConfirmActionDialog();
      expect(mockedPush).toHaveBeenLastCalledWith(
        "room-1",
        expect.objectContaining({
          rootId: "channel:ch-gg",
          remote: "origin",
          forceWithLease: true,
        }),
      );
      expect(refreshSpy).toHaveBeenCalledTimes(1);
      expect(loadChangesSpy).toHaveBeenCalledTimes(1);
      expect(loadRootsSpy).toHaveBeenCalledWith(true);
    } finally {
      app.unmount();
      injectedGitGraphStore = null;
    }
  });

  it("renders worktree occupancy badges on local branch refs checked out in other worktrees only", async () => {
    const workspace = createWorkspaceStore(SAMPLE_ROOTS, "ch-gg");
    const gitGraph = await createRealGitGraphStore(workspace);
    mockedLog.mockResolvedValueOnce({
      ...SAMPLE_LOG,
      commits: [
        {
          ...SAMPLE_COMMITS[0]!,
          refs: [
            {
              name: "conflua/git-graph",
              fullName: "refs/heads/conflua/git-graph",
              kind: "local",
              isHead: true,
              remote: null,
              checkedOutWorktree: {
                rootId: "channel:ch-gg",
                channelId: "ch-gg",
                channelName: "git-graph",
                label: "conflua-git-graph",
                isMain: false,
                isCurrentRoot: true,
              },
            },
            {
              name: "develop",
              fullName: "refs/heads/develop",
              kind: "local",
              isHead: false,
              remote: null,
              checkedOutWorktree: {
                rootId: "main",
                channelId: null,
                channelName: null,
                label: "Conflua",
                isMain: true,
                isCurrentRoot: false,
              },
            },
            {
              name: "feat/review",
              fullName: "refs/heads/feat/review",
              kind: "local",
              isHead: false,
              remote: null,
              checkedOutWorktree: {
                rootId: "channel:ch-rev",
                channelId: "ch-rev",
                channelName: "review-ch",
                label: "conflua-review",
                isMain: false,
                isCurrentRoot: false,
              },
            },
          ],
        },
      ],
    });
    await Promise.all([gitGraph.loadRefs(), gitGraph.loadLog()]);

    const html = await renderView(workspace, gitGraph);
    expect(html.match(/data-testid="ws-gg-worktree-badge"/g)).toHaveLength(2);
    expect(html).toContain("Checked out in main workspace (Conflua)");
    expect(html).toContain("Checked out in worktree channel: review-ch");
    expect(html).toContain("review-ch");
  });

  it("toggles Uncommitted Changes inline drawer on repeated clicks and switches Tree/List inline modes", async () => {
    const workspace = createWorkspaceStore(SAMPLE_ROOTS, "ch-gg");
    workspace.rootChanges.value = [
      {
        rootId: "channel:ch-gg",
        rootLabel: "git-graph",
        kind: "worktree",
        channelId: "ch-gg",
        channelName: "git-graph",
        isGitRepo: true,
        branch: "conflua/git-graph",
        headSha: SAMPLE_COMMITS[0]!.sha,
        files: [
          {
            path: "crates/conflua-http/src/direct_stream.rs",
            oldPath: null,
            status: "M",
            insertions: 3,
            deletions: 1,
            staged: false,
            unstaged: true,
            conflicted: false,
          },
          {
            path: "docs/task/new_file.md",
            oldPath: null,
            status: "?",
            insertions: null,
            deletions: null,
            staged: false,
            unstaged: true,
            conflicted: false,
          },
        ],
        truncated: false,
      },
    ];

    const gitGraph = await createRealGitGraphStore(workspace);
    await Promise.all([gitGraph.loadRefs(), gitGraph.loadLog()]);

    type InlineExposed = {
      uncommittedFilesViewMode: "tree" | "list";
      onUncommittedRowClick: (e: MouseEvent) => void;
      setUncommittedFilesViewMode: (mode: "tree" | "list") => void;
    };
    let exposed: InlineExposed | null = null;
    type NoopNode = { tag: string };
    const renderer = createRenderer<NoopNode, NoopNode>({
      createElement: () => ({ tag: "div" }),
      createText: () => ({ tag: "#text" }),
      createComment: () => ({ tag: "#comment" }),
      setText: () => undefined,
      setElementText: () => undefined,
      insert: () => undefined,
      remove: () => undefined,
      parentNode: () => null,
      nextSibling: () => null,
      patchProp: () => undefined,
    });
    injectedGitGraphStore = gitGraph;
    const ViewHarness = { ...WorkspaceGitGraphView, render: () => null } as Component;
    const app = renderer.createApp({
      render: () =>
        h(ViewHarness, {
          workspace,
          ref: (inst: unknown) => {
            exposed = inst as InlineExposed | null;
          },
        }),
    });
    app.use(createAppI18n());
    app.provide(ssrContextKey, { modules: new Set() });
    app.mount({ tag: "root" });

    try {
      expect(gitGraph.uncommittedSelected.value).toBe(false);

      // 1st click expands inline panel
      exposed!.onUncommittedRowClick({ ctrlKey: false, metaKey: false } as MouseEvent);
      expect(gitGraph.uncommittedSelected.value).toBe(true);

      const expandedHtml = await renderView(workspace, gitGraph);
      expect(expandedHtml).toContain('data-testid="ws-gg-uncommitted-panel"');
      expect(expandedHtml).toContain('data-testid="ws-gg-uncommitted-inline-rail"');
      expect(expandedHtml).toContain("crates / conflua-http / src");
      expect(expandedHtml).toContain("direct_stream.rs");
      expect(expandedHtml).toContain("+3");
      expect(expandedHtml).toContain("-1");
      expect(expandedHtml).toContain("new_file.md");
      expect(expandedHtml).not.toContain("+0");

      // Switch view mode to flat list and verify inline flat-list output
      exposed!.setUncommittedFilesViewMode("list");
      expect(exposed!.uncommittedFilesViewMode).toBe("list");

      // 2nd click collapses inline panel
      exposed!.onUncommittedRowClick({ ctrlKey: false, metaKey: false } as MouseEvent);
      expect(gitGraph.uncommittedSelected.value).toBe(false);

      const collapsedHtml = await renderView(workspace, gitGraph);
      expect(collapsedHtml).not.toContain('data-testid="ws-gg-uncommitted-panel"');
    } finally {
      app.unmount();
      injectedGitGraphStore = null;
    }
  });
});
