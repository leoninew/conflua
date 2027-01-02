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
  fetchWorkspaceGitCommitDiff: vi.fn(),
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

import { createAppI18n } from "@/i18n";
import {
  resetContextMenuForTest,
  useContextMenu,
  type ContextMenuActionItem,
} from "@/services/contextMenu";
import {
  fetchWorkspaceGitCommitDetail,
  fetchWorkspaceGitLog,
  fetchWorkspaceGitRefs,
} from "@/services/workspaceFilesApi";
import type { WorkspaceGitCommitDetailResponse, WorkspaceRoot } from "@/services/workspaceFilesApi";
import { useWorkspaceGitGraph } from "@/domains/workspace/useWorkspaceGitGraph";
import { useWorkspaceMultiRoot } from "@/domains/workspace/useWorkspaceMultiRoot";
import WorkspaceGitChangedFiles from "@/domains/workspace/WorkspaceGitChangedFiles.vue";
import WorkspaceGitCommitDetail from "@/domains/workspace/WorkspaceGitCommitDetail.vue";
import WorkspaceGitGraphView from "@/domains/workspace/WorkspaceGitGraphView.vue";
import { createRenderer, nextTick, ssrContextKey, type Component } from "vue";

const mockedRefs = vi.mocked(fetchWorkspaceGitRefs);
const mockedLog = vi.mocked(fetchWorkspaceGitLog);
const mockedDetail = vi.mocked(fetchWorkspaceGitCommitDetail);

const SAMPLE_ROOT: WorkspaceRoot = {
  rootId: "main",
  kind: "main",
  label: "Conflua",
  branch: "develop",
  channelId: null,
  channelName: null,
  path: "D:/repo/conflua",
  isGitRepo: true,
};

const SAMPLE_DETAIL: WorkspaceGitCommitDetailResponse = {
  rootId: "main",
  sha: "aaaa1111bbbb2222cccc3333dddd4444eeee5555",
  shortSha: "aaaa1111",
  parents: ["bbbb2222cccc3333dddd4444eeee5555ffff6666", "cccc3333dddd4444eeee5555ffff666600001111"],
  subject: "feat(workspace): commit detail panel",
  body: "Line one of body\nLine two of body",
  authorName: "Alice",
  authorEmail: "alice@example.com",
  authoredAt: "2027-01-01T10:00:00+08:00",
  committerName: "Bob",
  committerEmail: "bob@example.com",
  committedAt: "2027-01-01T11:00:00+08:00",
  refs: [
    {
      name: "develop",
      fullName: "refs/heads/develop",
      kind: "local",
      isHead: true,
      remote: null,
    },
  ],
  isHead: true,
  files: [
    {
      path: "web/src/domains/workspace/WorkspaceGitCommitDetail.vue",
      oldPath: null,
      status: "A",
      insertions: 120,
      deletions: 0,
      isBinary: false,
    },
    {
      path: "web/src/domains/workspace/newName.ts",
      oldPath: "web/src/domains/workspace/oldName.ts",
      status: "R",
      insertions: 5,
      deletions: 2,
      isBinary: false,
    },
    {
      path: "assets/banner.png",
      oldPath: null,
      status: "M",
      insertions: null,
      deletions: null,
      isBinary: true,
    },
  ],
  totalFiles: 5,
  truncated: true,
  stats: {
    insertions: 125,
    deletions: 2,
  },
};

