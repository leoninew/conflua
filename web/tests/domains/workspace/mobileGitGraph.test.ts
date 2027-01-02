import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  createRenderer,
  createSSRApp,
  effectScope,
  h,
  nextTick,
  ref,
  ssrContextKey,
  type Component,
  type EffectScope,
  type SetupContext,
} from "vue";
import { renderToString } from "vue/server-renderer";

import type {
  UseWorkspaceGitGraphOptions,
  WorkspaceGitGraphStore,
} from "@/domains/workspace/useWorkspaceGitGraph";

let injectedGitGraphStore: WorkspaceGitGraphStore | null = null;

const copyTextMock = vi.hoisted(() => vi.fn(async () => undefined));

vi.mock("@/utils/clipboard", () => ({
  copyText: copyTextMock,
}));

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();
  return {
    ...actual,
    DialogRoot: (props: { open?: boolean }, { slots }: SetupContext) =>
      props.open ? h("div", { role: "dialog" }, slots.default?.()) : null,
    DialogPortal: passthrough,
    DialogOverlay: () => null,
    DialogContent: (_props: Record<string, unknown>, { slots }: SetupContext) =>
      h("div", { class: "app-sheet-mock" }, slots.default?.()),
    DialogTitle: (_props: Record<string, unknown>, { slots }: SetupContext) =>
      h("h2", slots.default?.()),
    DialogClose: passthrough,
  };
});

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
import MobileGitCommitSheet from "@/domains/workspace/MobileGitCommitSheet.vue";
import MobileGitGraphList, {
  MOBILE_GIT_GRAPH_GEOMETRY,
  type MobileOpenCommitDiffPayload,
} from "@/domains/workspace/MobileGitGraphList.vue";
import { computeGitGraphLayout } from "@/domains/workspace/gitGraphLayout";
import { useWorkspaceGitGraph } from "@/domains/workspace/useWorkspaceGitGraph";
import { useWorkspaceMultiRoot } from "@/domains/workspace/useWorkspaceMultiRoot";
import type {
  WorkspaceGitCommit,
  WorkspaceGitCommitDetailResponse,
  WorkspaceGitCommitFile,
  WorkspaceGitRef,
  WorkspaceRoot,
} from "@/services/workspaceFilesApi";

const WORKSPACE_SRC_DIR = resolve(
  dirname(fileURLToPath(import.meta.url)),
  "../../../src/domains/workspace",
);

const MAIN_ROOT: WorkspaceRoot = {
  rootId: "main",
  kind: "main",
  label: "Conflua",
  branch: "develop",
  channelId: null,
  channelName: null,
  path: "D:/repo/conflua",
  isGitRepo: true,
};

const NON_GIT_ROOT: WorkspaceRoot = {
  rootId: "channel:ch-notes",
  kind: "worktree",
  label: "plain-notes",
  branch: null,
  channelId: "ch-notes",
  channelName: "notes",
  path: "D:/notes",
  isGitRepo: false,
};

function makeCommit(overrides: Partial<WorkspaceGitCommit> = {}): WorkspaceGitCommit {
  return {
    sha: "aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111",
    shortSha: "aaaa1111",
    parents: ["bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222"],
    subject: "feat(mobile): add readonly git graph",
    authorName: "Alice",
    authorEmail: "alice@example.com",
    authoredAt: "2027-01-02T17:10:00Z",
    committerName: "Alice",
    committerEmail: "alice@example.com",
    committedAt: "2027-01-02T17:10:00Z",
    refs: [
      {
        name: "develop",
        fullName: "refs/heads/develop",
        kind: "local",
        remote: null,
        isHead: true,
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
        name: "feat/wt-ui",
        fullName: "refs/heads/feat/wt-ui",
        kind: "local",
        remote: null,
        isHead: false,
        checkedOutWorktree: {
          rootId: "channel:ch-ui",
          channelId: "ch-ui",
          channelName: "ui-dev",
          label: "conflua-ui",
          isMain: false,
          isCurrentRoot: false,
        },
      },
      {
        name: "v1.0.0",
        fullName: "refs/tags/v1.0.0",
        kind: "tag",
        remote: null,
        isHead: false,
      },
    ],
    isHead: true,
    ...overrides,
  };
}

