import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  createRenderer,
  createSSRApp,
  effectScope,
  h,
  nextTick,
  ssrContextKey,
  type Component,
  type EffectScope,
} from "vue";
import { renderToString } from "vue/server-renderer";

vi.mock("@/services/workspaceFilesApi", () => ({
  fetchWorkspaceRoots: vi.fn(),
  fetchWorkspaceTree: vi.fn(),
  searchWorkspaceFiles: vi.fn(),
  fetchWorkspaceFile: vi.fn(),
  fetchWorkspaceGitChanges: vi.fn(),
  fetchWorkspaceGitDiff: vi.fn(),
  fetchWorkspaceGitCommitDiff: vi.fn(),
  postWorkspaceGitStage: vi.fn(),
  postWorkspaceGitUnstage: vi.fn(),
  postWorkspaceGitDiscard: vi.fn(),
  postWorkspaceGitCommit: vi.fn(),
}));

import { createAppI18n } from "@/i18n";
import { ApiClientError } from "@/services/api";
import {
  postWorkspaceGitCommit,
  postWorkspaceGitDiscard,
  postWorkspaceGitStage,
  postWorkspaceGitUnstage,
} from "@/services/workspaceFilesApi";
import type {
  WorkspaceChangedFile,
  WorkspaceGitWriteResult,
  WorkspaceRootChanges,
} from "@/services/workspaceFilesApi";
import { useWorkspaceMultiRoot } from "@/domains/workspace/useWorkspaceMultiRoot";
import WorkspaceChangesList from "@/domains/workspace/WorkspaceChangesList.vue";

const mockedStage = vi.mocked(postWorkspaceGitStage);
const mockedUnstage = vi.mocked(postWorkspaceGitUnstage);
const mockedDiscard = vi.mocked(postWorkspaceGitDiscard);
const mockedCommit = vi.mocked(postWorkspaceGitCommit);

function makeWriteResult(operation: string, rootId = "main"): WorkspaceGitWriteResult {
  return {
    rootId,
    operation,
    summary: "ok",
    output: "",
    headBranch: "develop",
    headSha: "11112222",
    upstream: "origin/develop",
    ahead: 1,
    behind: 0,
    inProgressOp: null,
    conflictedFiles: [],
  };
}

