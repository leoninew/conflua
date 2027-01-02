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
  fetchWorkspaceGitCommitDiff: vi.fn(),
  fetchWorkspaceGitCommitFile: vi.fn(),
  fetchWorkspaceGitCompare: vi.fn(),
  fetchWorkspaceGitCompareDiff: vi.fn(),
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

vi.mock("@/utils/clipboard", () => ({
  copyText: vi.fn().mockResolvedValue(undefined),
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
import { ApiClientError } from "@/services/api";
import {
  postWorkspaceGitAbort,
  postWorkspaceGitCherryPick,
  postWorkspaceGitCheckout,
  postWorkspaceGitCreateBranch,
  postWorkspaceGitDeleteBranch,
  postWorkspaceGitMerge,
} from "@/services/workspaceFilesApi";
import type {
  WorkspaceGitCommit,
  WorkspaceGitCommitRef,
  WorkspaceGitWriteResult,
  WorkspaceRoot,
} from "@/services/workspaceFilesApi";
import { copyText } from "@/utils/clipboard";
import { useWorkspaceGitGraph } from "@/domains/workspace/useWorkspaceGitGraph";
import { useWorkspaceMultiRoot } from "@/domains/workspace/useWorkspaceMultiRoot";
import WorkspaceEditorStage from "@/domains/workspace/WorkspaceEditorStage.vue";
import WorkspaceGitBranchDialog from "@/domains/workspace/WorkspaceGitBranchDialog.vue";
import WorkspaceGitConflictBanner from "@/domains/workspace/WorkspaceGitConflictBanner.vue";
import WorkspaceGitGraphView from "@/domains/workspace/WorkspaceGitGraphView.vue";

const mockedCheckout = vi.mocked(postWorkspaceGitCheckout);
const mockedCreateBranch = vi.mocked(postWorkspaceGitCreateBranch);
const mockedDeleteBranch = vi.mocked(postWorkspaceGitDeleteBranch);
const mockedMerge = vi.mocked(postWorkspaceGitMerge);
const mockedCherryPick = vi.mocked(postWorkspaceGitCherryPick);
const mockedAbort = vi.mocked(postWorkspaceGitAbort);
const mockedCopyText = vi.mocked(copyText);

const SAMPLE_ROOT: WorkspaceRoot = {
  rootId: "channel:ch-gg",
  kind: "worktree",
  label: "conflua-git-graph",
  branch: "conflua/git-graph",
  channelId: "ch-gg",
  channelName: "git-graph",
  path: "D:/repo/conflua-git-graph",
  isGitRepo: true,
};

function makeWriteResult(
  operation: string,
  overrides: Partial<WorkspaceGitWriteResult> = {},
): WorkspaceGitWriteResult {
  return {
    rootId: "channel:ch-gg",
    operation,
    summary: `${operation} completed`,
    output: "",
    headBranch: "conflua/git-graph",
    headSha: "aaaa1111aaaa1111",
    upstream: "origin/conflua/git-graph",
    ahead: 0,
    behind: 0,
    inProgressOp: null,
    conflictedFiles: [],
    ...overrides,
  };
}

function makeCommit(overrides: Partial<WorkspaceGitCommit> = {}): WorkspaceGitCommit {
  return {
    sha: "bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222",
    shortSha: "bbbb2222",
    parents: ["aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111"],
    subject: "feat: add context menu",
    authorName: "Alice",
    authorEmail: "alice@example.com",
    authoredAt: "2027-01-01T10:00:00Z",
    committerName: "Alice",
    committerEmail: "alice@example.com",
    committedAt: "2027-01-01T10:00:00Z",
    refs: [],
    isHead: false,
    ...overrides,
  };
}

function createNoopRenderer() {
  type NoopNode = { tag: string };
  return createRenderer<NoopNode, NoopNode>({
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
}

describe("P2-T4 Git Graph context menu, branch dialog, and conflict banner", () => {
  const scopes: EffectScope[] = [];

  beforeEach(() => {
    vi.clearAllMocks();
    injectedGitGraphStore = null;
  });

  afterEach(() => {
    injectedGitGraphStore = null;
    while (scopes.length > 0) {
      scopes.pop()!.stop();
    }
  });

  it("renders WorkspaceGitConflictBanner with operation label, abort button, conflicted files, and conditional external IDE button", async () => {
    const mergeApp = createSSRApp({
      render: () =>
        h(WorkspaceGitConflictBanner, {
          inProgressOp: "merge",
          conflictedFiles: ["src/a.ts", "src/b.ts"],
          showExternalIdeButton: true,
          externalIdeLabel: "Open in VS Code",
        }),
    });
    mergeApp.use(createAppI18n());
    const mergeHtml = await renderToString(mergeApp);
    expect(mergeHtml).toContain('data-testid="ws-gg-conflict-banner"');
    expect(mergeHtml).toContain("Merge in progress");
    expect(mergeHtml).toContain("2 conflicted");
    expect(mergeHtml).toContain('data-testid="ws-gg-conflict-abort"');
    expect(mergeHtml).toContain("src/a.ts");
    expect(mergeHtml).toContain("src/b.ts");
    expect(mergeHtml).toContain('data-testid="ws-gg-conflict-open-external"');
    expect(mergeHtml).toContain("Open in VS Code");
    expect(mergeHtml.toLowerCase()).not.toContain("three-way");
    expect(mergeHtml.toLowerCase()).not.toContain("accept incoming");

    // Without inProgressOp or external IDE button, hide Abort & external IDE triggers
    const unknownApp = createSSRApp({
      render: () =>
        h(WorkspaceGitConflictBanner, {
          inProgressOp: null,
          conflictedFiles: ["src/c.ts"],
          showExternalIdeButton: false,
        }),
    });
    unknownApp.use(createAppI18n());
    const unknownHtml = await renderToString(unknownApp);
    expect(unknownHtml).toContain("Unresolved conflicts");
    expect(unknownHtml).not.toContain('data-testid="ws-gg-conflict-abort"');
    expect(unknownHtml).not.toContain('data-testid="ws-gg-conflict-open-external"');
  });

  it("validates branch names in WorkspaceGitBranchDialog and surfaces busy agents and submit payloads", async () => {
    const submitted: Array<{ name: string; checkout: boolean }> = [];
    type BranchExposed = {
      branchName: string;
      checkoutAfterCreate: boolean;
      validationError: string;
      displayedError: string;
      onSubmit: () => void;
    };
    let exposed: BranchExposed | null = null;
    const renderer = createNoopRenderer();
    const Harness = { ...WorkspaceGitBranchDialog, render: () => null } as Component;
    const app = renderer.createApp({
      render: () =>
        h(Harness, {
          open: true,
          startPoint: "bbbb2222bbbb2222",
          startPointLabel: "bbbb2222",
          busyAgents: [{ memberId: "m-1", name: "Backend", channelId: "ch-1", channelName: "api" }],
          onSubmit: (payload: { name: string; checkout: boolean }) => submitted.push(payload),
          ref: (inst: unknown) => {
            exposed = inst as BranchExposed | null;
          },
        }),
    });
    app.use(createAppI18n());
    app.provide(ssrContextKey, { modules: new Set() });
    app.mount({ tag: "root" });

    try {
      expect(exposed!.checkoutAfterCreate).toBe(true);
      exposed!.onSubmit();
      expect(submitted).toHaveLength(0);
      expect(exposed!.displayedError).toContain("required");

      for (const invalid of ["bad branch", "a..b", "foo.lock", "-leading", "a//b"]) {
        exposed!.branchName = invalid;
        await nextTick();
        expect(exposed!.validationError).toContain("valid Git branch name");
        exposed!.onSubmit();
        expect(submitted).toHaveLength(0);
      }

      exposed!.branchName = "  feat/new-ui  ";
      exposed!.checkoutAfterCreate = false;
      await nextTick();
      expect(exposed!.validationError).toBe("");
      exposed!.onSubmit();
      expect(submitted).toEqual([{ name: "feat/new-ui", checkout: false }]);
    } finally {
      app.unmount();
    }
  });

  it("handles context-menu scoping, checkout, create/delete branch, merge conflict, cherry-pick, abort, and triple refresh", async () => {
    const scope = effectScope();
    scopes.push(scope);
    const workspace = scope.run(() =>
      useWorkspaceMultiRoot({ roomId: "room-1", activeChannelId: "ch-gg", autoLoad: false }),
    )!;
    workspace.roots.value = [SAMPLE_ROOT];
    workspace.rootChanges.value = [
      {
        rootId: SAMPLE_ROOT.rootId,
        rootLabel: SAMPLE_ROOT.label,
        kind: SAMPLE_ROOT.kind,
        channelId: SAMPLE_ROOT.channelId,
        channelName: SAMPLE_ROOT.channelName,
        isGitRepo: true,
        branch: SAMPLE_ROOT.branch,
        headSha: "aaaa1111aaaa1111",
        files: [
          {
            path: "src/from-changes.ts",
            oldPath: null,
            status: "U",
            staged: false,
            unstaged: true,
            conflicted: true,
            insertions: null,
            deletions: null,
          },
        ],
        truncated: false,
      },
    ];
    const loadChangesSpy = vi.spyOn(workspace, "loadChanges").mockResolvedValue(undefined);
    const loadRootsSpy = vi.spyOn(workspace, "loadRoots").mockResolvedValue(undefined);
    const openDiffSpy = vi.spyOn(workspace, "openDiff");

    const gitGraph = scope.run(() =>
      useWorkspaceGitGraph({
        roomId: () => workspace.roomId.value,
        roots: () => workspace.roots.value,
        activeChannelId: () => workspace.activeChannelId.value,
        autoLoad: false,
      }),
    )!;
    const refreshSpy = vi.spyOn(gitGraph, "refresh").mockResolvedValue(undefined);

    const headRef: WorkspaceGitCommitRef = {
      name: "conflua/git-graph",
      fullName: "refs/heads/conflua/git-graph",
      kind: "local",
      remote: null,
      isHead: true,
    };
    const localRef: WorkspaceGitCommitRef = {
      name: "feat/topic",
      fullName: "refs/heads/feat/topic",
      kind: "local",
      remote: null,
      isHead: false,
    };
    const remoteRef: WorkspaceGitCommitRef = {
      name: "origin/feat/topic",
      fullName: "refs/remotes/origin/feat/topic",
      kind: "remote",
      remote: "origin",
      isHead: false,
    };
    const normalCommit = makeCommit({ refs: [headRef, localRef, remoteRef] });
    const mergeCommit = makeCommit({
      sha: "cccc3333cccc3333cccc3333cccc3333cccc3333",
      shortSha: "cccc3333",
      parents: ["aaaa1111aaaa1111", "bbbb2222bbbb2222"],
      subject: "Merge branch feat/topic",
    });

    gitGraph.selectedRootId.value = SAMPLE_ROOT.rootId;
    gitGraph.headBranch.value = "conflua/git-graph";
    gitGraph.isDetached.value = false;
    gitGraph.commits.value = [normalCommit, mergeCommit];

    const externalPayloads: Array<{ rootId: string; channelId: string | null; path: string }> = [];

    type ViewExposed = {
      contextLocalBranches: WorkspaceGitCommitRef[];
      contextRemoteBranches: WorkspaceGitCommitRef[];
      contextIsMergeCommit: boolean;
      contextCanMerge: boolean;
      effectiveConflictedFiles: string[];
      showConflictBanner: boolean;
      isActionBusy: boolean;
      branchDialog: { open: boolean; startPoint: string; serverError: string };
      actionDialog: {
        open: boolean;
        confirmTone: string;
        description: string;
        conflictedFiles: string[];
      };
      onTableContextMenuCapture: (event: MouseEvent) => void;
      onContextCheckout: (refName: string) => void;
      onContextOpenCreateBranch: (commit: WorkspaceGitCommit) => void;
      onSubmitCreateBranch: (payload: { name: string; checkout: boolean }) => Promise<void>;
      onContextDeleteBranch: (branchName: string) => void;
      onContextMerge: (refName: string) => void;
      onContextCherryPick: (commit: WorkspaceGitCommit) => void;
      onClickAbort: () => void;
      onClickRefresh: () => Promise<void>;
      onConfirmActionDialog: () => Promise<void>;
      onOpenConflictFile: (path: string) => void;
      onOpenConflictExternal: () => void;
      onContextSelectForCompare: (commit: WorkspaceGitCommit) => void;
      onContextCompareWithAnchor: (commit: WorkspaceGitCommit) => void;
      onOpenCommitDiff: (file: {
        path: string;
        oldPath: string | null;
        status: string;
        insertions: number | null;
        deletions: number | null;
        isBinary: boolean;
      }) => void;
      onOpenCommitFile: (file: {
        path: string;
        oldPath: string | null;
        status: string;
        insertions: number | null;
        deletions: number | null;
        isBinary: boolean;
      }) => void;
      copyCommitSubject: (subject: string) => Promise<void>;
    };
    let exposed: ViewExposed | null = null;
    const renderer = createNoopRenderer();
    injectedGitGraphStore = gitGraph;
    const Harness = { ...WorkspaceGitGraphView, render: () => null } as Component;
    const app = renderer.createApp({
      render: () =>
        h(Harness, {
          workspace,
          showExternalIdeButton: true,
          externalIdeLabel: "Open in VS Code",
          onOpenExternal: (payload: { rootId: string; channelId: string | null; path: string }) =>
            externalPayloads.push(payload),
          ref: (inst: unknown) => {
            exposed = inst as ViewExposed | null;
          },
        }),
    });
    app.use(createAppI18n());
    app.provide(ssrContextKey, { modules: new Set() });
    app.mount({ tag: "root" });

    try {
      const FakeElement = class FakeElement {};
      vi.stubGlobal("Element", FakeElement);
      // 1. Context menu target ignores non-row clicks, preserves desktop guard, and excludes HEAD local branch
      const stopSpy = vi.fn();
      const preventSpy = vi.fn();
      const nonRowTarget = Object.assign(new FakeElement(), { closest: () => null });
      exposed!.onTableContextMenuCapture({
        target: nonRowTarget,
        defaultPrevented: false,
        shiftKey: false,
        preventDefault: preventSpy,
        stopPropagation: stopSpy,
      } as unknown as MouseEvent);
      expect(stopSpy).toHaveBeenCalledTimes(1);
      expect(preventSpy).not.toHaveBeenCalled();

      // In desktop shell (non-dev), non-row right click must still prevent native WebView menu.
      vi.stubGlobal("window", {
        __confluaDesktopShell: { kind: "tauri", apiVersion: 2 },
        matchMedia: () => ({ matches: false }),
        getSelection: () => null,
      });
      const desktopStopSpy = vi.fn();
      const desktopPreventSpy = vi.fn();
      exposed!.onTableContextMenuCapture({
        target: nonRowTarget,
        defaultPrevented: false,
        shiftKey: false,
        preventDefault: desktopPreventSpy,
        stopPropagation: desktopStopSpy,
      } as unknown as MouseEvent);
      expect(desktopStopSpy).toHaveBeenCalledTimes(1);
      if (!import.meta.env.DEV) {
        expect(desktopPreventSpy).toHaveBeenCalledTimes(1);
      }
      vi.stubGlobal("window", undefined);

      const rowTarget = Object.assign(new FakeElement(), {
        closest: (selector: string) =>
          selector === "[data-commit-sha]" ? { dataset: { commitSha: normalCommit.sha } } : null,
      });
      exposed!.onTableContextMenuCapture({
        target: rowTarget,
        stopPropagation: vi.fn(),
      } as unknown as MouseEvent);
      expect(exposed!.contextLocalBranches.map((item) => item.name)).toEqual(["feat/topic"]);
      expect(exposed!.contextRemoteBranches.map((item) => item.name)).toEqual([
        "origin/feat/topic",
      ]);

      // Badge-scoped right click filters to that specific remote branch
      const remoteBadgeTarget = Object.assign(new FakeElement(), {
        closest: (selector: string) => {
          if (selector === "[data-commit-sha]") {
            return { dataset: { commitSha: normalCommit.sha } };
          }
          if (selector === "[data-ref-full-name]") {
            return { dataset: { refFullName: remoteRef.fullName } };
          }
          return null;
        },
      });
      exposed!.onTableContextMenuCapture({
        target: remoteBadgeTarget,
        stopPropagation: vi.fn(),
      } as unknown as MouseEvent);
      expect(exposed!.contextLocalBranches).toEqual([]);
      expect(exposed!.contextRemoteBranches.map((item) => item.name)).toEqual([
        "origin/feat/topic",
      ]);

      // 2. Idle checkout runs directly and triggers triple refresh
      mockedCheckout.mockResolvedValueOnce(makeWriteResult("checkout"));
      exposed!.onContextCheckout("feat/topic");
      await vi.waitFor(() => expect(mockedCheckout).toHaveBeenCalledTimes(1));
      expect(mockedCheckout).toHaveBeenCalledWith(
        "room-1",
        expect.objectContaining({ rootId: SAMPLE_ROOT.rootId, ref: "feat/topic" }),
      );
      await vi.waitFor(() => expect(refreshSpy).toHaveBeenCalledTimes(1));
      expect(loadChangesSpy).toHaveBeenCalledTimes(1);
      expect(loadRootsSpy).toHaveBeenCalledWith(true);
      await vi.waitFor(() => expect(exposed!.isActionBusy).toBe(false));

      // 3. Create branch keeps dialog open on 409 error and closes on success
      exposed!.onContextOpenCreateBranch(normalCommit);
      expect(exposed!.branchDialog.open).toBe(true);
      expect(exposed!.branchDialog.startPoint).toBe(normalCommit.sha);

      mockedCreateBranch.mockRejectedValueOnce(
        new ApiClientError("Exists", "http_error", {
          code: "workspace_git_branch_exists",
          status: 409,
          gitStderr: "fatal: a branch named 'feat/dup' already exists",
        }),
      );
      await exposed!.onSubmitCreateBranch({ name: "feat/dup", checkout: true });
      expect(exposed!.branchDialog.open).toBe(true);
      expect(exposed!.branchDialog.serverError).toContain("already exists");

      refreshSpy.mockClear();
      loadChangesSpy.mockClear();
      loadRootsSpy.mockClear();
      mockedCreateBranch.mockResolvedValueOnce(makeWriteResult("create-branch"));
      await exposed!.onSubmitCreateBranch({ name: "feat/fresh", checkout: true });
      expect(exposed!.branchDialog.open).toBe(false);
      expect(mockedCreateBranch).toHaveBeenLastCalledWith(
        "room-1",
        expect.objectContaining({
          rootId: SAMPLE_ROOT.rootId,
          name: "feat/fresh",
          startPoint: normalCommit.sha,
          checkout: true,
        }),
      );
      expect(refreshSpy).toHaveBeenCalledTimes(1);
      expect(loadChangesSpy).toHaveBeenCalledTimes(1);
      expect(loadRootsSpy).toHaveBeenCalledWith(true);

      // 4. Delete branch always requires destructive confirmation (-d only)
      exposed!.onContextDeleteBranch("feat/topic");
      expect(exposed!.actionDialog.open).toBe(true);
      expect(exposed!.actionDialog.confirmTone).toBe("destructive");
      expect(mockedDeleteBranch).not.toHaveBeenCalled();
      mockedDeleteBranch.mockResolvedValueOnce(makeWriteResult("delete-branch"));
      await exposed!.onConfirmActionDialog();
      expect(mockedDeleteBranch).toHaveBeenCalledWith(
        "room-1",
        expect.objectContaining({ rootId: SAMPLE_ROOT.rootId, name: "feat/topic" }),
      );

      // 5. Merge conflict updates banner deduplicated file list and triggers triple refresh
      refreshSpy.mockClear();
      loadChangesSpy.mockClear();
      loadRootsSpy.mockClear();
      exposed!.onContextMerge("feat/topic");
      expect(exposed!.actionDialog.open).toBe(true);
      expect(mockedMerge).not.toHaveBeenCalled();
      mockedMerge.mockRejectedValueOnce(
        new ApiClientError("Conflict", "http_error", {
          code: "workspace_git_conflict",
          status: 409,
          gitStderr: "CONFLICT in src/from-changes.ts and src/from-error.ts",
          conflictedFiles: ["src/from-changes.ts", "src/from-error.ts"],
        }),
      );
      await exposed!.onConfirmActionDialog();
      expect(exposed!.showConflictBanner).toBe(true);
      expect(exposed!.effectiveConflictedFiles).toEqual([
        "src/from-changes.ts",
        "src/from-error.ts",
      ]);
      expect(refreshSpy).toHaveBeenCalledTimes(1);
      expect(loadChangesSpy).toHaveBeenCalledTimes(1);
      expect(loadRootsSpy).toHaveBeenCalledWith(true);

      // 6. Conflict banner file click opens read-only diff; external IDE emits root payload
      exposed!.onOpenConflictFile("src/from-error.ts");
      expect(openDiffSpy).toHaveBeenCalledWith(SAMPLE_ROOT.rootId, "src/from-error.ts");
      exposed!.onOpenConflictExternal();
      expect(externalPayloads).toEqual([
        { rootId: SAMPLE_ROOT.rootId, channelId: "ch-gg", path: "" },
      ]);

      // 7. Merge commits cannot be cherry-picked; normal commits confirm first
      exposed!.onContextCherryPick(mergeCommit);
      expect(mockedCherryPick).not.toHaveBeenCalled();
      exposed!.onContextCherryPick(normalCommit);
      expect(exposed!.actionDialog.open).toBe(true);
      mockedCherryPick.mockResolvedValueOnce(makeWriteResult("cherry-pick"));
      await exposed!.onConfirmActionDialog();
      expect(mockedCherryPick).toHaveBeenCalledWith(
        "room-1",
        expect.objectContaining({ rootId: SAMPLE_ROOT.rootId, sha: normalCommit.sha }),
      );

      // 8. Abort requires confirm and clears lastConflictFiles on clean success
      gitGraph.inProgressOp.value = "merge";
      exposed!.onClickAbort();
      expect(exposed!.actionDialog.open).toBe(true);
      expect(exposed!.actionDialog.confirmTone).toBe("destructive");
      mockedAbort.mockResolvedValueOnce(makeWriteResult("abort", { inProgressOp: null }));
      await exposed!.onConfirmActionDialog();
      expect(mockedAbort).toHaveBeenCalledWith(
        "room-1",
        expect.objectContaining({ rootId: SAMPLE_ROOT.rootId }),
      );
      expect(exposed!.effectiveConflictedFiles).toEqual(["src/from-changes.ts"]);

      // 8b. External / changes-list conflict resolution clears stale lastConflictFiles on refresh or gitGraphRevision
      exposed!.onContextMerge("feat/topic");
      mockedMerge.mockRejectedValueOnce(
        new ApiClientError("Conflict", "http_error", {
          code: "workspace_git_conflict",
          status: 409,
          gitStderr: "CONFLICT in src/resolved-externally.ts",
          conflictedFiles: ["src/resolved-externally.ts"],
        }),
      );
      await exposed!.onConfirmActionDialog();
      workspace.rootChanges.value = [
        {
          ...workspace.rootChanges.value[0]!,
          files: [],
          conflictedCount: 0,
          inProgressOp: null,
        },
      ];
      gitGraph.inProgressOp.value = null;
      expect(exposed!.showConflictBanner).toBe(true);
      expect(exposed!.effectiveConflictedFiles).toEqual(["src/resolved-externally.ts"]);

      refreshSpy.mockClear();
      loadChangesSpy.mockClear();
      loadRootsSpy.mockClear();
      await exposed!.onClickRefresh();
      expect(exposed!.showConflictBanner).toBe(false);
      expect(exposed!.effectiveConflictedFiles).toEqual([]);
      expect(refreshSpy).toHaveBeenCalledTimes(1);
      expect(loadChangesSpy).toHaveBeenCalledTimes(1);
      expect(loadRootsSpy).toHaveBeenCalledWith(true);

      // Re-trigger conflict, then resolve via WorkspaceChangesList commit (notifyGitGraphChanged)
      exposed!.onContextMerge("feat/topic");
      mockedMerge.mockRejectedValueOnce(
        new ApiClientError("Conflict", "http_error", {
          code: "workspace_git_conflict",
          status: 409,
          gitStderr: "CONFLICT in src/resolved-via-commit.ts",
          conflictedFiles: ["src/resolved-via-commit.ts"],
        }),
      );
      await exposed!.onConfirmActionDialog();
      expect(exposed!.showConflictBanner).toBe(true);
      workspace.notifyGitGraphChanged();
      await nextTick();
      expect(exposed!.showConflictBanner).toBe(false);
      expect(exposed!.effectiveConflictedFiles).toEqual([]);

      // 9. Copy commit subject uses clipboard utility
      await exposed!.copyCommitSubject(normalCommit.subject);
      expect(mockedCopyText).toHaveBeenCalledWith(normalCommit.subject);

      // 10. Context compare anchor + startCompare + parentIndex forwarding + commit-file tab
      const openCommitDiffSpy = vi.spyOn(workspace, "openCommitDiff");
      const openCommitFileSpy = vi.spyOn(workspace, "openCommitFile");
      const startCompareSpy = vi.spyOn(gitGraph, "startCompare").mockResolvedValue(undefined);
      exposed!.onContextSelectForCompare(normalCommit);
      expect(gitGraph.compareAnchorSha.value).toBe(normalCommit.sha);
      exposed!.onContextCompareWithAnchor(mergeCommit);
      expect(startCompareSpy).toHaveBeenCalledWith(normalCommit.sha, mergeCommit.sha);

      gitGraph.selectedCommitSha.value = mergeCommit.sha;
      gitGraph.selectedParentIndex.value = 1;
      const sampleFile = {
        path: "src/merge.ts",
        oldPath: null,
        status: "M",
        insertions: 3,
        deletions: 1,
        isBinary: false,
      };
      exposed!.onOpenCommitDiff(sampleFile);
      expect(openCommitDiffSpy).toHaveBeenCalledWith(
        SAMPLE_ROOT.rootId,
        mergeCommit.sha,
        "src/merge.ts",
        expect.objectContaining({ parentIndex: 1 }),
      );
      exposed!.onOpenCommitFile(sampleFile);
      expect(openCommitFileSpy).toHaveBeenCalledWith(
        SAMPLE_ROOT.rootId,
        mergeCommit.sha,
        "src/merge.ts",
        expect.any(Object),
      );
    } finally {
      vi.unstubAllGlobals();
      app.unmount();
      injectedGitGraphStore = null;
    }
  });

  it("renders conflict banner and forwards external IDE button inside WorkspaceEditorStage", async () => {
    const scope = effectScope();
    scopes.push(scope);
    const workspace = scope.run(() =>
      useWorkspaceMultiRoot({ roomId: "room-1", activeChannelId: "ch-gg", autoLoad: false }),
    )!;
    workspace.roots.value = [SAMPLE_ROOT];
    workspace.openGitGraph();

    const gitGraph = scope.run(() =>
      useWorkspaceGitGraph({
        roomId: () => workspace.roomId.value,
        roots: () => workspace.roots.value,
        activeChannelId: () => workspace.activeChannelId.value,
        autoLoad: false,
      }),
    )!;
    gitGraph.selectedRootId.value = SAMPLE_ROOT.rootId;
    gitGraph.inProgressOp.value = "cherry-pick";
    gitGraph.commits.value = [makeCommit()];
    injectedGitGraphStore = gitGraph;

    const app = createSSRApp({
      render: () =>
        h(WorkspaceEditorStage, {
          workspace,
          showExternalIdeButton: true,
          externalIdeLabel: "Open in Cursor",
        }),
    });
    app.use(createAppI18n());
    const html = await renderToString(app);
    expect(html).toContain('data-testid="ws-gg-conflict-banner"');
    expect(html).toContain("Cherry-pick in progress");
    expect(html).toContain('data-testid="ws-gg-conflict-open-external"');
    expect(html).toContain("Open in Cursor");
  });
});
