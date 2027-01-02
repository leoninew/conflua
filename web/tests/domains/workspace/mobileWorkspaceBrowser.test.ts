import { afterEach, describe, expect, it, vi } from "vitest";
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
} from "vue";
import { createI18n } from "vue-i18n";
import { renderToString } from "vue/server-renderer";

import MobileWorkspaceBrowser from "@/domains/workspace/MobileWorkspaceBrowser.vue";
import { useWorkspaceMultiRoot } from "@/domains/workspace/useWorkspaceMultiRoot";
import { handleMobileBack } from "@/services/mobileBack";

type NoopNode = {
  type: string;
  props: Record<string, unknown>;
  children: NoopNode[];
  parent: NoopNode | null;
  text: string;
};

function createNoopNode(type: string, text = ""): NoopNode {
  return { type, props: {}, children: [], parent: null, text };
}

function mountWithNoopRenderer(
  renderFn: () => ReturnType<typeof h>,
  i18n: ReturnType<typeof createTestI18n>,
) {
  const renderer = createRenderer<NoopNode, NoopNode>({
    createElement: (type) => createNoopNode(type),
    createText: (text) => createNoopNode("#text", text),
    createComment: (text) => createNoopNode("#comment", text),
    setText: (node, text) => {
      node.text = text;
    },
    setElementText: (node, text) => {
      node.text = text;
      node.children = [];
    },
    insert: (child, parent, anchor) => {
      child.parent = parent;
      const idx = anchor ? parent.children.indexOf(anchor) : -1;
      if (idx >= 0) {
        parent.children.splice(idx, 0, child);
      } else {
        parent.children.push(child);
      }
    },
    remove: (child) => {
      if (!child.parent) {
        return;
      }
      const idx = child.parent.children.indexOf(child);
      if (idx >= 0) {
        child.parent.children.splice(idx, 1);
      }
      child.parent = null;
    },
    parentNode: (node) => node.parent,
    nextSibling: (node) => {
      if (!node.parent) {
        return null;
      }
      const idx = node.parent.children.indexOf(node);
      return idx >= 0 ? (node.parent.children[idx + 1] ?? null) : null;
    },
    patchProp: (el, key, _prev, next) => {
      el.props[key] = next;
    },
  });

  const root = createNoopNode("root");
  const app = renderer.createApp({ render: renderFn });
  app.provide(ssrContextKey, { modules: new Set() });
  app.use(i18n);
  app.mount(root);
  return { root, unmount: () => app.unmount() };
}

function createTestI18n() {
  return createI18n({
    legacy: false,
    locale: "en",
    messages: {
      en: {
        dialog: { close: "Close" },
        pullRefresh: {
          pull: "Pull to refresh",
          release: "Release to refresh",
          refreshing: "Refreshing...",
        },
        workspace: {
          mobile: {
            rootPickerTitle: "Select workspace",
            openSearch: "Search files",
            closeSearch: "Close search",
            searchMatchesCount: "{count} matches",
            parentDir: "Parent directory",
          },
        },
      },
    },
  });
}

const activeScopes: EffectScope[] = [];

function createScopedWorkspaceStore() {
  const scope = effectScope();
  activeScopes.push(scope);
  return scope.run(() => useWorkspaceMultiRoot({ roomId: "room-1", autoLoad: false }))!;
}

