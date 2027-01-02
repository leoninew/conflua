import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { effectScope, ref, type EffectScope } from "vue";

vi.mock("@/services/workspaceFilesApi", () => ({
  WORKSPACE_GIT_COMPARE_WORKING: "WORKING",
  fetchWorkspaceRoots: vi.fn(),
  fetchWorkspaceTree: vi.fn(),
  searchWorkspaceFiles: vi.fn(),
  fetchWorkspaceFile: vi.fn(),
  fetchWorkspaceGitChanges: vi.fn(),
  fetchWorkspaceGitDiff: vi.fn(),
  fetchWorkspaceGitCommitDiff: vi.fn(),
  fetchWorkspaceGitCommitFile: vi.fn(),
  fetchWorkspaceGitCompareDiff: vi.fn(),
  fetchWorkspaceGitStashDiff: vi.fn(),
}));

import {
  fetchWorkspaceFile,
  fetchWorkspaceGitChanges,
  fetchWorkspaceGitCommitDiff,
  fetchWorkspaceGitCommitFile,
  fetchWorkspaceGitCompareDiff,
  fetchWorkspaceGitDiff,
  fetchWorkspaceGitStashDiff,
  fetchWorkspaceRoots,
  fetchWorkspaceTree,
  searchWorkspaceFiles,
} from "@/services/workspaceFilesApi";
import { useWorkspaceMultiRoot } from "@/domains/workspace/useWorkspaceMultiRoot";
import {
  GIT_GRAPH_TAB_KEY,
  makeCommitCompareDiffTabKey,
  makeCommitDiffTabKey,
  makeCommitFileTabKey,
  makeStashDiffTabKey,
} from "@/domains/workspace/workspacePaths";

const mockedRoots = vi.mocked(fetchWorkspaceRoots);
const mockedTree = vi.mocked(fetchWorkspaceTree);
const mockedSearch = vi.mocked(searchWorkspaceFiles);
const mockedFile = vi.mocked(fetchWorkspaceFile);
const mockedChanges = vi.mocked(fetchWorkspaceGitChanges);
const mockedDiff = vi.mocked(fetchWorkspaceGitDiff);
const mockedCommitDiff = vi.mocked(fetchWorkspaceGitCommitDiff);
const mockedCommitFile = vi.mocked(fetchWorkspaceGitCommitFile);
const mockedCompareDiff = vi.mocked(fetchWorkspaceGitCompareDiff);
const mockedStashDiff = vi.mocked(fetchWorkspaceGitStashDiff);