describe("WorkspaceGitCommitDetail and Git Graph integration", () => {
  const scopes: EffectScope[] = [];

  beforeEach(() => {
    vi.resetAllMocks();
    injectedGitGraphStore = null;
    mockedRefs.mockResolvedValue({
      rootId: "main",
      headBranch: "develop",
      headSha: SAMPLE_DETAIL.sha,
      isDetached: false,
      refs: [],
    });
    mockedLog.mockResolvedValue({
      rootId: "main",
      headSha: SAMPLE_DETAIL.sha,
      headBranch: "develop",
      isDetached: false,
      commits: [
        {
          sha: SAMPLE_DETAIL.sha,
          shortSha: SAMPLE_DETAIL.shortSha,
          parents: SAMPLE_DETAIL.parents,
          subject: SAMPLE_DETAIL.subject,
          authorName: SAMPLE_DETAIL.authorName,
          authorEmail: SAMPLE_DETAIL.authorEmail,
          authoredAt: SAMPLE_DETAIL.authoredAt,
          committerName: SAMPLE_DETAIL.committerName,
          committerEmail: SAMPLE_DETAIL.committerEmail,
          committedAt: SAMPLE_DETAIL.committedAt,
          refs: SAMPLE_DETAIL.refs,
          isHead: true,
        },
      ],
      hasMore: false,
      nextSkip: 1,
    });
    mockedDetail.mockResolvedValue(SAMPLE_DETAIL);
  });

  afterEach(() => {
    injectedGitGraphStore = null;
    while (scopes.length > 0) {
      scopes.pop()?.stop();
    }
  });

  it("renders loading and error-retry states", async () => {
    const loadingHtml = await renderToString(
      createSSRApp({
        render: () =>
          h(WorkspaceGitCommitDetail, {
            detail: null,
            loading: true,
            error: null,
            selectedSha: SAMPLE_DETAIL.sha,
          }),
      }),
    );
    expect(loadingHtml).toContain('data-testid="ws-gg-detail-loading"');
    expect(loadingHtml).toContain("Loading commit details...");

    const errorHtml = await renderToString(
      createSSRApp({
        render: () =>
          h(WorkspaceGitCommitDetail, {
            detail: null,
            loading: false,
            error: new Error("detail boom"),
            selectedSha: SAMPLE_DETAIL.sha,
          }),
      }),
    );
    expect(errorHtml).toContain('data-testid="ws-gg-detail-error"');
    expect(errorHtml).toContain('data-testid="ws-gg-detail-retry"');
    expect(errorHtml).toContain("Failed to load commit details.");
  });

  it("renders full metadata, committer when distinct, parents, body, truncated file list, renames, and binary badges", async () => {
    const html = await renderToString(
      createSSRApp({
        render: () =>
          h(WorkspaceGitCommitDetail, {
            detail: SAMPLE_DETAIL,
            loading: false,
            error: null,
            selectedSha: SAMPLE_DETAIL.sha,
            parentOutOfViewHint: true,
          }),
      }),
    );

    expect(html).toContain('data-testid="ws-gg-detail-panel"');
    expect(html).toContain("feat(workspace): commit detail panel");
    expect(html).toContain(SAMPLE_DETAIL.sha);
    expect(html).toContain("Alice &lt;alice@example.com&gt;");
    expect(html).toContain("Committer");
    expect(html).toContain("Bob &lt;bob@example.com&gt;");
    expect(html).toContain("bbbb2222");
    expect(html).toContain("cccc3333");
    expect(html).toContain('data-testid="ws-gg-parent-out-of-view"');
    expect(html).toContain('data-testid="ws-gg-detail-body"');
    expect(html).toContain("Line one of body");
    expect(html).toContain("5 files changed");
    expect(html).toContain("+125");
    expect(html).toContain("-2");
    expect(html).toContain('data-testid="ws-gg-detail-truncated"');
    expect(html).toContain("Showing first 3 of 5 files.");
    expect(html).toContain("WorkspaceGitCommitDetail.vue");
    expect(html).toContain(
      "web/src/domains/workspace/oldName.ts → web/src/domains/workspace/newName.ts",
    );
    expect(html).toContain("Binary");
    expect(html).toContain("is-added");
    expect(html).toContain("is-renamed");
    expect(html).toContain('data-testid="ws-gg-detail-copy-sha"');
    expect(html).toContain('data-testid="ws-gg-detail-close"');

    // Root commit with identical author/committer and no changed files
    const rootHtml = await renderToString(
      createSSRApp({
        render: () =>
          h(WorkspaceGitCommitDetail, {
            detail: {
              ...SAMPLE_DETAIL,
              parents: [],
              body: "",
              committerName: SAMPLE_DETAIL.authorName,
              committerEmail: SAMPLE_DETAIL.authorEmail,
              committedAt: SAMPLE_DETAIL.authoredAt,
              files: [],
              totalFiles: 0,
              truncated: false,
              stats: { insertions: 0, deletions: 0 },
            },
            loading: false,
            error: null,
            selectedSha: SAMPLE_DETAIL.sha,
          }),
      }),
    );
    expect(rootHtml).toContain('data-testid="ws-gg-detail-root"');
    expect(rootHtml).not.toContain("Committer");
    expect(rootHtml).not.toContain('data-testid="ws-gg-detail-body"');
    expect(rootHtml).toContain("No changed files in this commit.");
  });

  it("mounts docked detail panel inside WorkspaceGitGraphView only when a commit is selected", async () => {
    const scope = effectScope();
    scopes.push(scope);
    const workspace = scope.run(() =>
      useWorkspaceMultiRoot({ roomId: "room-1", autoLoad: false }),
    )!;
    workspace.roots.value = [SAMPLE_ROOT];
    const gitGraph = scope.run(() =>
      useWorkspaceGitGraph({
        roomId: () => workspace.roomId.value,
        roots: () => workspace.roots.value,
        autoLoad: false,
      }),
    )!;
    await Promise.all([gitGraph.loadRefs(), gitGraph.loadLog()]);

    injectedGitGraphStore = gitGraph;
    const unselectedApp = createSSRApp({
      render: () => h(WorkspaceGitGraphView, { workspace }),
    });
    unselectedApp.use(createAppI18n());
    const unselectedHtml = await renderToString(unselectedApp);
    expect(unselectedHtml).not.toContain('data-testid="ws-gg-detail-panel"');

    await gitGraph.selectCommit(SAMPLE_DETAIL.sha);
    const selectedApp = createSSRApp({ render: () => h(WorkspaceGitGraphView, { workspace }) });
    selectedApp.use(createAppI18n());
    const selectedHtml = await renderToString(selectedApp);
    expect(selectedHtml).toContain('data-testid="ws-gg-detail-panel"');
    expect(selectedHtml).toContain("WorkspaceGitCommitDetail.vue");
  });

  it("renders merge parent diff switcher tabs and supports tree/list toggle, filter, and file context menu", async () => {
    const mergeHtml = await renderToString(
      createSSRApp({
        render: () =>
          h(WorkspaceGitCommitDetail, {
            detail: { ...SAMPLE_DETAIL, parentIndex: 1 },
            loading: false,
            error: null,
            selectedSha: SAMPLE_DETAIL.sha,
            selectedParentIndex: 1,
          }),
      }),
    );
    expect(mergeHtml).toContain('data-testid="ws-gg-parent-diff-bar"');
    expect(mergeHtml).toContain('data-testid="ws-gg-parent-diff-tab"');
    expect(mergeHtml).toContain("Parent 1 (bbbb2222)");
    expect(mergeHtml).toContain("Parent 2 (cccc3333)");
    expect(mergeHtml).toContain('data-testid="ws-gg-file-tree-dir"');
    expect(mergeHtml).toContain("web / src / domains / workspace");
    expect(mergeHtml).toContain('data-testid="ws-gg-detail-view-tree"');
    expect(mergeHtml).toContain('data-testid="ws-gg-detail-view-list"');
    expect(mergeHtml).toContain('data-testid="ws-gg-detail-filter-toggle"');

    // Interactive tree/list toggle, filter, and context menu on WorkspaceGitChangedFiles
    vi.stubGlobal("window", {
      matchMedia: () => ({ matches: false }),
      innerWidth: 1280,
    });
    resetContextMenuForTest();
    const ctx = useContextMenu();

    const selectedFiles: string[] = [];
    const snapshotFiles: string[] = [];
    const workingFiles: string[] = [];
    const historyFiles: string[] = [];

    type ChangedFilesExposed = {
      viewMode: "tree" | "list";
      filterQuery: string;
      flatTreeItems: Array<{ kind: string; path: string }>;
      toggleViewMode: () => void;
      toggleDir: (dirPath: string) => void;
      onFileContextMenu: (event: MouseEvent, file: (typeof SAMPLE_DETAIL.files)[number]) => void;
    };
    let exposed: ChangedFilesExposed | null = null;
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
    const Harness = { ...WorkspaceGitChangedFiles, render: () => null } as Component;
    const app = renderer.createApp({
      render: () =>
        h(Harness, {
          files: SAMPLE_DETAIL.files,
          mode: "commit",
          onSelectFile: (file: { path: string }) => selectedFiles.push(file.path),
          onViewSnapshot: (file: { path: string }) => snapshotFiles.push(file.path),
          onViewWorkingFile: (file: { path: string }) => workingFiles.push(file.path),
          onViewFileHistory: (file: { path: string }) => historyFiles.push(file.path),
          ref: (inst: unknown) => {
            exposed = inst as ChangedFilesExposed | null;
          },
        }),
    });
    app.use(createAppI18n());
    app.provide(ssrContextKey, { modules: new Set() });
    app.mount({ tag: "root" });

    try {
      expect(exposed!.viewMode).toBe("tree");
      expect(exposed!.flatTreeItems.some((item) => item.kind === "dir")).toBe(true);

      // Collapsing directory hides its child files
      exposed!.toggleDir("web/src/domains/workspace");
      await nextTick();
      expect(
        exposed!.flatTreeItems.some(
          (item) => item.path === "web/src/domains/workspace/WorkspaceGitCommitDetail.vue",
        ),
      ).toBe(false);

      // Filtering narrows down to matching file and expands its parent dir
      exposed!.filterQuery = "banner";
      await nextTick();
      expect(exposed!.flatTreeItems.filter((item) => item.kind === "file")).toHaveLength(1);

      // Toggle to flat list view
      exposed!.toggleViewMode();
      expect(exposed!.viewMode).toBe("list");

      // Right-click menu exposes all 5 commit file actions and disables snapshot/working on deleted files
      exposed!.onFileContextMenu(
        {
          clientX: 40,
          clientY: 60,
          currentTarget: null,
          preventDefault: vi.fn(),
          stopPropagation: vi.fn(),
        } as unknown as MouseEvent,
        SAMPLE_DETAIL.files[0]!,
      );
      expect(ctx.state.open).toBe(true);
      const actions = ctx.state.items.filter(
        (item): item is ContextMenuActionItem => item.kind !== "separator",
      );
      expect(actions.map((item) => item.id)).toEqual([
        "gg-file-open-diff",
        "gg-file-view-snapshot",
        "gg-file-view-working",
        "gg-file-view-history",
        "gg-file-copy-path",
      ]);
      actions[0]!.onSelect();
      actions[1]!.onSelect();
      actions[2]!.onSelect();
      actions[3]!.onSelect();
      expect(selectedFiles).toEqual(["web/src/domains/workspace/WorkspaceGitCommitDetail.vue"]);
      expect(snapshotFiles).toEqual(["web/src/domains/workspace/WorkspaceGitCommitDetail.vue"]);
      expect(workingFiles).toEqual(["web/src/domains/workspace/WorkspaceGitCommitDetail.vue"]);
      expect(historyFiles).toEqual(["web/src/domains/workspace/WorkspaceGitCommitDetail.vue"]);

      // Deleted file disables snapshot and working-tree actions
      exposed!.onFileContextMenu(
        {
          clientX: 40,
          clientY: 60,
          currentTarget: null,
          preventDefault: vi.fn(),
          stopPropagation: vi.fn(),
        } as unknown as MouseEvent,
        {
          path: "removed.ts",
          oldPath: null,
          status: "D",
          insertions: 0,
          deletions: 10,
          isBinary: false,
        },
      );
      const deletedActions = ctx.state.items.filter(
        (item): item is ContextMenuActionItem => item.kind !== "separator",
      );
      expect(deletedActions.find((a) => a.id === "gg-file-view-snapshot")?.disabled).toBe(true);
      expect(deletedActions.find((a) => a.id === "gg-file-view-working")?.disabled).toBe(true);
    } finally {
      app.unmount();
      resetContextMenuForTest();
      vi.unstubAllGlobals();
    }
  });

  it("renders other-worktree occupancy badge and header quote-commit button when canQuoteToChat is enabled", async () => {
    const detailWithWorktrees: WorkspaceGitCommitDetailResponse = {
      ...SAMPLE_DETAIL,
      refs: [
        {
          name: "develop",
          fullName: "refs/heads/develop",
          kind: "local",
          isHead: true,
          remote: null,
          checkedOutWorktree: {
            rootId: "main",
            channelId: null,
            channelName: null,
            label: "Conflua",
            isMain: true,
            isCurrentRoot: true,
          },
        },
        {
          name: "feat/collab",
          fullName: "refs/heads/feat/collab",
          kind: "local",
          isHead: false,
          remote: null,
          checkedOutWorktree: {
            rootId: "channel:ch-wt",
            channelId: "ch-wt",
            channelName: "collab-wt",
            label: "conflua-collab-wt",
            isMain: false,
            isCurrentRoot: false,
          },
        },
      ],
    };

    const htmlWithQuote = await renderToString(
      createSSRApp({
        render: () =>
          h(WorkspaceGitCommitDetail, {
            detail: detailWithWorktrees,
            loading: false,
            error: null,
            selectedSha: detailWithWorktrees.sha,
            canQuoteToChat: true,
          }),
      }),
    );
    expect(htmlWithQuote).toContain('data-testid="ws-git-detail-quote-commit"');
    expect(htmlWithQuote.match(/data-testid="ws-gg-worktree-badge"/g)).toHaveLength(1);
    expect(htmlWithQuote).toContain("collab-wt");
    expect(htmlWithQuote).toContain("Checked out in worktree channel: collab-wt");

    const htmlWithoutQuote = await renderToString(
      createSSRApp({
        render: () =>
          h(WorkspaceGitCommitDetail, {
            detail: detailWithWorktrees,
            loading: false,
            error: null,
            selectedSha: detailWithWorktrees.sha,
            canQuoteToChat: false,
          }),
      }),
    );
    expect(htmlWithoutQuote).not.toContain('data-testid="ws-git-detail-quote-commit"');
  });
});