describe("WorkspaceChangesList stage, unstage, discard, and commit actions", () => {
  const scopes: EffectScope[] = [];

  function createStore(groups: WorkspaceRootChanges[]) {
    const scope = effectScope();
    scopes.push(scope);
    const store = scope.run(() => useWorkspaceMultiRoot({ roomId: "room-1", autoLoad: false }))!;
    store.rootChanges.value = groups;
    for (const group of groups) {
      store.expandedChangeRootIds.add(group.rootId);
    }
    return store;
  }

  function mountHarness(store: ReturnType<typeof createStore>) {
    type Exposed = {
      onRequestStageFile: (g: WorkspaceRootChanges, f: WorkspaceChangedFile) => void;
      onRequestStageAll: (g: WorkspaceRootChanges) => void;
      onRequestUnstageFile: (g: WorkspaceRootChanges, f: WorkspaceChangedFile) => void;
      onRequestUnstageAll: (g: WorkspaceRootChanges) => void;
      onRequestDiscardFile: (g: WorkspaceRootChanges, f: WorkspaceChangedFile) => void;
      onRequestCommit: (g: WorkspaceRootChanges) => void;
      onConfirmDialog: () => Promise<void>;
      commitMessages: Record<string, string>;
    };
    let exposed: Exposed | null = null;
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
    const Harness = { ...WorkspaceChangesList, render: () => null } as Component;
    const app = renderer.createApp({
      render: () =>
        h(Harness, {
          workspace: store,
          ref: (inst: unknown) => {
            exposed = inst as Exposed | null;
          },
        }),
    });
    app.use(createAppI18n());
    app.provide(ssrContextKey, { modules: new Set() });
    app.mount({ tag: "root" });
    return {
      exposed: () => exposed!,
      unmount: () => app.unmount(),
    };
  }

  beforeEach(() => {
    vi.resetAllMocks();
    mockedStage.mockResolvedValue(makeWriteResult("stage"));
    mockedUnstage.mockResolvedValue(makeWriteResult("unstage"));
    mockedDiscard.mockResolvedValue(makeWriteResult("discard"));
    mockedCommit.mockResolvedValue(makeWriteResult("commit"));
  });

  afterEach(() => {
    while (scopes.length > 0) {
      scopes.pop()?.stop();
    }
  });

  it("renders Conflicted, Staged, and Changes groups with dual-state MM files and no discard-all button", async () => {
    const dualFile: WorkspaceChangedFile = {
      path: "src/dual.ts",
      oldPath: null,
      status: "M",
      indexStatus: "M",
      worktreeStatus: "M",
      staged: true,
      unstaged: true,
      conflicted: false,
      insertions: 3,
      deletions: 1,
    };
    const conflictFile: WorkspaceChangedFile = {
      path: "src/conflict.ts",
      oldPath: null,
      status: "M",
      indexStatus: "U",
      worktreeStatus: "U",
      staged: false,
      unstaged: true,
      conflicted: true,
      insertions: null,
      deletions: null,
    };
    const store = createStore([
      {
        rootId: "main",
        rootLabel: "Conflua",
        kind: "main",
        channelId: null,
        channelName: null,
        isGitRepo: true,
        branch: "develop",
        headSha: "11112222",
        busyAgents: [],
        files: [dualFile, conflictFile],
        truncated: false,
      },
    ]);

    const app = createSSRApp({ render: () => h(WorkspaceChangesList, { workspace: store }) });
    app.use(createAppI18n());
    const html = await renderToString(app);

    expect(html).toContain('data-testid="ws-changes-section-conflicted"');
    expect(html).toContain('data-testid="ws-changes-section-staged"');
    expect(html).toContain('data-testid="ws-changes-section-changes"');
    expect(html).toContain('data-testid="ws-changes-stage-all"');
    expect(html).toContain('data-testid="ws-changes-unstage-all"');
    expect(html).toContain('data-testid="ws-changes-discard-file"');
    expect(html).not.toContain("ws-changes-discard-all");
    expect(html).not.toContain("Discard all");
    expect(html).toContain("Conflict");
    // Dual-state MM file appears in both Staged and Changes sections
    expect(html.match(/dual\.ts/g)?.length).toBeGreaterThanOrEqual(2);
    // Commit button is disabled when conflicts exist
    expect(html).toMatch(/disabled\b[^>]*data-testid="ws-changes-commit-btn"/);
  });

  it("enforces mandatory discard confirm, busy-agent confirm, commit clearing, diff refresh, and graph revision bump", async () => {
    const fileA: WorkspaceChangedFile = {
      path: "src/a.ts",
      oldPath: null,
      status: "M",
      indexStatus: " ",
      worktreeStatus: "M",
      staged: false,
      unstaged: true,
      conflicted: false,
      insertions: 2,
      deletions: 1,
    };
    const fileStaged: WorkspaceChangedFile = {
      path: "src/b.ts",
      oldPath: null,
      status: "A",
      indexStatus: "A",
      worktreeStatus: " ",
      staged: true,
      unstaged: false,
      conflicted: false,
      insertions: 10,
      deletions: 0,
    };
    const group: WorkspaceRootChanges = {
      rootId: "main",
      rootLabel: "Conflua",
      kind: "main",
      channelId: null,
      channelName: null,
      isGitRepo: true,
      branch: "develop",
      headSha: "11112222",
      busyAgents: [],
      files: [fileA, fileStaged],
      truncated: false,
    };
    const store = createStore([group]);
    const loadChangesSpy = vi.spyOn(store, "loadChanges").mockResolvedValue(undefined);
    const refreshTabSpy = vi.spyOn(store, "refreshTab").mockResolvedValue(undefined);
    store.tabs.value = [
      {
        key: "main\0src/a.ts\0diff",
        rootId: "main",
        path: "src/a.ts",
        viewKind: "diff",
        name: "a.ts",
        loading: false,
        error: null,
        fileData: null,
        diffData: null,
        commitDiffData: null,
        requestSeq: 1,
      },
    ];

    const mounted = mountHarness(store);
    try {
      // 1. Direct stage when no busy agents; refreshes changes and open diff tab
      mounted.exposed().onRequestStageFile(group, fileA);
      await vi.waitFor(() => expect(mockedStage).toHaveBeenCalledTimes(1));
      expect(mockedStage).toHaveBeenCalledWith("room-1", { rootId: "main", paths: ["src/a.ts"] });
      await vi.waitFor(() => expect(loadChangesSpy).toHaveBeenCalledTimes(1));
      expect(refreshTabSpy).toHaveBeenCalledWith("main\0src/a.ts\0diff");

      // 2. Discard ALWAYS requires explicit confirmation even without busy agents
      loadChangesSpy.mockClear();
      mounted.exposed().onRequestDiscardFile(group, fileA);
      expect(mockedDiscard).not.toHaveBeenCalled();
      await mounted.exposed().onConfirmDialog();
      await vi.waitFor(() => expect(mockedDiscard).toHaveBeenCalledTimes(1));
      expect(mockedDiscard).toHaveBeenCalledWith("room-1", { rootId: "main", paths: ["src/a.ts"] });
      await vi.waitFor(() => expect(loadChangesSpy).toHaveBeenCalledTimes(1));

      // 3. Busy agent requires confirmation before unstage/stage-all/commit
      group.busyAgents = [
        { memberId: "m-1", name: "Backend", channelId: "ch-1", channelName: "dev" },
      ];
      mounted.exposed().onRequestStageAll(group);
      expect(mockedStage).toHaveBeenCalledTimes(1);
      await mounted.exposed().onConfirmDialog();
      await vi.waitFor(() => expect(mockedStage).toHaveBeenCalledTimes(2));
      expect(mockedStage).toHaveBeenLastCalledWith("room-1", { rootId: "main", all: true });

      mounted.exposed().onRequestUnstageFile(group, fileStaged);
      expect(mockedUnstage).not.toHaveBeenCalled();
      await mounted.exposed().onConfirmDialog();
      await vi.waitFor(() => expect(mockedUnstage).toHaveBeenCalledTimes(1));
      expect(mockedUnstage).toHaveBeenCalledWith("room-1", { rootId: "main", paths: ["src/b.ts"] });

      // 4. Commit clears root message, refreshes changes, and bumps gitGraphRevision
      group.busyAgents = [];
      loadChangesSpy.mockClear();
      const prevRev = store.gitGraphRevision.value;
      mounted.exposed().commitMessages.main = "feat: ship changes";
      mounted.exposed().onRequestCommit(group);
      await vi.waitFor(() => expect(mockedCommit).toHaveBeenCalledTimes(1));
      expect(mockedCommit).toHaveBeenCalledWith("room-1", {
        rootId: "main",
        message: "feat: ship changes",
      });
      await vi.waitFor(() => expect(store.gitGraphRevision.value).toBe(prevRev + 1));
      expect(mounted.exposed().commitMessages.main).toBe("");
      expect(loadChangesSpy).toHaveBeenCalledTimes(1);

      // 5. Commit conflict refreshes changes list
      loadChangesSpy.mockClear();
      mockedCommit.mockRejectedValueOnce(
        new ApiClientError("Conflict", "http_error", {
          code: "workspace_git_conflict",
          status: 409,
          conflictedFiles: ["src/a.ts"],
          gitStderr: "CONFLICT",
        }),
      );
      mounted.exposed().commitMessages.main = "feat: conflict";
      mounted.exposed().onRequestCommit(group);
      await vi.waitFor(() => expect(loadChangesSpy).toHaveBeenCalledTimes(1));
      await nextTick();
    } finally {
      mounted.unmount();
    }
  });
});