describe("useWorkspaceMultiRoot", () => {
  const scopes: EffectScope[] = [];

  function createStore(options: Parameters<typeof useWorkspaceMultiRoot>[0]) {
    const scope = effectScope();
    scopes.push(scope);
    return scope.run(() => useWorkspaceMultiRoot(options))!;
  }

  afterEach(() => {
    while (scopes.length > 0) {
      scopes.pop()?.stop();
    }
  });

  beforeEach(() => {
    vi.resetAllMocks();
    mockedRoots.mockResolvedValue({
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
          label: "conflua-wb",
          branch: "conflua/file-workbench",
          channelId: "ch-wb",
          channelName: "file-wb",
          path: "D:/repo/conflua-wb",
          isGitRepo: true,
        },
      ],
    });
    mockedTree.mockResolvedValue({
      rootId: "main",
      rootPath: "D:/repo/conflua",
      currentPath: "",
      entries: [
        {
          name: "README.md",
          path: "README.md",
          kind: "file",
          size: 100,
          mtimeMs: 1,
          hidden: false,
          ignored: false,
        },
      ],
      truncated: false,
    });
    mockedChanges.mockResolvedValue({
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
          headSha: "abc12345",
          files: [{ path: "README.md", oldPath: null, status: "M", insertions: 5, deletions: 2 }],
          truncated: false,
        },
      ],
    });
    mockedFile.mockImplementation(async (_roomId, opts) => ({
      rootId: opts.rootId ?? "main",
      path: opts.path,
      content: `# ${opts.rootId}:${opts.path}\n`,
      size: 20,
      mtimeMs: 1,
      isBinary: false,
      truncated: false,
      encoding: "utf-8",
      lineEnding: "lf",
      languageHint: "markdown",
    }));
    mockedDiff.mockImplementation(async (_roomId, opts) => ({
      rootId: opts.rootId ?? "main",
      path: opts.path,
      oldPath: null,
      status: "M",
      languageHint: "markdown",
      originalExists: true,
      modifiedExists: true,
      originalContent: "old",
      modifiedContent: "new",
      isBinary: false,
      truncated: false,
      unifiedDiff: "@@ -1 +1 @@\n-old\n+new\n",
    }));
    mockedCommitDiff.mockImplementation(async (_roomId, opts) => ({
      rootId: opts.rootId ?? "main",
      sha: opts.sha,
      parentIndex: opts.parentIndex ?? 0,
      parentSha: "bbbb2222cccc3333dddd4444eeee5555ffff6666",
      path: opts.path,
      oldPath: opts.oldPath ?? null,
      status: opts.oldPath ? "R" : "M",
      languageHint: "typescript",
      originalExists: true,
      modifiedExists: true,
      originalContent: "export const v = 1;\n",
      modifiedContent: "export const v = 2;\n",
      isBinary: false,
      truncated: false,
      unifiedDiff: "@@ -1 +1 @@\n-export const v = 1;\n+export const v = 2;\n",
    }));
    mockedCommitFile.mockImplementation(async (_roomId, opts) => ({
      rootId: opts.rootId ?? "main",
      sha: opts.sha,
      shortSha: opts.sha.slice(0, 8),
      path: opts.path,
      content: `// snapshot @ ${opts.sha}\n`,
      size: 24,
      isBinary: false,
      truncated: false,
      encoding: "utf-8",
      lineEnding: "lf",
      languageHint: "typescript",
    }));
    mockedCompareDiff.mockImplementation(async (_roomId, opts) => ({
      rootId: opts.rootId ?? "main",
      baseSha: opts.base,
      headSha: opts.head === "WORKING" ? null : opts.head,
      headIsWorking: opts.head === "WORKING",
      path: opts.path,
      oldPath: opts.oldPath ?? null,
      status: opts.oldPath ? "R" : "M",
      languageHint: "typescript",
      originalExists: true,
      modifiedExists: true,
      originalContent: "const base = 1;\n",
      modifiedContent: "const head = 2;\n",
      isBinary: false,
      truncated: false,
      unifiedDiff: "@@ -1 +1 @@\n-const base = 1;\n+const head = 2;\n",
    }));
    mockedStashDiff.mockImplementation(async (_roomId, opts) => ({
      rootId: opts.rootId ?? "main",
      index: opts.index,
      selector: `stash@{${opts.index}}`,
      sha: "aaaa1111bbbb2222cccc3333dddd4444eeee5555",
      parentSha: "5f88f5900123456789abcdef0123456789abcdef",
      path: opts.path,
      oldPath: opts.oldPath ?? null,
      status: opts.oldPath ? "R" : "M",
      languageHint: "typescript",
      originalExists: true,
      modifiedExists: true,
      originalContent: "const before = 1;\n",
      modifiedContent: "const stashed = 2;\n",
      isBinary: false,
      truncated: false,
      unifiedDiff: "@@ -1 +1 @@\n-const before = 1;\n+const stashed = 2;\n",
    }));
    mockedSearch.mockResolvedValue({
      query: "README",
      matches: [
        {
          rootId: "main",
          rootLabel: "conflua",
          path: "README.md",
          name: "README.md",
          directory: "",
        },
      ],
      truncated: false,
    });
  });

  it("loads roots, expands main and active worktree channel, and maps git statuses", async () => {
    const store = createStore({
      roomId: "room-1",
      activeChannelId: "ch-wb",
      autoLoad: false,
    });
    await Promise.all([store.loadRoots(true), store.loadChanges()]);

    expect(store.expandedRootIds.has("main")).toBe(true);
    expect(store.expandedRootIds.has("channel:ch-wb")).toBe(true);
    expect(store.getFileStatus("channel:ch-wb", "README.md")).toBe("M");
    expect(store.getFileStatus("main", "README.md")).toBeNull();
    expect(store.totalChangeCount.value).toBe(1);
  });

  it("opens markdown as preview by default, allows separate source tab, and disambiguates cross-root names", async () => {
    const store = createStore({
      roomId: "room-1",
      autoLoad: false,
      searchDebounceMs: 0,
    });
    await store.loadRoots(true);

    const previewMain = store.openFile("main", "docs/plan.md");
    expect(previewMain.viewKind).toBe("preview");
    expect(store.needsRootDisambiguation(previewMain)).toBe(false);

    const lineTargetMd = store.openFile("main", "docs/plan.md", { line: 42, column: 3 });
    expect(lineTargetMd.viewKind).toBe("source");
    expect(lineTargetMd.target).toEqual({ line: 42, column: 3 });
    expect(lineTargetMd.key).not.toBe(previewMain.key);

    const sourceMain = store.openMarkdownSource(previewMain);
    expect(sourceMain.viewKind).toBe("source");
    expect(sourceMain.key).toBe(lineTargetMd.key);
    expect(store.tabs.value).toHaveLength(2);
    expect(store.needsRootDisambiguation(previewMain)).toBe(false);

    const previewWt = store.openFile("channel:ch-wb", "docs/plan.md");
    expect(previewWt.viewKind).toBe("preview");
    expect(store.needsRootDisambiguation(previewMain)).toBe(true);
    expect(store.needsRootDisambiguation(previewWt)).toBe(true);

    const diffWt = store.openDiff("channel:ch-wb", "docs/plan.md");
    expect(diffWt.viewKind).toBe("diff");
    await Promise.resolve();
    expect(mockedDiff).toHaveBeenCalledWith(
      "room-1",
      expect.objectContaining({ rootId: "channel:ch-wb", path: "docs/plan.md" }),
    );

    const payload = store.buildExternalOpenPayload({
      rootId: "channel:ch-wb",
      path: "src/app.ts",
      target: { line: 42, column: 3 },
    });
    expect(payload).toEqual({
      rootId: "channel:ch-wb",
      channelId: "ch-wb",
      path: "src/app.ts",
      line: 42,
      column: 3,
    });
  });

  it("closes active tab gracefully, runs cross-root search, and resets on room change", async () => {
    const roomId = ref("room-1");
    const store = createStore({ roomId, autoLoad: false, searchDebounceMs: 0 });
    await store.loadRoots(true);

    const tab1 = store.openFile("main", "a.ts", { line: 10 });
    const tab2 = store.openFile("main", "b.ts");
    expect(store.activeTabKey.value).toBe(tab2.key);

    store.closeTab(tab2.key);
    expect(store.activeTabKey.value).toBe(tab1.key);

    await store.runSearch("README");
    expect(store.searchMatches.value).toHaveLength(1);
    expect(mockedSearch).toHaveBeenCalledWith(
      "room-1",
      expect.objectContaining({ query: "README" }),
    );

    store.toggleSidebarMode();
    expect(store.sidebarMode.value).toBe("changes");

    roomId.value = "room-2";
    await Promise.resolve();
    expect(store.tabs.value).toHaveLength(0);
    expect(store.roots.value).toHaveLength(0);
    expect(store.searchMatches.value).toHaveLength(0);
  });

  it("reuses initialFileData in openFile without refetching and applies precomputed search matches", async () => {
    const store = createStore({ roomId: "room-1", autoLoad: false });
    const preloaded = {
      rootId: "main",
      path: "src/app.ts",
      content: "export const ok = true;\n",
      size: 24,
      mtimeMs: 2,
      isBinary: false,
      truncated: false,
      encoding: "utf-8",
      lineEnding: "lf",
      languageHint: "typescript",
    };

    const tab = store.openFile("main", "src/app.ts", {
      line: 1,
      initialFileData: preloaded,
    });
    await Promise.resolve();

    expect(tab.fileData).toEqual(preloaded);
    expect(tab.loading).toBe(false);
    expect(tab.error).toBeNull();
    expect(mockedFile).not.toHaveBeenCalled();

    store.sidebarMode.value = "changes";
    store.applySearchResults("index.ts", [
      {
        rootId: "main",
        rootLabel: "conflua",
        path: "web/src/i18n/index.ts",
        name: "index.ts",
        directory: "web/src/i18n",
      },
    ]);
    expect(store.sidebarMode.value).toBe("files");
    expect(store.searchQuery.value).toBe("index.ts");
    expect(store.searchMatches.value).toHaveLength(1);
    expect(store.searchLoading.value).toBe(false);
    expect(store.searchError.value).toBeNull();
  });

  it("defers git changes loading when autoLoadChanges is false and loads new channel worktree on switch", async () => {
    const roomId = ref("");
    const activeChannelId = ref<string | null>("ch-main");
    const store = createStore({
      roomId,
      activeChannelId,
      autoLoad: true,
      autoLoadChanges: false,
    });

    await Promise.resolve();
    expect(mockedRoots).not.toHaveBeenCalled();
    expect(mockedChanges).not.toHaveBeenCalled();

    // Activate room in files mode: loads roots + main tree, but does NOT fetch git changes yet.
    roomId.value = "room-1";
    await vi.waitFor(() => expect(store.roots.value).toHaveLength(2));
    expect(mockedRoots).toHaveBeenCalledTimes(1);
    expect(mockedTree).toHaveBeenCalledTimes(1);
    expect(mockedTree).toHaveBeenLastCalledWith(
      "room-1",
      expect.objectContaining({ rootId: "main", path: "" }),
    );
    expect(mockedChanges).not.toHaveBeenCalled();

    // Switching channel while activated expands and loads the worktree root directory on demand.
    activeChannelId.value = "ch-wb";
    await vi.waitFor(() => expect(mockedTree).toHaveBeenCalledTimes(2));
    expect(store.expandedRootIds.has("channel:ch-wb")).toBe(true);
    expect(mockedTree).toHaveBeenLastCalledWith(
      "room-1",
      expect.objectContaining({ rootId: "channel:ch-wb", path: "" }),
    );

    // Switching sidebar to changes mode lazily loads git changes once.
    store.setSidebarMode("changes");
    await vi.waitFor(() => expect(mockedChanges).toHaveBeenCalledTimes(1));
  });

  it("lazily loads git changes on openGitGraph when autoLoadChanges is false", async () => {
    const roomId = ref("room-1");
    const store = createStore({
      roomId,
      autoLoad: true,
      autoLoadChanges: false,
    });

    await vi.waitFor(() => expect(store.roots.value).toHaveLength(2));
    expect(mockedChanges).not.toHaveBeenCalled();

    store.openGitGraph();
    await vi.waitFor(() => expect(mockedChanges).toHaveBeenCalledTimes(1));
  });

  it("opens multiple commit-diff tabs for the same file without colliding with working-tree diff", async () => {
    const store = createStore({ roomId: "room-1", autoLoad: false });
    await store.loadRoots(true);

    const wtDiff = store.openDiff("main", "src/app.ts");
    const c1Diff = store.openCommitDiff("main", "aaaa111122223333", "src/app.ts", {
      shortSha: "aaaa1111",
      oldPath: "src/old-app.ts",
    });
    const c2Diff = store.openCommitDiff("main", "cccc444455556666", "src/app.ts");

    await vi.waitFor(() => {
      expect(c1Diff.commitDiffData).not.toBeNull();
      expect(c2Diff.commitDiffData).not.toBeNull();
    });

    expect(store.tabs.value).toHaveLength(3);
    expect(c1Diff.key).not.toBe(wtDiff.key);
    expect(c1Diff.key).not.toBe(c2Diff.key);
    expect(c1Diff.commitShortSha).toBe("aaaa1111");
    expect(c2Diff.commitShortSha).toBe("cccc4444");
    expect(store.activeTabKey.value).toBe(c2Diff.key);
    expect(mockedCommitDiff).toHaveBeenCalledWith(
      "room-1",
      expect.objectContaining({
        rootId: "main",
        sha: "aaaa111122223333",
        path: "src/app.ts",
        oldPath: "src/old-app.ts",
      }),
    );

    // Reopening the same commit diff activates existing tab without refetching
    mockedCommitDiff.mockClear();
    const reopened = store.openCommitDiff("main", "aaaa111122223333", "src/app.ts");
    expect(reopened).toBe(c1Diff);
    expect(store.activeTabKey.value).toBe(c1Diff.key);
    expect(mockedCommitDiff).not.toHaveBeenCalled();

    // Explicit refresh forces refetch
    await store.refreshTab(c1Diff.key);
    expect(mockedCommitDiff).toHaveBeenCalledTimes(1);

    // Closing commit-diff tab falls back cleanly
    store.closeTab(c1Diff.key);
    expect(store.tabs.value).toHaveLength(2);
    expect(store.activeTabKey.value).toBe(c2Diff.key);
  });

  it("supports closeOtherTabs, closeTabsToRight, closeAllTabs and aborts closed in-flight requests", async () => {
    const signals = new Map<string, AbortSignal | undefined>();
    mockedFile.mockImplementation((_roomId, opts) => {
      signals.set(opts.path, opts.signal);
      return new Promise(() => {});
    });

    const store = createStore({ roomId: "room-1", autoLoad: false });
    await store.loadRoots(true);

    const t1 = store.openFile("main", "a.ts");
    const t2 = store.openFile("main", "b.ts");
    store.openFile("main", "c.ts");
    const t4 = store.openFile("main", "d.ts");
    expect(store.activeTabKey.value).toBe(t4.key);

    // closeTabsToRight moves activeTabKey to target when active tab was to the right
    store.closeTabsToRight(t2.key);
    expect(store.tabs.value.map((tab) => tab.key)).toEqual([t1.key, t2.key]);
    expect(store.activeTabKey.value).toBe(t2.key);
    expect(signals.get("c.ts")?.aborted).toBe(true);
    expect(signals.get("d.ts")?.aborted).toBe(true);
    expect(signals.get("a.ts")?.aborted).toBe(false);
    expect(signals.get("b.ts")?.aborted).toBe(false);

    // closeOtherTabs keeps only target and aborts others
    store.closeOtherTabs(t1.key);
    expect(store.tabs.value.map((tab) => tab.key)).toEqual([t1.key]);
    expect(store.activeTabKey.value).toBe(t1.key);
    expect(signals.get("b.ts")?.aborted).toBe(true);
    expect(signals.get("a.ts")?.aborted).toBe(false);

    // Unknown key is a no-op
    store.closeOtherTabs("missing-key");
    expect(store.tabs.value.map((tab) => tab.key)).toEqual([t1.key]);

    // closeAllTabs clears tabs, resets activeTabKey, and aborts remaining request
    store.closeAllTabs();
    expect(store.tabs.value).toHaveLength(0);
    expect(store.activeTabKey.value).toBeNull();
    expect(signals.get("a.ts")?.aborted).toBe(true);
  });

  it("collapses only target root subdirectories and refreshes a single directory forcefully", async () => {
    const store = createStore({ roomId: "room-1", autoLoad: false });
    await store.loadRoots(true);

    store.expandedRootIds.add("main");
    store.expandedRootIds.add("channel:ch-wb");
    store.expandedDirKeys.add("main\0src");
    store.expandedDirKeys.add("main\0src/utils");
    store.expandedDirKeys.add("channel:ch-wb\0src");

    store.collapseRootSubdirs("main");
    expect(store.expandedRootIds.has("main")).toBe(true);
    expect(store.expandedDirKeys.has("main\0src")).toBe(false);
    expect(store.expandedDirKeys.has("main\0src/utils")).toBe(false);
    expect(store.expandedDirKeys.has("channel:ch-wb\0src")).toBe(true);

    mockedTree.mockClear();
    await store.refreshDir("main", "src");
    await store.refreshDir("main", "src");
    expect(mockedTree).toHaveBeenCalledTimes(2);
    expect(mockedTree).toHaveBeenLastCalledWith(
      "room-1",
      expect.objectContaining({ rootId: "main", path: "src" }),
    );
  });

  it("differentiates non-zero commit-diff parentIndex and opens commit-file and commit-compare-diff tabs", async () => {
    expect(makeCommitDiffTabKey("main", "aaaa1111", "src/app.ts")).toBe(
      makeCommitDiffTabKey("main", "aaaa1111", "src/app.ts", 0),
    );
    expect(makeCommitDiffTabKey("main", "aaaa1111", "src/app.ts", 1)).not.toBe(
      makeCommitDiffTabKey("main", "aaaa1111", "src/app.ts", 0),
    );
    expect(makeCommitFileTabKey("main", "aaaa1111", "./src/app.ts")).toBe(
      makeCommitFileTabKey("main", "aaaa1111", "src/app.ts"),
    );
    expect(makeCommitCompareDiffTabKey("main", "aaaa1111", "WORKING", "src/app.ts")).not.toBe(
      makeCommitCompareDiffTabKey("main", "aaaa1111", "bbbb2222", "src/app.ts"),
    );

    const store = createStore({ roomId: "room-1", autoLoad: false });
    await store.loadRoots(true);

    // Merge commit parentIndex=0 vs parentIndex=1 open separate tabs
    const p0Tab = store.openCommitDiff("main", "merge11112222", "src/app.ts", {
      shortSha: "merge111",
      parentIndex: 0,
    });
    const p1Tab = store.openCommitDiff("main", "merge11112222", "src/app.ts", {
      shortSha: "merge111",
      parentIndex: 1,
    });
    await vi.waitFor(() => {
      expect(p0Tab.commitDiffData).not.toBeNull();
      expect(p1Tab.commitDiffData).not.toBeNull();
    });
    expect(p0Tab.key).not.toBe(p1Tab.key);
    expect(p0Tab.commitParentIndex).toBe(0);
    expect(p1Tab.commitParentIndex).toBe(1);
    expect(mockedCommitDiff.mock.calls[0]?.[1]?.parentIndex).toBeUndefined();
    expect(mockedCommitDiff.mock.calls[1]?.[1]).toEqual(
      expect.objectContaining({ sha: "merge11112222", path: "src/app.ts", parentIndex: 1 }),
    );

    // Commit file snapshot tab
    const fileTab = store.openCommitFile("main", "aaaa11112222", "./src/app.ts", {
      shortSha: "aaaa1111",
    });
    await vi.waitFor(() => expect(fileTab.commitFileData).not.toBeNull());
    expect(fileTab.viewKind).toBe("commit-file");
    expect(fileTab.commitShortSha).toBe("aaaa1111");
    expect(fileTab.commitFileData?.content).toBe("// snapshot @ aaaa11112222\n");
    expect(mockedCommitFile).toHaveBeenCalledTimes(1);

    // Re-opening activates without refetching; refreshTab forces reload
    const sameFileTab = store.openCommitFile("main", "aaaa11112222", "src/app.ts");
    expect(sameFileTab).toBe(fileTab);
    expect(mockedCommitFile).toHaveBeenCalledTimes(1);
    await store.refreshTab(fileTab.key);
    expect(mockedCommitFile).toHaveBeenCalledTimes(2);

    // Commit-to-commit and commit-to-WORKING compare diff tabs
    const compareTab = store.openCommitCompareDiff(
      "main",
      "base11112222",
      "head33334444",
      "src/app.ts",
      {
        baseShortSha: "base1111",
        headShortSha: "head3333",
        oldPath: "src/old.ts",
      },
    );
    const workingCompareTab = store.openCommitCompareDiff(
      "main",
      "base11112222",
      null,
      "src/app.ts",
      { headIsWorking: true },
    );
    await vi.waitFor(() => {
      expect(compareTab.compareDiffData).not.toBeNull();
      expect(workingCompareTab.compareDiffData).not.toBeNull();
    });

    expect(compareTab.viewKind).toBe("commit-compare-diff");
    expect(compareTab.compareHeadIsWorking).toBe(false);
    expect(compareTab.compareHeadSha).toBe("head33334444");
    expect(compareTab.compareBaseShortSha).toBe("base1111");
    expect(compareTab.compareHeadShortSha).toBe("head3333");
    expect(workingCompareTab.key).not.toBe(compareTab.key);
    expect(workingCompareTab.compareHeadIsWorking).toBe(true);
    expect(workingCompareTab.compareHeadSha).toBeNull();
    expect(workingCompareTab.compareHeadShortSha).toBe("WORKING");
    expect(mockedCompareDiff).toHaveBeenCalledWith(
      "room-1",
      expect.objectContaining({
        rootId: "main",
        base: "base11112222",
        head: "head33334444",
        path: "src/app.ts",
        oldPath: "src/old.ts",
      }),
    );
    expect(mockedCompareDiff).toHaveBeenCalledWith(
      "room-1",
      expect.objectContaining({
        rootId: "main",
        base: "base11112222",
        head: "WORKING",
        path: "src/app.ts",
      }),
    );

    // Re-opening compare tab hits cache without refetching
    mockedCompareDiff.mockClear();
    expect(store.openCommitCompareDiff("main", "base11112222", "head33334444", "src/app.ts")).toBe(
      compareTab,
    );
    expect(mockedCompareDiff).not.toHaveBeenCalled();

    // Closing an in-flight commit-file tab aborts its request
    let fileAbortSignal: AbortSignal | undefined;
    mockedCommitFile.mockImplementationOnce((_roomId, opts) => {
      fileAbortSignal = opts.signal;
      return new Promise(() => {});
    });
    const pendingSnapshot = store.openCommitFile("main", "cccc5555", "src/pending.ts");
    store.closeTab(pendingSnapshot.key);
    expect(fileAbortSignal?.aborted).toBe(true);
  });

  it("opens Git Graph for a file path with monotonic navigation requests and resets on room change", async () => {
    const roomId = ref("room-1");
    const store = createStore({ roomId, autoLoad: false });
    await store.loadRoots(true);

    const graphTab = store.openGitGraphForPath("channel:ch-wb", "./src/app.ts/");
    expect(graphTab.key).toBe(GIT_GRAPH_TAB_KEY);
    expect(store.activeTabKey.value).toBe(GIT_GRAPH_TAB_KEY);
    expect(store.gitGraphNavigationRequest.value).toEqual({
      seq: 1,
      rootId: "channel:ch-wb",
      path: "src/app.ts",
    });

    // Clearing with stale seq does not wipe a newer navigation request
    store.openGitGraphForPath("main", "README.md");
    expect(store.gitGraphNavigationRequest.value).toEqual({
      seq: 2,
      rootId: "main",
      path: "README.md",
    });
    store.clearGitGraphNavigationRequest(1);
    expect(store.gitGraphNavigationRequest.value?.seq).toBe(2);
    store.clearGitGraphNavigationRequest(2);
    expect(store.gitGraphNavigationRequest.value).toBeNull();

    // Room switch resets pending navigation request
    store.openGitGraphForPath("main", "docs/plan.md");
    expect(store.gitGraphNavigationRequest.value).not.toBeNull();
    roomId.value = "room-2";
    await Promise.resolve();
    expect(store.gitGraphNavigationRequest.value).toBeNull();
  });

  it("opens, deduplicates, refreshes, and aborts stash-diff tabs cleanly", async () => {
    const roomId = ref("room-1");
    const store = createStore({
      roomId,
      autoLoad: false,
      searchDebounceMs: 0,
    });
    await store.loadRoots(true);

    const expectedKey = makeStashDiffTabKey("main", 0, "src/app.ts");
    expect(expectedKey).toBe("main\0stash@0\0src/app.ts\0stash-diff");

    const tab = store.openStashDiff("main", 0, "./src/app.ts", {
      oldPath: "src/legacy.ts",
      selector: "stash@{0}",
    });
    expect(tab.key).toBe(expectedKey);
    expect(tab.viewKind).toBe("stash-diff");
    expect(tab.stashIndex).toBe(0);
    expect(tab.stashSelector).toBe("stash@{0}");
    expect(tab.oldPath).toBe("src/legacy.ts");
    expect(store.activeTabKey.value).toBe(expectedKey);

    await vi.waitFor(() => {
      expect(tab.loading).toBe(false);
    });
    expect(mockedStashDiff).toHaveBeenCalledWith(
      "room-1",
      expect.objectContaining({
        rootId: "main",
        index: 0,
        path: "src/app.ts",
        oldPath: "src/legacy.ts",
      }),
    );
    expect(tab.stashDiffData?.selector).toBe("stash@{0}");
    expect(tab.stashDiffData?.modifiedContent).toBe("const stashed = 2;\n");

    // Re-opening same stash diff tab focuses without triggering a redundant request
    mockedStashDiff.mockClear();
    const again = store.openStashDiff("main", 0, "src/app.ts");
    expect(again).toBe(tab);
    expect(mockedStashDiff).not.toHaveBeenCalled();

    // refreshTab forces reload of stash-diff
    await store.refreshTab(expectedKey);
    expect(mockedStashDiff).toHaveBeenCalledTimes(1);

    // Closing an in-flight stash-diff tab aborts its AbortController
    let aborted = false;
    mockedStashDiff.mockImplementationOnce(
      (_roomId, opts) =>
        new Promise((_resolve, reject) => {
          opts.signal?.addEventListener("abort", () => {
            aborted = true;
            reject(new DOMException("Aborted", "AbortError"));
          });
        }),
    );
    const secondTab = store.openStashDiff("channel:ch-wb", 2, "README.md");
    store.closeTab(secondTab.key);
    expect(aborted).toBe(true);
    expect(store.tabs.value.some((t) => t.key === secondTab.key)).toBe(false);

    // Switching rooms clears stash-diff tabs
    roomId.value = "room-2";
    await Promise.resolve();
    expect(store.tabs.value).toEqual([]);
  });
});