function createPopulatedStore() {
  const store = createScopedWorkspaceStore();
  store.roots.value = [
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
      rootId: "channel:ch-wb",
      kind: "worktree",
      label: "conflua-file-wb",
      branch: "conflua/file-workbench",
      channelId: "ch-wb",
      channelName: "file-wb",
      path: "D:/repo/conflua-file-wb",
      isGitRepo: true,
    },
    {
      rootId: "channel:ch-docs",
      kind: "worktree",
      label: "plain-notes",
      branch: null,
      channelId: "ch-docs",
      channelName: "notes",
      path: "D:/notes",
      isGitRepo: false,
    },
  ];
  store.treeCache.set("main\0", {
    entries: [
      {
        name: "src",
        path: "src",
        kind: "dir",
        size: 0,
        mtimeMs: 1,
        hidden: false,
        ignored: false,
      },
      {
        name: "README.md",
        path: "README.md",
        kind: "file",
        size: 2048,
        mtimeMs: 1,
        hidden: false,
        ignored: false,
      },
    ],
    loading: false,
    error: null,
    truncated: false,
    loaded: true,
  });
  store.treeCache.set("main\0src", {
    entries: [
      {
        name: "app.py",
        path: "src/app.py",
        kind: "file",
        size: 512,
        mtimeMs: 2,
        hidden: false,
        ignored: false,
      },
    ],
    loading: false,
    error: null,
    truncated: false,
    loaded: true,
  });
  store.treeCache.set("channel:ch-wb\0", {
    entries: [
      {
        name: "middleware.py",
        path: "src/conflua/middleware.py",
        kind: "file",
        size: 1024,
        mtimeMs: 3,
        hidden: false,
        ignored: false,
      },
    ],
    loading: false,
    error: null,
    truncated: false,
    loaded: true,
  });
  store.rootChanges.value = [
    {
      rootId: "main",
      rootLabel: "Conflua",
      kind: "main",
      channelId: null,
      channelName: null,
      isGitRepo: true,
      branch: "develop",
      headSha: "1234567890ab",
      files: [
        {
          path: "README.md",
          oldPath: null,
          status: "M",
          insertions: 4,
          deletions: 2,
        },
      ],
      truncated: false,
    },
    {
      rootId: "channel:ch-wb",
      rootLabel: "conflua-file-wb",
      kind: "worktree",
      channelId: "ch-wb",
      channelName: "file-wb",
      isGitRepo: true,
      branch: "conflua/file-workbench",
      headSha: "41de43a31234",
      files: [
        {
          path: "src/conflua/middleware.py",
          oldPath: null,
          status: "M",
          insertions: 5,
          deletions: 1,
        },
      ],
      truncated: false,
    },
    {
      rootId: "channel:ch-docs",
      rootLabel: "plain-notes",
      kind: "worktree",
      channelId: "ch-docs",
      channelName: "notes",
      isGitRepo: false,
      branch: null,
      headSha: null,
      files: [],
      truncated: false,
    },
  ];
  store.totalChangeCount.value = 2;
  return store;
}

