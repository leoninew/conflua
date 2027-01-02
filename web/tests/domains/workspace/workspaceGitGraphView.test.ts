import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, effectScope, h, type EffectScope } from "vue";
import { renderToString } from "vue/server-renderer";

import type {
  UseWorkspaceGitGraphOptions,
  WorkspaceGitGraphStore,
} from "@/domains/workspace/useWorkspaceGitGraph";

let injectedGitGraphStore: WorkspaceGitGraphStore | null = null;

vi.mock("@/services/workspaceFilesApi", () => ({
  fetchWorkspaceGitRefs: vi.fn(),
  fetchWorkspaceGitLog: vi.fn(),
  fetchWorkspaceGitCommitDetail: vi.fn(),
  postWorkspaceGitFetch: vi.fn(),
  postWorkspaceGitPull: vi.fn(),
  postWorkspaceGitPush: vi.fn(),
  postWorkspaceGitCheckout: vi.fn(),
  postWorkspaceGitCreateBranch: vi.fn(),
  postWorkspaceGitDeleteBranch: vi.fn(),
  postWorkspaceGitMerge: vi.fn(),
  postWorkspaceGitCherryPick: vi.fn(),
  postWorkspaceGitAbort: vi.fn(),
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
  fetchWorkspaceGitLog,
  fetchWorkspaceGitRefs,
  postWorkspaceGitFetch,
  postWorkspaceGitPull,
  postWorkspaceGitPush,
} from "@/services/workspaceFilesApi";
import type {
  WorkspaceGitCommit,
  WorkspaceGitLogResponse,
  WorkspaceGitRefsResponse,
  WorkspaceRoot,
} from "@/services/workspaceFilesApi";
import { createAppI18n } from "@/i18n";
import { ApiClientError } from "@/services/api";
import {
  GIT_GRAPH_DEFAULT_GEOMETRY,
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
  });

  it("renders toolbar, empty-roots, non-git, and initial loading states via default autoLoad store", async () => {
    const noRootsStore = createWorkspaceStore([]);
    const noRootsHtml = await renderView(noRootsStore);
    expect(noRootsHtml).toContain('data-testid="ws-gg-repo-select"');
    expect(noRootsHtml).toContain('data-testid="ws-gg-branch-select"');
    expect(noRootsHtml).toContain('data-testid="ws-gg-include-remotes"');
    expect(noRootsHtml).toContain('data-testid="ws-gg-search-input"');
    expect(noRootsHtml).toContain('data-testid="ws-gg-refresh"');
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
});