function makeDetail(
  overrides: Partial<WorkspaceGitCommitDetailResponse> = {},
): WorkspaceGitCommitDetailResponse {
  return {
    rootId: "main",
    sha: "aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111",
    shortSha: "aaaa1111",
    parents: [
      "bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222",
      "cccc3333cccc3333cccc3333cccc3333cccc3333",
    ],
    parentIndex: 0,
    parentSha: "bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222",
    subject: "merge: integrate mobile git graph",
    body: "Second line of commit body\nIncludes read-only guardrails.",
    authorName: "Alice",
    authorEmail: "alice@example.com",
    authoredAt: "2027-01-02T17:10:00Z",
    committerName: "Bob",
    committerEmail: "bob@example.com",
    committedAt: "2027-01-02T17:15:00Z",
    refs: [
      {
        name: "feat/wt-ui",
        fullName: "refs/heads/feat/wt-ui",
        kind: "local",
        remote: null,
        isHead: false,
        checkedOutWorktree: {
          rootId: "channel:ch-ui",
          channelId: "ch-ui",
          channelName: "ui-dev",
          label: "conflua-ui",
          isMain: false,
          isCurrentRoot: false,
        },
      },
    ],
    isHead: true,
    files: [
      {
        path: "web/src/domains/workspace/MobileGitGraphList.vue",
        oldPath: "web/src/domains/workspace/OldMobileGit.vue",
        status: "R",
        insertions: 120,
        deletions: 4,
        isBinary: false,
      },
    ],
    totalFiles: 1,
    truncated: false,
    stats: { insertions: 120, deletions: 4 },
    ...overrides,
  };
}

function createNoopRenderer() {
  interface Node {
    tag: string;
  }
  return createRenderer<Node, Node>({
    createElement: (tag) => ({ tag }),
    createText: () => ({ tag: "#text" }),
    createComment: () => ({ tag: "#comment" }),
    setText: () => {},
    setElementText: () => {},
    patchProp: () => {},
    insert: () => {},
    remove: () => {},
    parentNode: () => null,
    nextSibling: () => null,
  });
}

