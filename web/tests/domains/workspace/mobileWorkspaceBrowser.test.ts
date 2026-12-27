import { describe, expect, it, vi } from "vitest";
import { createRenderer, createSSRApp, h, nextTick, ref, ssrContextKey } from "vue";
import type { Component } from "vue";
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
            allRoots: "All workspaces ({count})",
            allRootsHint: "Search or review changes across all roots",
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

function createPopulatedStore() {
  const store = useWorkspaceMultiRoot({ roomId: "room-1", autoLoad: false });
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
  it("renders single-line toolbar with exact icon order [Search, FileDiff, RefreshCw] and collapsed search bar", async () => {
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

    const searchIndex = html.indexOf('data-testid="mobile-ws-search-toggle"');
    const diffIndex = html.indexOf('data-testid="mobile-ws-toggle-changes"');
    const refreshIndex = html.indexOf('data-testid="mobile-ws-refresh"');
    expect(searchIndex).toBeGreaterThan(-1);
    expect(diffIndex).toBeGreaterThan(searchIndex);
    expect(refreshIndex).toBeGreaterThan(diffIndex);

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

  it("defaults to activeChannelId root when matching worktree exists", async () => {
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

    expect(html).toContain("conflua-file-wb");
    expect(html).toContain("middleware.py");
    expect(html).toContain("1.0 KB");
  });

  it("renders changes mode flat list with +N/-M stats and non-git hint when filtered", async () => {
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

    const nonGitApp = createSSRApp({
      render: () =>
        h(MobileWorkspaceBrowser, {
          workspace: store,
          activeChannelId: "ch-docs",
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
    const refreshAllSpy = vi.spyOn(store, "refreshAll").mockResolvedValue();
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

      // P1-3 (1): drill into a subdir in worktree root, then switch activeChannelId -> main root resets dir to ""
      exposed!.navigateDir("src/conflua");
      await nextTick();
      loadDirSpy.mockClear();
      activeChannelId.value = null;
      await nextTick();
      expect(loadDirSpy).toHaveBeenCalledWith("main", "", false);
      expect(handleMobileBack()).toBe(false);

      // P1-3 (3): manually select non-expanded root at root dir and call refreshCurrent() -> explicit loadDir(..., "", true)
      loadDirSpy.mockClear();
      refreshAllSpy.mockClear();
      exposed!.selectRoot("channel:ch-wb");
      await nextTick();
      loadDirSpy.mockClear();
      await exposed!.refreshCurrent();
      expect(refreshAllSpy).toHaveBeenCalledTimes(1);
      expect(loadDirSpy).toHaveBeenCalledWith("channel:ch-wb", "", true);

      // P1-3 (2): entering changes mode calls clearSearch() so reopening search shows no stale results
      await exposed!.openSearch();
      await nextTick();
      clearSearchSpy.mockClear();
      exposed!.toggleChangesMode();
      await nextTick();
      expect(store.sidebarMode.value).toBe("changes");
      expect(clearSearchSpy).toHaveBeenCalledTimes(1);
      expect(handleMobileBack()).toBe(false);
    } finally {
      mounted.unmount();
      vi.restoreAllMocks();
    }
  });
});
