import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { effectScope, ref, type EffectScope } from "vue";

vi.mock("@/services/workspaceFilesApi", () => ({
  fetchWorkspaceRoots: vi.fn(),
  fetchWorkspaceTree: vi.fn(),
  searchWorkspaceFiles: vi.fn(),
  fetchWorkspaceFile: vi.fn(),
  fetchWorkspaceGitChanges: vi.fn(),
  fetchWorkspaceGitDiff: vi.fn(),
  fetchWorkspaceGitCommitDiff: vi.fn(),
}));

import {
  fetchWorkspaceFile,
  fetchWorkspaceGitChanges,
  fetchWorkspaceGitCommitDiff,
  fetchWorkspaceGitDiff,
  fetchWorkspaceRoots,
  fetchWorkspaceTree,
  searchWorkspaceFiles,
} from "@/services/workspaceFilesApi";
import { useWorkspaceMultiRoot } from "@/domains/workspace/useWorkspaceMultiRoot";

const mockedRoots = vi.mocked(fetchWorkspaceRoots);
const mockedTree = vi.mocked(fetchWorkspaceTree);
const mockedSearch = vi.mocked(searchWorkspaceFiles);
const mockedFile = vi.mocked(fetchWorkspaceFile);
const mockedChanges = vi.mocked(fetchWorkspaceGitChanges);
const mockedDiff = vi.mocked(fetchWorkspaceGitDiff);
const mockedCommitDiff = vi.mocked(fetchWorkspaceGitCommitDiff);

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
});