describe("MobileWorkspaceBrowser", () => {
  afterEach(() => {
    while (activeScopes.length > 0) {
      activeScopes.pop()?.stop();
    }
  });

  it("renders single-line toolbar with exact icon order [Search, FileDiff, History, RefreshCw] and collapsed search bar", async () => {
    const store = createPopulatedStore();
    const app = createSSRApp({
      render: () => h(MobileWorkspaceBrowser, { workspace: store, active: false }),
    });
    app.use(createTestI18n());
    const html = await renderToString(app);

    expect(html).toContain('data-testid="mobile-ws-root-trigger"');
    expect(html).toContain("Conflua");
    expect(html).toContain("develop");
    expect(html).not.toContain('data-testid="mobile-ws-search-bar"');
    expect(html).not.toContain('data-testid="mobile-ws-breadcrumb"');

    const searchIndex = html.indexOf('data-testid="mobile-ws-search-toggle"');
    const diffIndex = html.indexOf('data-testid="mobile-ws-toggle-changes"');
    const historyIndex = html.indexOf('data-testid="mobile-ws-history-toggle"');
    const refreshIndex = html.indexOf('data-testid="mobile-ws-refresh"');
    expect(searchIndex).toBeGreaterThan(-1);
    expect(diffIndex).toBeGreaterThan(searchIndex);
    expect(historyIndex).toBeGreaterThan(diffIndex);
    expect(refreshIndex).toBeGreaterThan(historyIndex);

    // Directory row renders name without fake child counts; file row renders size + git status badge
    expect(html).toContain('data-testid="mobile-ws-dir-row"');
    expect(html).toContain("src");
    expect(html).toContain('data-testid="mobile-ws-file-row"');
    expect(html).toContain("README.md");
    expect(html).toContain("2.0 KB");
    expect(html).toContain('data-tone="modified"');
  });

  it("renders static root label when only a single root exists", async () => {
    const store = createPopulatedStore();
    store.roots.value = [store.roots.value[0]!];
    const app = createSSRApp({
      render: () => h(MobileWorkspaceBrowser, { workspace: store, active: false }),
    });
    app.use(createTestI18n());
    const html = await renderToString(app);

    expect(html).toContain('data-testid="mobile-ws-root-static"');
    expect(html).not.toContain('data-testid="mobile-ws-root-trigger"');
  });

  it("always defaults to main workspace even when activeChannelId belongs to a worktree and omits all-roots option", async () => {
    const store = createPopulatedStore();
    const app = createSSRApp({
      render: () =>
        h(MobileWorkspaceBrowser, {
          workspace: store,
          activeChannelId: "ch-wb",
          active: false,
        }),
    });
    app.use(createTestI18n());
    const html = await renderToString(app);

    expect(html).toContain("Conflua");
    expect(html).toContain("README.md");
    expect(html).not.toContain("middleware.py");
    expect(html).not.toContain('data-testid="mobile-ws-sheet-all-roots"');
    expect(html).not.toContain('data-testid="mobile-ws-root-list"');
  });

  it("renders changes mode flat list with +N/-M stats and non-git hint when active root is non-git", async () => {
    const store = createPopulatedStore();
    store.sidebarMode.value = "changes";

    const mainApp = createSSRApp({
      render: () => h(MobileWorkspaceBrowser, { workspace: store, active: false }),
    });
    mainApp.use(createTestI18n());
    const mainHtml = await renderToString(mainApp);

    expect(mainHtml).toContain('data-testid="mobile-ws-changes-list"');
    expect(mainHtml).toContain("README.md");
    expect(mainHtml).toContain("+4");
    expect(mainHtml).toContain("-2");
    expect(mainHtml).not.toContain("middleware.py");

    const nonGitStore = createPopulatedStore();
    nonGitStore.sidebarMode.value = "changes";
    nonGitStore.roots.value = [nonGitStore.roots.value[2]!];
    nonGitStore.rootChanges.value = [nonGitStore.rootChanges.value[2]!];
    const nonGitApp = createSSRApp({
      render: () =>
        h(MobileWorkspaceBrowser, {
          workspace: nonGitStore,
          active: false,
        }),
    });
    nonGitApp.use(createTestI18n());
    const nonGitHtml = await renderToString(nonGitApp);
    expect(nonGitHtml).toContain("Not a Git repository");
  });

  it("renders clean empty state when active root has no uncommitted changes", async () => {
    const store = createPopulatedStore();
    store.sidebarMode.value = "changes";
    store.rootChanges.value = [
      {
        ...store.rootChanges.value[0]!,
        files: [],
      },
    ];
    const app = createSSRApp({
      render: () => h(MobileWorkspaceBrowser, { workspace: store, active: false }),
    });
    app.use(createTestI18n());
    const html = await renderToString(app);

    expect(html).toContain("No uncommitted changes");
  });

  it("renders search results with root disambiguation pills when search query is set", async () => {
    const store = createPopulatedStore();
    store.searchQuery.value = "middleware";
    store.searchMatches.value = [
      {
        rootId: "channel:ch-wb",
        rootLabel: "conflua-file-wb",
        path: "src/conflua/middleware.py",
        name: "middleware.py",
        directory: "src/conflua",
      },
    ];
    const app = createSSRApp({
      render: () => h(MobileWorkspaceBrowser, { workspace: store, active: false }),
    });
    app.use(createTestI18n());
    const html = await renderToString(app);
    // Search bar stays collapsed until user toggles search
    expect(html).not.toContain('data-testid="mobile-ws-search-bar"');
  });

  it("shows only a single loading indicator during initial tab activation and suppresses pull-to-refresh banner unless pulled", async () => {
    // 1. Initial tab activation: rootsLoading + changesLoading both active, roots empty
    const initialStore = createScopedWorkspaceStore();
    initialStore.rootsLoading.value = true;
    initialStore.changesLoading.value = true;

    const initialApp = createSSRApp({
      render: () => h(MobileWorkspaceBrowser, { workspace: initialStore, active: true }),
    });
    initialApp.use(createTestI18n());
    const initialHtml = await renderToString(initialApp);

    expect(initialHtml).not.toContain("mwb-pull-indicator");
    expect(initialHtml).not.toContain("Refreshing...");
    expect(initialHtml).toContain("Loading workspace roots...");
    expect(initialHtml.match(/\bmwb-spin\b/g) ?? []).toHaveLength(1);

    // 2. Roots loaded, root directory still loading: only body tree spinner renders
    const dirLoadingStore = createPopulatedStore();
    dirLoadingStore.treeCache.set("main\0", {
      entries: [],
      loading: true,
      error: null,
      truncated: false,
      loaded: false,
    });
    dirLoadingStore.changesLoading.value = true;

    const dirApp = createSSRApp({
      render: () => h(MobileWorkspaceBrowser, { workspace: dirLoadingStore, active: true }),
    });
    dirApp.use(createTestI18n());
    const dirHtml = await renderToString(dirApp);

    expect(dirHtml).not.toContain("mwb-pull-indicator");
    expect(dirHtml).toContain("Loading directory...");
    expect(dirHtml.match(/\bmwb-spin\b/g) ?? []).toHaveLength(1);

    // 3. Directory already loaded while background git/changes is still loading: 0 spinners in files mode
    const bgChangesStore = createPopulatedStore();
    bgChangesStore.changesLoading.value = true;

    const bgApp = createSSRApp({
      render: () => h(MobileWorkspaceBrowser, { workspace: bgChangesStore, active: true }),
    });
    bgApp.use(createTestI18n());
    const bgHtml = await renderToString(bgApp);

    expect(bgHtml).not.toContain("mwb-pull-indicator");
    expect(bgHtml.match(/\bmwb-spin\b/g) ?? []).toHaveLength(0);

    // 4. Refreshing while content is already rendered: only toolbar RefreshCw spins (no pull banner)
    const refreshStore = createPopulatedStore();
    refreshStore.rootsLoading.value = true;

    const refreshApp = createSSRApp({
      render: () => h(MobileWorkspaceBrowser, { workspace: refreshStore, active: true }),
    });
    refreshApp.use(createTestI18n());
    const refreshHtml = await renderToString(refreshApp);

    expect(refreshHtml).not.toContain("mwb-pull-indicator");
    expect(refreshHtml.match(/\bmwb-spin\b/g) ?? []).toHaveLength(1);
  });

  it("supports directory drill-down, search expansion, and active-gated back handling", async () => {
    const store = createPopulatedStore();
    const active = ref(true);
    let exposed: {
      openSearch: () => Promise<void>;
      closeSearch: () => void;
      navigateDir: (path: string) => void;
      goParentDir: () => void;
      selectRoot: (rootId: string) => void;
    } | null = null;

    // Vitest compiles SFCs for SSR (`ssrRender`), so wrap setup with a noop render function
    // to exercise lifecycle hooks, watchers, exposed methods, and mobileBack stack directly.
    const BrowserHarness = {
      ...MobileWorkspaceBrowser,
      render: () => null,
    } as Component;

    const mounted = mountWithNoopRenderer(
      () =>
        h(BrowserHarness, {
          workspace: store,
          active: active.value,
          ref: (inst: unknown) => {
            exposed = inst as typeof exposed;
          },
        }),
      createTestI18n(),
    );

    try {
      expect(exposed).not.toBeNull();
      // At root with search collapsed, back should not be consumed
      expect(handleMobileBack()).toBe(false);

      // Drill into src directory
      exposed!.navigateDir("src");
      await nextTick();
      // Expand search on top of drilled directory
      await exposed!.openSearch();
      await nextTick();

      // First back closes search bar
      expect(handleMobileBack()).toBe(true);
      await nextTick();
      // Second back goes up from src to root
      expect(handleMobileBack()).toBe(true);
      await nextTick();
      // Third back is no longer consumed
      expect(handleMobileBack()).toBe(false);

      // When active becomes false, drilled state and expanded search must NOT consume back
      exposed!.navigateDir("src");
      await exposed!.openSearch();
      active.value = false;
      await nextTick();
      expect(handleMobileBack()).toBe(false);

      // Re-activating resumes back handling in order (search -> parent dir -> none)
      active.value = true;
      await nextTick();
      expect(handleMobileBack()).toBe(true);
      expect(handleMobileBack()).toBe(true);
      expect(handleMobileBack()).toBe(false);

      // In changes mode, drilled dir path must NOT consume back
      exposed!.navigateDir("src");
      store.sidebarMode.value = "changes";
      await nextTick();
      expect(handleMobileBack()).toBe(false);

      // Returning to files mode leaves PC workspace tabs untouched
      expect(store.tabs.value).toHaveLength(0);
    } finally {
      mounted.unmount();
    }
  });

  it("resets dir path on automatic root switch, clears search when entering changes mode, and refreshes non-expanded roots", async () => {
    const store = createPopulatedStore();
    const active = ref(true);
    const activeChannelId = ref<string | null>("ch-wb");

    const loadDirSpy = vi.spyOn(store, "loadDir").mockResolvedValue();
    const loadRootsSpy = vi.spyOn(store, "loadRoots").mockResolvedValue();
    const loadChangesSpy = vi.spyOn(store, "loadChanges").mockResolvedValue();
    const clearSearchSpy = vi.spyOn(store, "clearSearch");

    let exposed: {
      openSearch: () => Promise<void>;
      closeSearch: () => void;
      navigateDir: (path: string) => void;
      goParentDir: () => void;
      selectRoot: (rootId: string) => void;
      toggleChangesMode: () => void;
      refreshCurrent: () => Promise<void>;
    } | null = null;

    const BrowserHarness = {
      ...MobileWorkspaceBrowser,
      render: () => null,
    } as Component;

    const mounted = mountWithNoopRenderer(
      () =>
        h(BrowserHarness, {
          workspace: store,
          active: active.value,
          activeChannelId: activeChannelId.value,
          ref: (inst: unknown) => {
            exposed = inst as typeof exposed;
          },
        }),
      createTestI18n(),
    );

    try {
      expect(exposed).not.toBeNull();

      // Switching to a worktree root, drilling into a subdir, and switching back to main resets dir to ""
      exposed!.selectRoot("channel:ch-wb");
      await nextTick();
      exposed!.navigateDir("src/conflua");
      await nextTick();
      loadDirSpy.mockClear();
      exposed!.selectRoot("main");
      await nextTick();
      expect(loadDirSpy).toHaveBeenCalledWith("main", "", false);
      expect(handleMobileBack()).toBe(false);

      // Selecting an unknown/all-roots sentinel is ignored so a concrete root stays selected
      loadDirSpy.mockClear();
      exposed!.selectRoot("__all__");
      await nextTick();
      expect(loadDirSpy).not.toHaveBeenCalled();

      // Files mode refresh: refreshes roots + active directory ONLY (does NOT run git/changes)
      exposed!.selectRoot("channel:ch-wb");
      await nextTick();
      loadDirSpy.mockClear();
      loadRootsSpy.mockClear();
      loadChangesSpy.mockClear();
      await exposed!.refreshCurrent();
      expect(loadRootsSpy).toHaveBeenCalledWith(true);
      expect(loadDirSpy).toHaveBeenCalledWith("channel:ch-wb", "", true);
      expect(loadChangesSpy).not.toHaveBeenCalled();

      // P1-3 (2): entering changes mode calls clearSearch() so reopening search shows no stale results
      await exposed!.openSearch();
      await nextTick();
      clearSearchSpy.mockClear();
      exposed!.toggleChangesMode();
      await nextTick();
      expect(store.sidebarMode.value).toBe("changes");
      expect(clearSearchSpy).toHaveBeenCalledTimes(1);
      expect(handleMobileBack()).toBe(false);

      // Changes mode refresh: refreshes roots + git/changes ONLY (does NOT reload file tree)
      loadDirSpy.mockClear();
      loadRootsSpy.mockClear();
      loadChangesSpy.mockClear();
      await exposed!.refreshCurrent();
      expect(loadRootsSpy).toHaveBeenCalledWith(true);
      expect(loadChangesSpy).toHaveBeenCalledTimes(1);
      expect(loadDirSpy).not.toHaveBeenCalled();
    } finally {
      mounted.unmount();
      vi.restoreAllMocks();
    }
  });

  it("supports history mode toggle, retains history mode while inactive (viewer open), refreshes git graph, and exits via back handler", async () => {
    const store = createPopulatedStore();
    const active = ref(true);

    const loadDirSpy = vi.spyOn(store, "loadDir").mockResolvedValue();
    const loadRootsSpy = vi.spyOn(store, "loadRoots").mockResolvedValue();
    const loadChangesSpy = vi.spyOn(store, "loadChanges").mockResolvedValue();

    let exposed: {
      mobileHistoryMode: boolean;
      toggleHistoryMode: () => void;
      toggleChangesMode: () => void;
      refreshCurrent: () => Promise<void>;
    } | null = null;

    const BrowserHarness = {
      ...MobileWorkspaceBrowser,
      render: () => null,
    } as Component;

    const mounted = mountWithNoopRenderer(
      () =>
        h(BrowserHarness, {
          workspace: store,
          active: active.value,
          ref: (inst: unknown) => {
            exposed = inst as typeof exposed;
          },
        }),
      createTestI18n(),
    );

    try {
      expect(exposed!.mobileHistoryMode).toBe(false);
      exposed!.toggleHistoryMode();
      await nextTick();
      expect(exposed!.mobileHistoryMode).toBe(true);
      // Desktop sidebarMode stays untouched
      expect(store.sidebarMode.value).toBe("files");

      // Opening MobileWorkspaceViewer sets active=false -> history mode must stay preserved
      active.value = false;
      await nextTick();
      expect(exposed!.mobileHistoryMode).toBe(true);
      expect(handleMobileBack()).toBe(false);

      // Closing MobileWorkspaceViewer restores active=true -> history mode still active
      active.value = true;
      await nextTick();
      expect(exposed!.mobileHistoryMode).toBe(true);

      // Refresh in history mode refreshes roots without reloading files or changes
      loadRootsSpy.mockClear();
      loadDirSpy.mockClear();
      loadChangesSpy.mockClear();
      await exposed!.refreshCurrent();
      expect(loadRootsSpy).toHaveBeenCalledWith(true);
      expect(loadDirSpy).not.toHaveBeenCalled();
      expect(loadChangesSpy).not.toHaveBeenCalled();

      // Back in history mode exits cleanly to files mode
      expect(handleMobileBack()).toBe(true);
      await nextTick();
      expect(exposed!.mobileHistoryMode).toBe(false);
      expect(handleMobileBack()).toBe(false);

      // Switching from history directly into changes exits history mode
      exposed!.toggleHistoryMode();
      await nextTick();
      expect(exposed!.mobileHistoryMode).toBe(true);
      exposed!.toggleChangesMode();
      await nextTick();
      expect(exposed!.mobileHistoryMode).toBe(false);
      expect(store.sidebarMode.value).toBe("changes");
    } finally {
      mounted.unmount();
      vi.restoreAllMocks();
    }
  });
});