describe("Mobile read-only Git Graph", () => {
  const scopes: EffectScope[] = [];

  beforeEach(() => {
    copyTextMock.mockReset();
    injectedGitGraphStore = null;
  });

  afterEach(() => {
    injectedGitGraphStore = null;
    while (scopes.length > 0) {
      scopes.pop()?.stop();
    }
    vi.restoreAllMocks();
  });

  it("enforces strict read-only boundary across all mobile workspace components (zero postWorkspaceGit references)", () => {
    const mobileFiles = [
      "MobileWorkspaceBrowser.vue",
      "MobileGitGraphList.vue",
      "MobileGitCommitSheet.vue",
      "MobileWorkspaceViewer.vue",
    ];
    for (const fileName of mobileFiles) {
      const content = readFileSync(resolve(WORKSPACE_SRC_DIR, fileName), "utf8");
      expect(content, `${fileName} must never import or call postWorkspaceGit*`).not.toContain(
        "postWorkspaceGit",
      );
      expect(content, `${fileName} must never invoke write dialogs`).not.toContain(
        "WorkspaceGitResetDialog",
      );
      expect(content, `${fileName} must never invoke stash dialogs`).not.toContain(
        "WorkspaceGitStashDialog",
      );
    }
  });

  it("renders MobileGitGraphList with narrow SVG geometry, ref pills, load-more, and all empty/error/non-git states", async () => {
    expect(MOBILE_GIT_GRAPH_GEOMETRY).toMatchObject({
      laneWidth: 12,
      rowHeight: 52,
      paddingX: 8,
      nodeRadius: 3.5,
    });

    const scope = effectScope();
    scopes.push(scope);
    const workspace = scope.run(() =>
      useWorkspaceMultiRoot({ roomId: "room-1", autoLoad: false }),
    )!;
    workspace.roots.value = [MAIN_ROOT, NON_GIT_ROOT];

    const gitGraph = scope.run(() =>
      useWorkspaceGitGraph({
        roomId: () => workspace.roomId.value,
        roots: () => workspace.roots.value,
        autoLoad: false,
      }),
    )!;
    const commits = [
      makeCommit(),
      makeCommit({
        sha: "bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222",
        shortSha: "bbbb2222",
        parents: [],
        subject: "chore: initial commit",
        refs: [],
        isHead: false,
      }),
    ];
    gitGraph.selectedRootId.value = "main";
    gitGraph.commits.value = commits;
    const layout = computeGitGraphLayout(
      commits.map((c) => ({ sha: c.sha, parents: c.parents, isHead: c.isHead })),
    );
    gitGraph.layoutRows.value = layout.rows;
    gitGraph.maxLanes.value = layout.maxLanes;
    gitGraph.hasMore.value = true;
    injectedGitGraphStore = gitGraph;

    const app = createSSRApp({
      render: () =>
        h(MobileGitGraphList, {
          workspace,
          rootId: "main",
          active: true,
        }),
    });
    app.use(createAppI18n("en"));
    const html = await renderToString(app);

    expect(html).toContain('data-testid="mobile-git-branch-trigger"');
    expect(html).toContain('data-testid="mobile-git-remotes-toggle"');
    expect(html).toContain('data-testid="mobile-git-search-toggle"');
    expect(html).toContain('data-testid="mobile-git-commit-row"');
    expect(html).toContain('height="52"');
    expect(html).toContain("feat(mobile): add readonly git graph");
    expect(html).toContain("aaaa1111");
    expect(html).toContain("+1");
    expect(html).toContain('data-testid="mobile-git-load-more"');

    // Non-Git root state
    gitGraph.selectedRootId.value = NON_GIT_ROOT.rootId;
    const nonGitApp = createSSRApp({
      render: () =>
        h(MobileGitGraphList, {
          workspace,
          rootId: NON_GIT_ROOT.rootId,
          active: true,
        }),
    });
    nonGitApp.use(createAppI18n("en"));
    const nonGitHtml = await renderToString(nonGitApp);
    expect(nonGitHtml).toContain('data-testid="mobile-git-non-git"');
    expect(nonGitHtml).toContain("Not a Git repository");

    // Empty filtered state with clear-filters action
    gitGraph.selectedRootId.value = "main";
    gitGraph.commits.value = [];
    gitGraph.activeSearchQuery.value = "nonexistent";
    const emptyFilterApp = createSSRApp({
      render: () =>
        h(MobileGitGraphList, {
          workspace,
          rootId: "main",
          active: true,
        }),
    });
    emptyFilterApp.use(createAppI18n("en"));
    const emptyFilterHtml = await renderToString(emptyFilterApp);
    expect(emptyFilterHtml).toContain('data-testid="mobile-git-empty-filtered"');
    expect(emptyFilterHtml).toContain('data-testid="mobile-git-clear-filters"');

    // Error state with retry button
    gitGraph.activeSearchQuery.value = "";
    gitGraph.logError.value = new Error("boom");
    const errApp = createSSRApp({
      render: () =>
        h(MobileGitGraphList, {
          workspace,
          rootId: "main",
          active: true,
        }),
    });
    errApp.use(createAppI18n("en"));
    const errHtml = await renderToString(errApp);
    expect(errHtml).toContain('data-testid="mobile-git-error"');
    expect(errHtml).toContain('data-testid="mobile-git-retry"');
  });

  it("renders MobileGitCommitSheet metadata, worktree badge, merge parent tabs, and mobile read-only changed files", async () => {
    const detail = makeDetail();
    const app = createSSRApp({
      render: () =>
        h(MobileGitCommitSheet, {
          open: true,
          active: true,
          detail,
          loading: false,
          error: null,
          selectedSha: detail.sha,
          selectedParentIndex: 0,
          parentOutOfViewHint: true,
        }),
    });
    app.use(createAppI18n("en"));
    const html = await renderToString(app);

    expect(html).toContain('data-testid="mobile-git-commit-sheet"');
    expect(html).toContain('data-testid="mobile-git-sheet-copy-sha"');
    expect(html).toContain('data-testid="mobile-git-sheet-worktree-badge"');
    expect(html).toContain("ui-dev");
    expect(html).toContain('data-testid="mobile-git-sheet-parent-btn"');
    expect(html).toContain("bbbb2222");
    expect(html).toContain("cccc3333");
    expect(html).toContain('data-testid="mobile-git-sheet-parent-hint"');
    expect(html).toContain('data-testid="mobile-git-sheet-commit-body"');
    expect(html).toContain('data-testid="mobile-git-sheet-parent-diff-bar"');
    expect(html).toContain("Parent 1 (bbbb2222)");
    expect(html).toContain("Parent 2 (cccc3333)");
    expect(html).toContain('data-testid="ws-gg-changed-files"');
    expect(html).toContain("is-mobile");
  });

  it("preserves commit selection when MobileGitCommitSheet becomes inactive and emits open-commit-diff with parent metadata", async () => {
    const detail = makeDetail({
      parentIndex: 1,
      parentSha: "cccc3333cccc3333cccc3333cccc3333cccc3333",
    });
    const active = ref(true);
    const closedCount = ref(0);
    const openedDiffs: Array<{
      file: WorkspaceGitCommitFile;
      parentIndex: number;
      parentSha: string | null;
    }> = [];

    type SheetExposed = {
      sheetOpen: boolean;
      copiedSha: string | null;
      copyFullSha: (sha: string) => Promise<void>;
      onSelectFile: (file: WorkspaceGitCommitFile) => void;
      onSheetClose: () => void;
    };
    let exposed: SheetExposed | null = null;

    const Harness = { ...MobileGitCommitSheet, render: () => null } as Component;
    const renderer = createNoopRenderer();
    const app = renderer.createApp({
      render: () =>
        h(Harness, {
          open: true,
          active: active.value,
          detail,
          loading: false,
          error: null,
          selectedSha: detail.sha,
          selectedParentIndex: 1,
          onClose: () => {
            closedCount.value += 1;
          },
          onOpenCommitDiff: (payload: {
            file: WorkspaceGitCommitFile;
            parentIndex: number;
            parentSha: string | null;
          }) => openedDiffs.push(payload),
          ref: (inst: unknown) => {
            exposed = inst as SheetExposed | null;
          },
        }),
    });
    app.use(createAppI18n("en"));
    app.provide(ssrContextKey, { modules: new Set() });
    app.mount({ tag: "root" });

    try {
      expect(exposed!.sheetOpen).toBe(true);

      await exposed!.copyFullSha(detail.sha);
      expect(copyTextMock).toHaveBeenCalledWith(detail.sha);
      expect(exposed!.copiedSha).toBe(detail.sha);

      exposed!.onSelectFile(detail.files[0]!);
      expect(openedDiffs).toEqual([
        {
          file: detail.files[0],
          parentIndex: 1,
          parentSha: "cccc3333cccc3333cccc3333cccc3333cccc3333",
        },
      ]);

      // Deactivating (e.g. MobileWorkspaceViewer opened) hides sheet without emitting close
      active.value = false;
      await nextTick();
      expect(exposed!.sheetOpen).toBe(false);
      exposed!.onSheetClose();
      expect(closedCount.value).toBe(0);

      // Re-activating restores sheet, and explicit user close now emits close
      active.value = true;
      await nextTick();
      expect(exposed!.sheetOpen).toBe(true);
      exposed!.onSheetClose();
      expect(closedCount.value).toBe(1);
    } finally {
      app.unmount();
    }
  });

  it("handles branch selection, search, parent jump, open-commit-diff, and layered back inside MobileGitGraphList", async () => {
    const scope = effectScope();
    scopes.push(scope);
    const workspace = scope.run(() =>
      useWorkspaceMultiRoot({ roomId: "room-1", autoLoad: false }),
    )!;
    workspace.roots.value = [MAIN_ROOT];

    const gitGraph = scope.run(() =>
      useWorkspaceGitGraph({
        roomId: () => workspace.roomId.value,
        roots: () => workspace.roots.value,
        autoLoad: false,
      }),
    )!;
    const commit = makeCommit();
    const detail = makeDetail();
    const refItems: WorkspaceGitRef[] = [
      {
        name: "develop",
        fullName: "refs/heads/develop",
        kind: "local",
        remote: null,
        commitSha: commit.sha,
        upstream: null,
        isHead: true,
      },
      {
        name: "feat/wt-ui",
        fullName: "refs/heads/feat/wt-ui",
        kind: "local",
        remote: null,
        commitSha: commit.sha,
        upstream: null,
        isHead: false,
        checkedOutWorktree: {
          rootId: "channel:ch-ui",
          channelId: "ch-ui",
          channelName: "ui-dev",
          label: "conflua-ui",
          isMain: false,
          isCurrentRoot: false,
        },
      },
    ];
    gitGraph.selectedRootId.value = "main";
    gitGraph.refs.value = refItems;
    gitGraph.commits.value = [commit];
    gitGraph.commitDetail.value = detail;

    const setBranchSpy = vi.spyOn(gitGraph, "setBranch").mockResolvedValue(undefined);
    const selectCommitSpy = vi.spyOn(gitGraph, "selectCommit").mockImplementation(async (sha) => {
      gitGraph.selectedCommitSha.value = sha;
    });
    const selectParentIndexSpy = vi
      .spyOn(gitGraph, "selectCommitParentIndex")
      .mockResolvedValue(undefined);
    vi.spyOn(gitGraph, "loadRefs").mockResolvedValue(undefined);
    vi.spyOn(gitGraph, "loadLog").mockResolvedValue(undefined);

    const emittedDiffs: MobileOpenCommitDiffPayload[] = [];
    type ListExposed = {
      branchSheetOpen: boolean;
      searchExpanded: boolean;
      parentOutOfViewHint: boolean;
      openBranchSheet: () => void;
      selectBranch: (refName: string | null) => void;
      openSearch: () => Promise<void>;
      onSelectCommit: (sha: string) => void;
      onSelectParent: (sha: string) => void;
      onSelectParentIndex: (idx: number) => void;
      onOpenCommitDiff: (payload: {
        file: WorkspaceGitCommitFile;
        parentIndex: number;
        parentSha: string | null;
      }) => void;
      handleBack: () => boolean;
    };
    let exposed: ListExposed | null = null;
    injectedGitGraphStore = gitGraph;

    const Harness = { ...MobileGitGraphList, render: () => null } as Component;
    const renderer = createNoopRenderer();
    const app = renderer.createApp({
      render: () =>
        h(Harness, {
          workspace,
          rootId: "main",
          active: true,
          onOpenCommitDiff: (payload: MobileOpenCommitDiffPayload) => emittedDiffs.push(payload),
          ref: (inst: unknown) => {
            exposed = inst as ListExposed | null;
          },
        }),
    });
    app.use(createAppI18n("en"));
    app.provide(ssrContextKey, { modules: new Set() });
    app.mount({ tag: "root" });

    try {
      // Branch picker opens & closes on selection
      exposed!.openBranchSheet();
      expect(exposed!.branchSheetOpen).toBe(true);
      exposed!.selectBranch("refs/heads/feat/wt-ui");
      expect(exposed!.branchSheetOpen).toBe(false);
      expect(setBranchSpy).toHaveBeenCalledWith("refs/heads/feat/wt-ui");

      // Selecting commit + parent out of view + merge parent index + open-commit-diff
      exposed!.onSelectCommit(commit.sha);
      expect(selectCommitSpy).toHaveBeenCalledWith(commit.sha);

      exposed!.onSelectParent("dddd4444dddd4444dddd4444dddd4444dddd4444");
      expect(exposed!.parentOutOfViewHint).toBe(true);

      exposed!.onSelectParentIndex(1);
      expect(selectParentIndexSpy).toHaveBeenCalledWith(1);

      exposed!.onOpenCommitDiff({
        file: detail.files[0]!,
        parentIndex: 1,
        parentSha: "cccc3333cccc3333cccc3333cccc3333cccc3333",
      });
      expect(emittedDiffs).toEqual([
        {
          rootId: "main",
          commitSha: detail.sha,
          commitShortSha: detail.shortSha,
          parentSha: "cccc3333cccc3333cccc3333cccc3333cccc3333",
          parentIndex: 1,
          path: "web/src/domains/workspace/MobileGitGraphList.vue",
          oldPath: "web/src/domains/workspace/OldMobileGit.vue",
        },
      ]);

      // Layered back: branch sheet -> commit sheet -> search -> none
      await exposed!.openSearch();
      exposed!.openBranchSheet();
      expect(exposed!.handleBack()).toBe(true);
      expect(exposed!.branchSheetOpen).toBe(false);
      expect(exposed!.handleBack()).toBe(true);
      expect(gitGraph.selectedCommitSha.value).toBeNull();
      expect(exposed!.handleBack()).toBe(true);
      expect(exposed!.searchExpanded).toBe(false);
      expect(exposed!.handleBack()).toBe(false);
    } finally {
      app.unmount();
    }
  });
});
