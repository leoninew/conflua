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
  fetchWorkspaceGitCommitDetail,
  fetchWorkspaceGitTagDetail,
  postWorkspaceGitAbort,
  postWorkspaceGitCheckout,
  postWorkspaceGitCherryPick,
  postWorkspaceGitContinue,
  postWorkspaceGitCreateBranch,
  postWorkspaceGitCreateTag,
  postWorkspaceGitDeleteBranch,
  postWorkspaceGitDeleteRemoteBranch,
  postWorkspaceGitDeleteTag,
  postWorkspaceGitMerge,
  postWorkspaceGitPushBranch,
  postWorkspaceGitPushTag,
  postWorkspaceGitRebase,
  postWorkspaceGitRenameBranch,
  postWorkspaceGitReset,
  postWorkspaceGitRevert,
  postWorkspaceGitStashApply,
  postWorkspaceGitStashBranch,
  postWorkspaceGitStashDrop,
  postWorkspaceGitStashPop,
  postWorkspaceGitStashPush,
} from "@/services/workspaceFilesApi";
import type {
  WorkspaceGitCommit,
  WorkspaceGitCommitRef,
  WorkspaceGitResetMode,
  WorkspaceGitStash,
  WorkspaceGitTagDetailResponse,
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
import WorkspaceGitResetDialog from "@/domains/workspace/WorkspaceGitResetDialog.vue";
import WorkspaceGitStashDialog from "@/domains/workspace/WorkspaceGitStashDialog.vue";
import WorkspaceGitTagDialog from "@/domains/workspace/WorkspaceGitTagDialog.vue";

const mockedCommitDetail = vi.mocked(fetchWorkspaceGitCommitDetail);
const mockedTagDetail = vi.mocked(fetchWorkspaceGitTagDetail);
const mockedCheckout = vi.mocked(postWorkspaceGitCheckout);
const mockedCreateBranch = vi.mocked(postWorkspaceGitCreateBranch);
const mockedDeleteBranch = vi.mocked(postWorkspaceGitDeleteBranch);
const mockedMerge = vi.mocked(postWorkspaceGitMerge);
const mockedCherryPick = vi.mocked(postWorkspaceGitCherryPick);
const mockedAbort = vi.mocked(postWorkspaceGitAbort);
const mockedContinue = vi.mocked(postWorkspaceGitContinue);
const mockedStashPush = vi.mocked(postWorkspaceGitStashPush);
const mockedStashApply = vi.mocked(postWorkspaceGitStashApply);
const mockedStashPop = vi.mocked(postWorkspaceGitStashPop);
const mockedStashDrop = vi.mocked(postWorkspaceGitStashDrop);
const mockedStashBranch = vi.mocked(postWorkspaceGitStashBranch);
const mockedCreateTag = vi.mocked(postWorkspaceGitCreateTag);
const mockedDeleteTag = vi.mocked(postWorkspaceGitDeleteTag);
const mockedPushTag = vi.mocked(postWorkspaceGitPushTag);
const mockedRenameBranch = vi.mocked(postWorkspaceGitRenameBranch);
const mockedPushBranch = vi.mocked(postWorkspaceGitPushBranch);
const mockedDeleteRemoteBranch = vi.mocked(postWorkspaceGitDeleteRemoteBranch);
const mockedRevert = vi.mocked(postWorkspaceGitRevert);
const mockedRebase = vi.mocked(postWorkspaceGitRebase);
const mockedReset = vi.mocked(postWorkspaceGitReset);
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
    expect(mergeHtml).toContain('data-testid="ws-gg-conflict-continue"');
    expect(mergeHtml).toMatch(/disabled\b[^>]*data-testid="ws-gg-conflict-continue"/);
    expect(mergeHtml).toContain('data-testid="ws-gg-conflict-abort"');
    expect(mergeHtml).toContain("src/a.ts");
    expect(mergeHtml).toContain("src/b.ts");
    expect(mergeHtml).toContain('data-testid="ws-gg-conflict-open-external"');
    expect(mergeHtml).toContain("Open in VS Code");
    expect(mergeHtml.toLowerCase()).not.toContain("three-way");
    expect(mergeHtml.toLowerCase()).not.toContain("accept incoming");

    // When all conflicts are resolved during an in-progress op, Continue button becomes enabled
    const readyApp = createSSRApp({
      render: () =>
        h(WorkspaceGitConflictBanner, {
          inProgressOp: "rebase",
          conflictedFiles: [],
          showExternalIdeButton: false,
        }),
    });
    readyApp.use(createAppI18n());
    const readyHtml = await renderToString(readyApp);
    expect(readyHtml).toContain("Rebase in progress");
    expect(readyHtml).toContain('data-testid="ws-gg-conflict-continue"');
    expect(readyHtml).not.toMatch(/disabled\b[^>]*data-testid="ws-gg-conflict-continue"/);

    // Without inProgressOp or external IDE button, hide Continue, Abort & external IDE triggers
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
    expect(unknownHtml).not.toContain('data-testid="ws-gg-conflict-continue"');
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

  it("validates WorkspaceGitStashDialog, WorkspaceGitTagDialog, WorkspaceGitResetDialog, and WorkspaceGitBranchDialog rename/stash-branch modes", async () => {
    const renderer = createNoopRenderer();

    // 1. Stash dialog submits trimmed message & includeUntracked
    const stashPayloads: Array<{ message: string; includeUntracked: boolean }> = [];
    type StashExposed = { message: string; includeUntracked: boolean; onSubmit: () => void };
    let stashExposed: StashExposed | null = null;
    const StashHarness = { ...WorkspaceGitStashDialog, render: () => null } as Component;
    const stashApp = renderer.createApp({
      render: () =>
        h(StashHarness, {
          open: true,
          uncommittedCount: 3,
          onSubmit: (p: { message: string; includeUntracked: boolean }) => stashPayloads.push(p),
          ref: (inst: unknown) => {
            stashExposed = inst as StashExposed | null;
          },
        }),
    });
    stashApp.use(createAppI18n());
    stashApp.provide(ssrContextKey, { modules: new Set() });
    stashApp.mount({ tag: "root" });
    try {
      stashExposed!.message = "  wip refactor  ";
      stashExposed!.includeUntracked = true;
      stashExposed!.onSubmit();
      expect(stashPayloads).toEqual([{ message: "wip refactor", includeUntracked: true }]);
    } finally {
      stashApp.unmount();
    }

    // 2. Tag dialog validates tag name, annotated message requirement, and multi-remote selection
    const tagPayloads: Array<{
      name: string;
      annotated: boolean;
      message: string;
      push: boolean;
      remote?: string;
    }> = [];
    type TagExposed = {
      tagName: string;
      annotated: boolean;
      tagMessage: string;
      pushAfterCreate: boolean;
      selectedRemote: string;
      nameValidationError: string;
      messageValidationError: string;
      onSelectType: (annotated: boolean) => void;
      onSubmit: () => void;
    };
    let tagExposed: TagExposed | null = null;
    const TagHarness = { ...WorkspaceGitTagDialog, render: () => null } as Component;
    const tagApp = renderer.createApp({
      render: () =>
        h(TagHarness, {
          open: true,
          targetSha: "bbbb2222bbbb2222",
          targetShortSha: "bbbb2222",
          remotes: [
            { name: "origin", fetchUrl: "a", pushUrl: "a" },
            { name: "upstream", fetchUrl: "b", pushUrl: "b" },
          ],
          onSubmit: (p: {
            name: string;
            annotated: boolean;
            message: string;
            push: boolean;
            remote?: string;
          }) => tagPayloads.push(p),
          ref: (inst: unknown) => {
            tagExposed = inst as TagExposed | null;
          },
        }),
    });
    tagApp.use(createAppI18n());
    tagApp.provide(ssrContextKey, { modules: new Set() });
    tagApp.mount({ tag: "root" });
    try {
      tagExposed!.onSubmit();
      expect(tagPayloads).toHaveLength(0);
      expect(tagExposed!.nameValidationError).toContain("required");

      tagExposed!.tagName = "bad tag";
      await nextTick();
      expect(tagExposed!.nameValidationError).toContain("valid Git tag name");

      tagExposed!.tagName = "release/v1.2.0";
      tagExposed!.onSelectType(true);
      await nextTick();
      tagExposed!.onSubmit();
      expect(tagPayloads).toHaveLength(0);
      expect(tagExposed!.messageValidationError).toContain("required");

      tagExposed!.tagMessage = "Release 1.2.0 notes";
      tagExposed!.pushAfterCreate = true;
      tagExposed!.selectedRemote = "upstream";
      await nextTick();
      tagExposed!.onSubmit();
      expect(tagPayloads).toEqual([
        {
          name: "release/v1.2.0",
          annotated: true,
          message: "Release 1.2.0 notes",
          push: true,
          remote: "upstream",
        },
      ]);
    } finally {
      tagApp.unmount();
    }

    // 3. Reset dialog defaults to mixed and supports hard mode with warning
    const resetPayloads: Array<{ mode: WorkspaceGitResetMode }> = [];
    type ResetExposed = { mode: WorkspaceGitResetMode; onSubmit: () => void };
    let resetExposed: ResetExposed | null = null;
    const ResetHarness = { ...WorkspaceGitResetDialog, render: () => null } as Component;
    const resetApp = renderer.createApp({
      render: () =>
        h(ResetHarness, {
          open: true,
          targetSha: "bbbb2222bbbb2222",
          targetShortSha: "bbbb2222",
          currentBranch: "develop",
          uncommittedCount: 4,
          onSubmit: (p: { mode: WorkspaceGitResetMode }) => resetPayloads.push(p),
          ref: (inst: unknown) => {
            resetExposed = inst as ResetExposed | null;
          },
        }),
    });
    resetApp.use(createAppI18n());
    resetApp.provide(ssrContextKey, { modules: new Set() });
    resetApp.mount({ tag: "root" });
    try {
      expect(resetExposed!.mode).toBe("mixed");
      resetExposed!.mode = "hard";
      resetExposed!.onSubmit();
      expect(resetPayloads).toEqual([{ mode: "hard" }]);
    } finally {
      resetApp.unmount();
    }

    // 4. Branch dialog in rename mode rejects unchanged name and submits renamed name
    const renamePayloads: Array<{ name: string; checkout: boolean }> = [];
    type RenameExposed = { branchName: string; validationError: string; onSubmit: () => void };
    let renameExposed: RenameExposed | null = null;
    const BranchHarness = { ...WorkspaceGitBranchDialog, render: () => null } as Component;
    const renameApp = renderer.createApp({
      render: () =>
        h(BranchHarness, {
          open: true,
          mode: "rename",
          startPoint: "feat/old",
          startPointLabel: "feat/old",
          initialName: "feat/old",
          onSubmit: (p: { name: string; checkout: boolean }) => renamePayloads.push(p),
          ref: (inst: unknown) => {
            renameExposed = inst as RenameExposed | null;
          },
        }),
    });
    renameApp.use(createAppI18n());
    renameApp.provide(ssrContextKey, { modules: new Set() });
    renameApp.mount({ tag: "root" });
    try {
      renameExposed!.onSubmit();
      expect(renamePayloads).toHaveLength(0);
      expect(renameExposed!.validationError).toContain("different");

      renameExposed!.branchName = "feat/new";
      await nextTick();
      renameExposed!.onSubmit();
      expect(renamePayloads).toEqual([{ name: "feat/new", checkout: true }]);
    } finally {
      renameApp.unmount();
    }
  });

  it("executes Stage 2 stash, tag, branch, commit, and conflict continue workflows in WorkspaceGitGraphView", async () => {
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
        headSha: "bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222",
        files: [
          {
            path: "src/wip.ts",
            oldPath: null,
            status: "M",
            staged: false,
            unstaged: true,
            conflicted: false,
            insertions: 2,
            deletions: 1,
          },
        ],
        truncated: false,
      },
    ];
    vi.spyOn(workspace, "loadChanges").mockResolvedValue(undefined);
    vi.spyOn(workspace, "loadRoots").mockResolvedValue(undefined);

    const gitGraph = scope.run(() =>
      useWorkspaceGitGraph({
        roomId: () => workspace.roomId.value,
        roots: () => workspace.roots.value,
        activeChannelId: () => workspace.activeChannelId.value,
        autoLoad: false,
      }),
    )!;
    vi.spyOn(gitGraph, "refresh").mockResolvedValue(undefined);

    const tagRef: WorkspaceGitCommitRef = {
      name: "release/v1.0.0",
      fullName: "refs/tags/release/v1.0.0",
      kind: "tag",
      remote: null,
      isHead: false,
    };
    const remoteRef: WorkspaceGitCommitRef = {
      name: "origin/feat/stale",
      fullName: "refs/remotes/origin/feat/stale",
      kind: "remote",
      remote: "origin",
      isHead: false,
    };
    const commit = makeCommit({ refs: [tagRef, remoteRef] });
    const stash: WorkspaceGitStash = {
      index: 0,
      selector: "stash@{0}",
      sha: "eeee1111eeee1111eeee1111eeee1111eeee1111",
      shortSha: "eeee1111",
      parentSha: commit.sha,
      branchName: "conflua/git-graph",
      createdAt: "2027-01-02T16:30:00Z",
      message: "WIP stash",
    };

    gitGraph.selectedRootId.value = SAMPLE_ROOT.rootId;
    gitGraph.headBranch.value = "conflua/git-graph";
    gitGraph.isDetached.value = false;
    gitGraph.commits.value = [commit];
    gitGraph.stashes.value = [stash];
    gitGraph.remotes.value = [
      { name: "origin", fetchUrl: "a", pushUrl: "a" },
      { name: "upstream", fetchUrl: "b", pushUrl: "b" },
    ];

    type Stage2ActionsExposed = {
      isActionBusy: boolean;
      contextTarget: { kind: string } | null;
      contextTags: WorkspaceGitCommitRef[];
      actionDialog: {
        open: boolean;
        confirmTone: string;
        confirmLabel: string;
        checkboxLabel: string;
        checkboxChecked: boolean;
      };
      branchDialog: { open: boolean; mode: string; stashIndex: number | null; initialName: string };
      stashDialog: { open: boolean };
      tagDialog: { open: boolean };
      resetDialog: { open: boolean };
      tagDetailDialog: { open: boolean; detail: WorkspaceGitTagDetailResponse | null };
      onTableContextMenuCapture: (event: MouseEvent) => void;
      onUpdateActionDialogCheckbox: (checked: boolean) => void;
      onUpdateActionDialogRemote: (remote: string) => void;
      onConfirmActionDialog: () => Promise<void>;
      onContextOpenStashPush: () => void;
      onSubmitStashPush: (p: { message: string; includeUntracked: boolean }) => Promise<void>;
      onContextStashApply: (s: WorkspaceGitStash) => void;
      onContextStashPop: (s: WorkspaceGitStash) => void;
      onContextOpenStashBranch: (s: WorkspaceGitStash) => void;
      onSubmitBranchDialog: (p: { name: string; checkout: boolean }) => Promise<void>;
      onContextStashDrop: (s: WorkspaceGitStash) => void;
      onContextOpenAddTag: (c: WorkspaceGitCommit) => void;
      onSubmitCreateTag: (p: {
        name: string;
        annotated: boolean;
        message: string;
        push: boolean;
        remote?: string;
      }) => Promise<void>;
      onContextViewTagDetails: (name: string) => void;
      onContextPushTag: (name: string) => void;
      onContextDeleteTag: (name: string) => void;
      onContextRevertCommit: (c: WorkspaceGitCommit) => void;
      onContextMergeCommit: (c: WorkspaceGitCommit) => void;
      onContextCheckoutDetached: (c: WorkspaceGitCommit) => void;
      onContextOpenReset: (c: WorkspaceGitCommit) => void;
      onSubmitReset: (p: { mode: WorkspaceGitResetMode }) => Promise<void>;
      onContextOpenRenameBranch: (name: string) => void;
      onContextPushBranch: (name: string) => void;
      onContextRebase: (ref: string) => void;
      onContextDeleteBranch: (name: string) => void;
      onContextForceDeleteBranch: (name: string) => void;
      onContextDeleteRemoteBranch: (refItem: WorkspaceGitCommitRef) => void;
      onClickContinue: () => void;
      copyCommitFullMessage: (c: WorkspaceGitCommit) => Promise<void>;
      copyNamedRef: (name: string, kind: "branch" | "tag") => Promise<void>;
    };

    let exposed: Stage2ActionsExposed | null = null;
    const renderer = createNoopRenderer();
    injectedGitGraphStore = gitGraph;
    const Harness = { ...WorkspaceGitGraphView, render: () => null } as Component;
    const app = renderer.createApp({
      render: () =>
        h(Harness, {
          workspace,
          ref: (inst: unknown) => {
            exposed = inst as Stage2ActionsExposed | null;
          },
        }),
    });
    app.use(createAppI18n());
    app.provide(ssrContextKey, { modules: new Set() });
    app.mount({ tag: "root" });

    try {
      const FakeElement = class FakeElement {};
      vi.stubGlobal("Element", FakeElement);

      // Context menu recognizes uncommitted row, stash row, and tag badge
      const ucTarget = Object.assign(new FakeElement(), {
        closest: (selector: string) =>
          selector === "[data-commit-sha]" ? { dataset: { commitSha: "__uncommitted__" } } : null,
      });
      exposed!.onTableContextMenuCapture({
        target: ucTarget,
        stopPropagation: vi.fn(),
      } as unknown as MouseEvent);
      expect(exposed!.contextTarget?.kind).toBe("uncommitted");

      const stashTarget = Object.assign(new FakeElement(), {
        closest: (selector: string) =>
          selector === "[data-stash-index]" ? { dataset: { stashIndex: "0" } } : null,
      });
      exposed!.onTableContextMenuCapture({
        target: stashTarget,
        stopPropagation: vi.fn(),
      } as unknown as MouseEvent);
      expect(exposed!.contextTarget?.kind).toBe("stash");

      const tagBadgeTarget = Object.assign(new FakeElement(), {
        closest: (selector: string) => {
          if (selector === "[data-commit-sha]") {
            return { dataset: { commitSha: commit.sha } };
          }
          if (selector === "[data-ref-full-name]") {
            return { dataset: { refFullName: tagRef.fullName } };
          }
          return null;
        },
      });
      exposed!.onTableContextMenuCapture({
        target: tagBadgeTarget,
        stopPropagation: vi.fn(),
      } as unknown as MouseEvent);
      expect(exposed!.contextTags.map((t) => t.name)).toEqual(["release/v1.0.0"]);

      // Stash push / apply / pop / branch / drop
      mockedStashPush.mockResolvedValueOnce(makeWriteResult("stash-push"));
      exposed!.onContextOpenStashPush();
      expect(exposed!.stashDialog.open).toBe(true);
      await exposed!.onSubmitStashPush({ message: "save wip", includeUntracked: true });
      expect(mockedStashPush).toHaveBeenCalledWith(
        "room-1",
        expect.objectContaining({
          rootId: SAMPLE_ROOT.rootId,
          message: "save wip",
          includeUntracked: true,
        }),
      );
      expect(exposed!.stashDialog.open).toBe(false);

      mockedStashApply.mockResolvedValueOnce(makeWriteResult("stash-apply"));
      exposed!.onContextStashApply(stash);
      await vi.waitFor(() => expect(mockedStashApply).toHaveBeenCalledTimes(1));
      await vi.waitFor(() => expect(exposed!.isActionBusy).toBe(false));

      mockedStashPop.mockResolvedValueOnce(makeWriteResult("stash-pop"));
      exposed!.onContextStashPop(stash);
      await vi.waitFor(() => expect(mockedStashPop).toHaveBeenCalledTimes(1));
      await vi.waitFor(() => expect(exposed!.isActionBusy).toBe(false));

      mockedStashBranch.mockResolvedValueOnce(makeWriteResult("stash-branch"));
      exposed!.onContextOpenStashBranch(stash);
      expect(exposed!.branchDialog.mode).toBe("stash-branch");
      await exposed!.onSubmitBranchDialog({ name: "feat/from-stash", checkout: true });
      expect(mockedStashBranch).toHaveBeenCalledWith(
        "room-1",
        expect.objectContaining({ index: 0, name: "feat/from-stash" }),
      );

      mockedStashDrop.mockResolvedValueOnce(makeWriteResult("stash-drop"));
      exposed!.onContextStashDrop(stash);
      expect(exposed!.actionDialog.confirmTone).toBe("destructive");
      await exposed!.onConfirmActionDialog();
      expect(mockedStashDrop).toHaveBeenCalledWith("room-1", expect.objectContaining({ index: 0 }));

      // Tag create / detail / push / delete (with remote deletion checkbox)
      mockedCreateTag.mockResolvedValueOnce(makeWriteResult("tag-create"));
      exposed!.onContextOpenAddTag(commit);
      await exposed!.onSubmitCreateTag({
        name: "release/v2.0.0",
        annotated: true,
        message: "v2 notes",
        push: true,
        remote: "upstream",
      });
      expect(mockedCreateTag).toHaveBeenCalledWith(
        "room-1",
        expect.objectContaining({
          name: "release/v2.0.0",
          targetSha: commit.sha,
          annotated: true,
          message: "v2 notes",
          push: true,
          remote: "upstream",
        }),
      );

      mockedTagDetail.mockResolvedValueOnce({
        rootId: SAMPLE_ROOT.rootId,
        name: "release/v1.0.0",
        fullName: "refs/tags/release/v1.0.0",
        isAnnotated: true,
        targetSha: commit.sha,
        targetShortSha: commit.shortSha,
        taggerName: "Alice",
        taggerEmail: "alice@example.com",
        taggedAt: "2027-01-02T16:30:00Z",
        message: "Annotated release notes",
      });
      exposed!.onContextViewTagDetails("release/v1.0.0");
      await vi.waitFor(() => expect(exposed!.tagDetailDialog.detail?.isAnnotated).toBe(true));

      mockedPushTag.mockResolvedValueOnce(makeWriteResult("tag-push"));
      exposed!.onContextPushTag("release/v1.0.0");
      exposed!.onUpdateActionDialogRemote("upstream");
      await exposed!.onConfirmActionDialog();
      expect(mockedPushTag).toHaveBeenCalledWith(
        "room-1",
        expect.objectContaining({ name: "release/v1.0.0", remote: "upstream" }),
      );

      mockedDeleteTag.mockResolvedValueOnce(makeWriteResult("tag-delete"));
      exposed!.onContextDeleteTag("release/v1.0.0");
      exposed!.onUpdateActionDialogCheckbox(true);
      exposed!.onUpdateActionDialogRemote("upstream");
      await exposed!.onConfirmActionDialog();
      expect(mockedDeleteTag).toHaveBeenCalledWith(
        "room-1",
        expect.objectContaining({
          name: "release/v1.0.0",
          deleteRemote: true,
          remote: "upstream",
        }),
      );

      // Commit actions: revert, merge commit, detached checkout, reset, copy full message
      mockedRevert.mockResolvedValueOnce(makeWriteResult("revert"));
      exposed!.onContextRevertCommit(commit);
      await exposed!.onConfirmActionDialog();
      expect(mockedRevert).toHaveBeenCalledWith(
        "room-1",
        expect.objectContaining({ sha: commit.sha }),
      );

      mockedMerge.mockResolvedValueOnce(makeWriteResult("merge"));
      exposed!.onContextMergeCommit(commit);
      await exposed!.onConfirmActionDialog();
      expect(mockedMerge).toHaveBeenCalledWith(
        "room-1",
        expect.objectContaining({ ref: commit.sha }),
      );

      mockedCheckout.mockResolvedValueOnce(makeWriteResult("checkout", { headBranch: null }));
      exposed!.onContextCheckoutDetached(commit);
      await exposed!.onConfirmActionDialog();
      expect(mockedCheckout).toHaveBeenCalledWith(
        "room-1",
        expect.objectContaining({ ref: commit.sha, detach: true }),
      );

      mockedReset.mockResolvedValueOnce(makeWriteResult("reset"));
      exposed!.onContextOpenReset(commit);
      await exposed!.onSubmitReset({ mode: "hard" });
      expect(mockedReset).toHaveBeenCalledWith(
        "room-1",
        expect.objectContaining({ sha: commit.sha, mode: "hard" }),
      );

      mockedCommitDetail.mockResolvedValueOnce({
        rootId: SAMPLE_ROOT.rootId,
        sha: commit.sha,
        shortSha: commit.shortSha,
        parents: commit.parents,
        subject: "feat: subject line",
        body: "Detailed body line",
        authorName: "Alice",
        authorEmail: "alice@example.com",
        authoredAt: commit.authoredAt,
        committerName: "Alice",
        committerEmail: "alice@example.com",
        committedAt: commit.committedAt,
        refs: [],
        isHead: false,
        files: [],
        totalFiles: 0,
        truncated: false,
        stats: { insertions: 0, deletions: 0 },
      });
      await exposed!.copyCommitFullMessage(commit);
      expect(mockedCopyText).toHaveBeenCalledWith("feat: subject line\n\nDetailed body line");

      // Branch actions: rename, push branch (+ --force-with-lease), rebase, unmerged -d -> -D escalation, delete remote
      mockedRenameBranch.mockResolvedValueOnce(makeWriteResult("branch-rename"));
      exposed!.onContextOpenRenameBranch("feat/old");
      expect(exposed!.branchDialog.mode).toBe("rename");
      await exposed!.onSubmitBranchDialog({ name: "feat/new", checkout: true });
      expect(mockedRenameBranch).toHaveBeenCalledWith(
        "room-1",
        expect.objectContaining({ oldName: "feat/old", newName: "feat/new" }),
      );

      mockedPushBranch
        .mockRejectedValueOnce(
          new ApiClientError("Rejected", "http_error", {
            code: "workspace_git_non_fast_forward",
            status: 409,
          }),
        )
        .mockResolvedValueOnce(makeWriteResult("branch-push"));
      exposed!.onContextPushBranch("feat/new");
      exposed!.onUpdateActionDialogCheckbox(true);
      exposed!.onUpdateActionDialogRemote("origin");
      await exposed!.onConfirmActionDialog();
      expect(exposed!.actionDialog.open).toBe(true);
      expect(exposed!.actionDialog.confirmTone).toBe("destructive");
      await exposed!.onConfirmActionDialog();
      expect(mockedPushBranch).toHaveBeenLastCalledWith(
        "room-1",
        expect.objectContaining({
          name: "feat/new",
          remote: "origin",
          setUpstream: true,
          forceWithLease: true,
        }),
      );

      mockedRebase.mockResolvedValueOnce(makeWriteResult("rebase"));
      exposed!.onContextRebase("origin/develop");
      await exposed!.onConfirmActionDialog();
      expect(mockedRebase).toHaveBeenCalledWith(
        "room-1",
        expect.objectContaining({ ref: "origin/develop" }),
      );

      mockedDeleteBranch
        .mockRejectedValueOnce(
          new ApiClientError("Unmerged", "http_error", {
            code: "workspace_git_branch_unmerged",
            status: 409,
          }),
        )
        .mockResolvedValueOnce(makeWriteResult("branch-delete"));
      exposed!.onContextDeleteBranch("feat/unmerged");
      await exposed!.onConfirmActionDialog();
      expect(exposed!.actionDialog.open).toBe(true);
      expect(exposed!.actionDialog.confirmTone).toBe("destructive");
      await exposed!.onConfirmActionDialog();
      expect(mockedDeleteBranch).toHaveBeenLastCalledWith(
        "room-1",
        expect.objectContaining({ name: "feat/unmerged", force: true }),
      );

      mockedDeleteRemoteBranch.mockResolvedValueOnce(makeWriteResult("remote-branch-delete"));
      exposed!.onContextDeleteRemoteBranch(remoteRef);
      expect(exposed!.actionDialog.confirmTone).toBe("destructive");
      await exposed!.onConfirmActionDialog();
      expect(mockedDeleteRemoteBranch).toHaveBeenCalledWith(
        "room-1",
        expect.objectContaining({ remote: "origin", branch: "feat/stale" }),
      );

      await exposed!.copyNamedRef("feat/new", "branch");
      expect(mockedCopyText).toHaveBeenCalledWith("feat/new");

      // Conflict banner Continue calls postWorkspaceGitContinue when conflicts are clear
      gitGraph.inProgressOp.value = "rebase";
      mockedContinue.mockResolvedValueOnce(makeWriteResult("continue", { inProgressOp: null }));
      exposed!.onClickContinue();
      await vi.waitFor(() => expect(mockedContinue).toHaveBeenCalledTimes(1));
      await vi.waitFor(() => expect(exposed!.isActionBusy).toBe(false));
      expect(mockedContinue).toHaveBeenCalledWith(
        "room-1",
        expect.objectContaining({ rootId: SAMPLE_ROOT.rootId }),
      );

      // Rebase conflict populates lastConflictFiles + sentence-cased title; subsequent changes refresh clears stale conflict cache
      mockedRebase.mockRejectedValueOnce(
        new ApiClientError("Conflict", "http_error", {
          code: "workspace_git_conflict",
          status: 409,
          conflictedFiles: ["shared.txt"],
          gitStderr: "CONFLICT (content): Merge conflict in shared.txt",
        }),
      );
      exposed!.onContextRebase("origin/develop");
      await exposed!.onConfirmActionDialog();
      expect(exposed!.actionDialog.open).toBe(true);
      expect((exposed!.actionDialog as { title?: string }).title).toBe("Rebase failed");
      expect(
        (exposed as unknown as { effectiveConflictedFiles: string[] }).effectiveConflictedFiles,
      ).toEqual(["shared.txt"]);

      // Simulating workspace.loadChanges() delivering fresh 0-conflict snapshot immediately unlocks Continue
      workspace.rootChanges.value = [
        {
          rootId: SAMPLE_ROOT.rootId,
          rootLabel: "git-graph",
          kind: "worktree",
          channelId: "ch-gg",
          channelName: "git-graph",
          isGitRepo: true,
          branch: "conflua/git-graph",
          headSha: commit.sha,
          inProgressOp: "rebase",
          files: [
            {
              path: "shared.txt",
              oldPath: null,
              status: "M",
              indexStatus: "M",
              worktreeStatus: " ",
              staged: true,
              unstaged: false,
              conflicted: false,
              insertions: 1,
              deletions: 1,
            },
          ],
          truncated: false,
        },
      ];
      await nextTick();
      expect(
        (exposed as unknown as { effectiveConflictedFiles: string[] }).effectiveConflictedFiles,
      ).toEqual([]);

      // Dropping an actively selected stash clears selectedStashIndex before refresh
      gitGraph.selectedStashIndex.value = 0;
      mockedStashDrop.mockResolvedValueOnce(makeWriteResult("stash-drop"));
      exposed!.onContextStashDrop(stash);
      await exposed!.onConfirmActionDialog();
      expect(gitGraph.selectedStashIndex.value).toBeNull();
    } finally {
      vi.unstubAllGlobals();
      app.unmount();
      injectedGitGraphStore = null;
    }
  });

  it("handles Stage 3 worktree channel switch, graph root switch, worktree channel creation, and quote commit actions", async () => {
    const scope = effectScope();
    scopes.push(scope);
    const workspace = scope.run(() =>
      useWorkspaceMultiRoot({ roomId: "room-1", activeChannelId: "ch-gg", autoLoad: false }),
    )!;
    const otherRoot: WorkspaceRoot = {
      rootId: "channel:ch-other",
      kind: "worktree",
      label: "feat-other",
      channelId: "ch-other",
      channelName: "feat-other",
      path: "D:/repo/feat-other",
      isGitRepo: true,
      branch: "feat/other",
    };
    workspace.roots.value = [SAMPLE_ROOT, otherRoot];
    const loadRootsSpy = vi.spyOn(workspace, "loadRoots").mockResolvedValue(undefined);

    const gitGraph = scope.run(() =>
      useWorkspaceGitGraph({
        roomId: () => workspace.roomId.value,
        roots: () => workspace.roots.value,
        activeChannelId: () => workspace.activeChannelId.value,
        autoLoad: false,
      }),
    )!;
    gitGraph.selectedRootId.value = SAMPLE_ROOT.rootId;
    const selectRootSpy = vi.spyOn(gitGraph, "selectRoot").mockResolvedValue(undefined);

    const commit = makeCommit({
      sha: "cccc3333cccc3333cccc3333cccc3333cccc3333",
      shortSha: "cccc3333",
      subject: "feat: collaborate on git graph",
    });

    type Stage3Exposed = {
      onContextSwitchWorktreeChannel: (channelId: string) => void;
      onContextViewWorktreeInGraph: (rootId: string) => Promise<void>;
      onContextCreateWorktreeChannel: (baseBranch: string) => void;
      onContextQuoteCommit: (c: WorkspaceGitCommit) => void;
    };

    const switchedChannels: string[] = [];
    const createdWorktrees: Array<{ baseBranch: string }> = [];
    const quotedTexts: string[] = [];

    const renderer = createNoopRenderer();
    injectedGitGraphStore = gitGraph;
    const Harness = { ...WorkspaceGitGraphView, render: () => null } as Component;

    let exposed: Stage3Exposed | null = null;
    const app = renderer.createApp({
      render: () =>
        h(Harness, {
          workspace,
          canQuoteToChat: true,
          canCreateWorktreeChannel: true,
          onSwitchChannel: (channelId: string) => switchedChannels.push(channelId),
          onCreateWorktreeChannel: (payload: { baseBranch: string }) =>
            createdWorktrees.push(payload),
          onQuoteCommit: (text: string) => quotedTexts.push(text),
          ref: (inst: unknown) => {
            exposed = inst as Stage3Exposed | null;
          },
        }),
    });
    app.use(createAppI18n());
    app.provide(ssrContextKey, { modules: new Set() });
    app.mount({ tag: "root" });

    try {
      exposed!.onContextSwitchWorktreeChannel("  ch-other  ");
      expect(switchedChannels).toEqual(["ch-other"]);

      // Existing root switches directly without reloading roots
      await exposed!.onContextViewWorktreeInGraph("channel:ch-other");
      expect(loadRootsSpy).not.toHaveBeenCalled();
      expect(selectRootSpy).toHaveBeenCalledWith("channel:ch-other");

      // Missing root triggers force reload before selecting
      await exposed!.onContextViewWorktreeInGraph("channel:ch-newly-created");
      expect(loadRootsSpy).toHaveBeenCalledWith(true);
      expect(selectRootSpy).toHaveBeenLastCalledWith("channel:ch-newly-created");

      exposed!.onContextCreateWorktreeChannel("feat/other");
      exposed!.onContextCreateWorktreeChannel(commit.shortSha);
      expect(createdWorktrees).toEqual([{ baseBranch: "feat/other" }, { baseBranch: "cccc3333" }]);

      exposed!.onContextQuoteCommit(commit);
      expect(quotedTexts).toEqual(["`cccc3333` feat: collaborate on git graph"]);
    } finally {
      app.unmount();
    }

    // Verify guards block quote and create-worktree-channel when disabled
    const blockedCreated: Array<{ baseBranch: string }> = [];
    const blockedQuoted: string[] = [];
    let blockedExposed: Stage3Exposed | null = null;
    const blockedApp = renderer.createApp({
      render: () =>
        h(Harness, {
          workspace,
          canQuoteToChat: false,
          canCreateWorktreeChannel: false,
          onCreateWorktreeChannel: (payload: { baseBranch: string }) =>
            blockedCreated.push(payload),
          onQuoteCommit: (text: string) => blockedQuoted.push(text),
          ref: (inst: unknown) => {
            blockedExposed = inst as Stage3Exposed | null;
          },
        }),
    });
    blockedApp.use(createAppI18n());
    blockedApp.provide(ssrContextKey, { modules: new Set() });
    blockedApp.mount({ tag: "root" });

    try {
      blockedExposed!.onContextCreateWorktreeChannel("feat/other");
      blockedExposed!.onContextQuoteCommit(commit);
      expect(blockedCreated).toEqual([]);
      expect(blockedQuoted).toEqual([]);
    } finally {
      blockedApp.unmount();
      injectedGitGraphStore = null;
    }
  });
});
