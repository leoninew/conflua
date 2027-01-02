import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  createRenderer,
  createSSRApp,
  effectScope,
  h,
  nextTick,
  proxyRefs,
  ref,
  ssrContextKey,
  type SetupContext,
} from "vue";
import { renderToString } from "vue/server-renderer";
import { createI18n } from "vue-i18n";

import { ApiClientError } from "@/services/api";
import en from "@/i18n/en";
import zhCN from "@/i18n/zh-CN";
import { WORKSPACE_DEFAULT_MESSAGES, WORKSPACE_I18N_KEYS } from "@/domains/workspace/workspaceI18n";
import { useWorkspaceMultiRoot } from "@/domains/workspace/useWorkspaceMultiRoot";
import { handleMobileBack, useBackHandler } from "@/services/mobileBack";
import type {
  WorkspaceFileResponse,
  WorkspaceGitCommitDiffResponse,
  WorkspaceGitDiffResponse,
} from "@/services/workspaceFilesApi";

const fetchWorkspaceFileMock = vi.hoisted(() => vi.fn());
const fetchWorkspaceGitDiffMock = vi.hoisted(() => vi.fn());
const fetchWorkspaceGitCommitDiffMock = vi.hoisted(() => vi.fn());
const copyTextMock = vi.hoisted(() => vi.fn(async () => undefined));
const diffNextChangeMock = vi.hoisted(() => vi.fn());
const diffPrevChangeMock = vi.hoisted(() => vi.fn());

vi.mock("@/services/workspaceFilesApi", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    fetchWorkspaceFile: fetchWorkspaceFileMock,
    fetchWorkspaceGitDiff: fetchWorkspaceGitDiffMock,
    fetchWorkspaceGitCommitDiff: fetchWorkspaceGitCommitDiffMock,
  };
});

vi.mock("@/utils/clipboard", () => ({
  copyText: copyTextMock,
}));

vi.mock("@/domains/workspace/WorkspaceMonacoEditor.vue", () => ({
  default: (props: { mobile?: boolean; wordWrap?: boolean; line?: number }) =>
    h("div", {
      "data-stub": "monaco",
      "data-mobile": String(Boolean(props.mobile)),
      "data-word-wrap": String(Boolean(props.wordWrap)),
      "data-line": props.line === undefined ? "" : String(props.line),
    }),
}));

vi.mock("@/domains/workspace/WorkspaceDiffView.vue", () => ({
  default: (
    props: { mobile?: boolean; renderSideBySide?: boolean; wordWrap?: boolean },
    { expose }: SetupContext,
  ) => {
    expose({
      nextChange: diffNextChangeMock,
      previousChange: diffPrevChangeMock,
    });
    return h("div", {
      "data-stub": "diff",
      "data-mobile": String(Boolean(props.mobile)),
      "data-side-by-side": String(props.renderSideBySide !== false),
      "data-word-wrap": String(Boolean(props.wordWrap)),
    });
  },
}));

vi.mock("@/domains/workspace/WorkspaceMarkdownView.vue", () => ({
  default: (props: { path?: string; mobile?: boolean }) =>
    h("div", {
      "data-stub": "markdown",
      "data-path": props.path ?? "",
      "data-mobile": String(Boolean(props.mobile)),
    }),
}));

vi.mock("@/components/ImageLightbox.vue", () => ({
  default: (props: { open: boolean }, { emit }: SetupContext) => {
    useBackHandler(
      () => props.open,
      () => emit("close"),
    );
    return props.open ? h("div", { "data-stub": "lightbox" }) : null;
  },
}));

import { TabsRoot } from "reka-ui";
import MobileWorkspaceViewer, {
  type MobileViewerEntry,
} from "@/domains/workspace/MobileWorkspaceViewer.vue";
import RoomConversationHeader from "@/domains/room/RoomConversationHeader.vue";

interface ViewerSetupState {
  stack: MobileViewerEntry[];
  currentEntry: MobileViewerEntry | null;
  loading: boolean;
  error: unknown;
  fileData: WorkspaceFileResponse | null;
  diffData: WorkspaceGitDiffResponse | null;
  commitDiffData: WorkspaceGitCommitDiffResponse | null;
  headerSubtitle: string;
  wordWrap: boolean;
  copied: boolean;
  hunkCurrent: number;
  hunkTotal: number;
  lightboxOpen: boolean;
  lightboxImages: Array<{ src: string; alt: string }>;
  imageNaturalSize: { width: number; height: number } | null;
  activeImageUrl: string;
  canTogglePreviewSource: boolean;
  statusBarRightItems: string[];
  loadCurrentEntry: (force?: boolean) => Promise<void>;
  switchEntryViewKind: (viewKind: "preview" | "source") => void;
  openSourceFromDiff: () => void;
  onMarkdownLinkNavigate: (href: string) => void;
  onPreviewMarkdownImage: (payload: { src: string; alt: string }) => void;
  openImageInLightbox: () => void;
  closeLightbox: () => void;
  onHunkChange: (payload: { current: number; total: number }) => void;
  handleCopyContent: () => Promise<void>;
  handleBack: () => void;
}

interface MockNode {
  tag: string;
  children: MockNode[];
  parent: MockNode | null;
}

function createMockRenderer() {
  return createRenderer<MockNode, MockNode>({
    createElement: (tag) => ({ tag, children: [], parent: null }),
    createText: () => ({ tag: "#text", children: [], parent: null }),
    createComment: () => ({ tag: "#comment", children: [], parent: null }),
    setText: () => {},
    setElementText: () => {},
    patchProp: () => {},
    insert: (child, parent) => {
      child.parent = parent;
      parent.children.push(child);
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
    nextSibling: () => null,
  });
}

async function flushAsync(): Promise<void> {
  await Promise.resolve();
  await nextTick();
  await Promise.resolve();
  await nextTick();
  await Promise.resolve();
  await nextTick();
}

function createWorkspaceStore() {
  const scope = effectScope();
  const store = scope.run(() => useWorkspaceMultiRoot({ roomId: "room-1", autoLoad: false }))!;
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
  ];
  store.rootChanges.value = [
    {
      rootId: "main",
      rootLabel: "Conflua",
      kind: "main",
      channelId: null,
      channelName: null,
      isGitRepo: true,
      branch: "develop",
      headSha: "abcdef1234567890",
      files: [
        {
          path: "src/app.ts",
          oldPath: null,
          status: "M",
          insertions: 7,
          deletions: 2,
        },
      ],
      truncated: false,
    },
  ];
  return { store, dispose: () => scope.stop() };
}

function makeFileResponse(overrides: Partial<WorkspaceFileResponse> = {}): WorkspaceFileResponse {
  return {
    rootId: "main",
    path: "src/app.ts",
    content: "export const hello = 'world';\n",
    size: 128,
    mtimeMs: 1000,
    isBinary: false,
    truncated: false,
    encoding: "utf-8",
    lineEnding: "lf",
    languageHint: "typescript",
    ...overrides,
  };
}

function makeDiffResponse(
  overrides: Partial<WorkspaceGitDiffResponse> = {},
): WorkspaceGitDiffResponse {
  return {
    rootId: "main",
    path: "src/app.ts",
    oldPath: null,
    status: "M",
    languageHint: "typescript",
    originalExists: true,
    modifiedExists: true,
    originalContent: "const a = 1;\n",
    modifiedContent: "const a = 2;\n",
    isBinary: false,
    truncated: false,
    unifiedDiff: "@@ -1 +1 @@\n-const a = 1;\n+const a = 2;\n",
    ...overrides,
  };
}

function makeI18n(locale: "zh-CN" | "en" = "zh-CN") {
  return createI18n({
    legacy: false,
    locale,
    fallbackLocale: "en",
    messages: {
      "zh-CN": zhCN,
      en,
    },
  });
}

function mountViewerState(
  initialEntry: MobileViewerEntry | null,
  locale: "zh-CN" | "en" = "zh-CN",
) {
  const workspaceCtx = createWorkspaceStore();
  const open = ref(true);
  const entry = ref<MobileViewerEntry | null>(initialEntry);
  const closeSpy = vi.fn(() => {
    open.value = false;
  });

  let captured: ViewerSetupState | undefined;
  const originalSetup = (
    MobileWorkspaceViewer as unknown as {
      setup: (props: Record<string, unknown>, ctx: SetupContext) => Record<string, unknown>;
    }
  ).setup;
  const wrappedComponent = {
    props: (MobileWorkspaceViewer as unknown as { props: unknown }).props,
    emits: (MobileWorkspaceViewer as unknown as { emits: unknown }).emits,
    setup(props: Record<string, unknown>, ctx: SetupContext) {
      captured = proxyRefs(originalSetup(props, ctx)) as unknown as ViewerSetupState;
      return () => h("div");
    },
  };

  const renderer = createMockRenderer();
  const container: MockNode = { tag: "root", children: [], parent: null };
  const app = renderer.createApp({
    render: () =>
      h(wrappedComponent, {
        open: open.value,
        workspace: workspaceCtx.store,
        initialEntry: entry.value,
        onClose: closeSpy,
      }),
  });
  app.provide(ssrContextKey, { modules: new Set() });
  app.use(makeI18n(locale));
  app.mount(container);

  if (!captured) {
    throw new Error("Failed to capture MobileWorkspaceViewer setupState");
  }

  return {
    state: captured,
    open,
    entry,
    closeSpy,
    workspace: workspaceCtx.store,
    unmount: () => {
      app.unmount();
      workspaceCtx.dispose();
    },
  };
}

async function renderViewerHtml(
  initialEntry: MobileViewerEntry,
  locale: "zh-CN" | "en" = "zh-CN",
): Promise<string> {
  const workspaceCtx = createWorkspaceStore();
  const app = createSSRApp({
    render: () =>
      h(MobileWorkspaceViewer, {
        open: true,
        workspace: workspaceCtx.store,
        initialEntry,
      }),
  });
  app.use(makeI18n(locale));
  try {
    // Allow immediate watch-triggered fetch to settle before snapshot rendering
    const htmlPromise = renderToString(app);
    return await htmlPromise;
  } finally {
    workspaceCtx.dispose();
  }
}

describe("MobileWorkspaceViewer", () => {
  beforeEach(() => {
    fetchWorkspaceFileMock.mockReset();
    fetchWorkspaceGitDiffMock.mockReset();
    fetchWorkspaceGitCommitDiffMock.mockReset();
    copyTextMock.mockReset();
    diffNextChangeMock.mockReset();
    diffPrevChangeMock.mockReset();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("keeps all workspace.mobile.* keys symmetric across workspaceI18n, zh-CN, and en", () => {
    const mobileKeys = WORKSPACE_I18N_KEYS.filter((k) => k.startsWith("workspace.mobile."));
    expect(mobileKeys.length).toBe(24);
    expect(Object.keys(zhCN.workspace.mobile).length).toBe(mobileKeys.length);
    expect(Object.keys(en.workspace.mobile).length).toBe(mobileKeys.length);

    const extractParams = (template: string) =>
      [...template.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();

    for (const fullKey of mobileKeys) {
      const leaf = fullKey.slice("workspace.mobile.".length) as keyof typeof zhCN.workspace.mobile;
      const fallbackText = WORKSPACE_DEFAULT_MESSAGES[fullKey];
      const zhText = zhCN.workspace.mobile[leaf];
      const enText = en.workspace.mobile[leaf];
      expect(typeof zhText, fullKey).toBe("string");
      expect(typeof enText, fullKey).toBe("string");
      expect(extractParams(zhText), fullKey).toEqual(extractParams(enText));
      expect(extractParams(fallbackText), fullKey).toEqual(extractParams(enText));
    }
  });

  it("renders files tab in RoomConversationHeader only on mobile viewport", async () => {
    const mobileApp = createSSRApp({
      render: () =>
        h(
          TabsRoot,
          { modelValue: "files" },
          {
            default: () =>
              h(RoomConversationHeader, {
                mobile: true,
                activeMainTab: "files",
                searchExpanded: false,
                searchActive: false,
                searchResultsOpen: false,
                searchLoading: false,
                searchResultCount: 0,
                searchHasMore: false,
                searchActiveIndex: -1,
                searchText: "",
                searchDisabled: false,
                drawerOpen: false,
                isArchivedChannel: false,
                taskCreateDisabled: false,
              }),
          },
        ),
    });
    mobileApp.use(makeI18n("zh-CN"));
    const mobileHtml = await renderToString(mobileApp);
    expect(mobileHtml).toContain("文件");

    const desktopApp = createSSRApp({
      render: () =>
        h(
          TabsRoot,
          { modelValue: "chat" },
          {
            default: () =>
              h(RoomConversationHeader, {
                mobile: false,
                activeMainTab: "chat",
                searchExpanded: false,
                searchActive: false,
                searchResultsOpen: false,
                searchLoading: false,
                searchResultCount: 0,
                searchHasMore: false,
                searchActiveIndex: -1,
                searchText: "",
                searchDisabled: false,
                drawerOpen: false,
                isArchivedChannel: false,
                taskCreateDisabled: false,
              }),
          },
        ),
    });
    desktopApp.use(makeI18n("zh-CN"));
    const desktopHtml = await renderToString(desktopApp);
    expect(desktopHtml).not.toContain("文件");
  });

  it("loads source code via fetchWorkspaceFile without mutating workspace.tabs, shows chat banner, toggles word wrap, and copies content", async () => {
    fetchWorkspaceFileMock.mockResolvedValueOnce(makeFileResponse());

    const mounted = mountViewerState({
      rootId: "main",
      path: "./src/app.ts",
      viewKind: "source",
      line: 42,
      column: 3,
      source: "chat",
    });
    await flushAsync();

    expect(fetchWorkspaceFileMock).toHaveBeenCalledTimes(1);
    const [roomId, opts] = fetchWorkspaceFileMock.mock.calls[0];
    expect(roomId).toBe("room-1");
    expect(opts.rootId).toBe("main");
    expect(opts.path).toBe("src/app.ts");
    expect(opts.signal).toBeInstanceOf(AbortSignal);
    expect(mounted.workspace.tabs.value).toEqual([]);
    expect(mounted.state.fileData?.content).toBe("export const hello = 'world';\n");

    // Toggle word wrap (indicated by top-right icon, not duplicated in bottom status bar) and copy content
    expect(mounted.state.wordWrap).toBe(false);
    expect(mounted.state.statusBarRightItems).toEqual(["Ln 42", "只读"]);
    mounted.state.wordWrap = true;
    await nextTick();
    expect(mounted.state.wordWrap).toBe(true);
    expect(mounted.state.statusBarRightItems).toEqual(["Ln 42", "只读"]);

    await mounted.state.handleCopyContent();
    expect(copyTextMock).toHaveBeenCalledWith("export const hello = 'world';\n");
    expect(mounted.state.copied).toBe(true);

    mounted.unmount();

    // Verify SSR HTML for chat direct-entry banner, lightweight syntax-highlighted source view, and fullscreen overlay
    const html = await renderViewerHtml({
      rootId: "main",
      path: "src/app.ts",
      viewKind: "source",
      line: 3,
      source: "chat",
      initialFileData: makeFileResponse({
        content: "/* line 1\nline 2 */\nexport const hello = 'world';\n",
      }),
    });
    expect(html).toContain('data-testid="ws-mobile-viewer"');
    expect(html).toContain('data-testid="ws-mobile-viewer-chat-banner"');
    expect(html).toContain("来自聊天室 · 已定位至第 3 行");
    expect(html).toContain("TypeScript");
    expect(html).toContain('data-testid="ws-mobile-viewer-source"');
    expect(html).toContain('<span class="code-tok-comment">/* line 1</span>');
    expect(html).toContain('<span class="code-tok-comment">line 2 */</span>');
    expect(html).toContain('class="code-tok-keyword"');
    expect(html).toMatch(/class="[^"]*\bis-target-line\b[^"]*" data-line-number="3"/);
    expect(html).not.toContain('data-stub="monaco"');
    expect(html).not.toContain('data-testid="ws-open-external"');
  });

  it("navigates Markdown relative links on an internal stack and pops lightbox before stack and close", async () => {
    fetchWorkspaceFileMock
      .mockResolvedValueOnce(
        makeFileResponse({
          path: "docs/index.md",
          content: "# Home\n[Guide](./guide.md)",
          languageHint: "markdown",
        }),
      )
      .mockResolvedValueOnce(
        makeFileResponse({
          path: "docs/guide.md",
          content: "# Guide",
          languageHint: "markdown",
        }),
      )
      .mockResolvedValueOnce(
        makeFileResponse({
          path: "docs/index.md",
          content: "# Home\n[Guide](./guide.md)",
          languageHint: "markdown",
        }),
      );

    const mounted = mountViewerState({
      rootId: "main",
      path: "docs/index.md",
      viewKind: "preview",
      source: "browser",
    });
    await flushAsync();
    expect(mounted.state.currentEntry?.path).toBe("docs/index.md");
    expect(mounted.state.stack).toHaveLength(1);

    // Push relative markdown link onto stack
    mounted.state.onMarkdownLinkNavigate("./guide.md");
    await flushAsync();
    expect(mounted.state.currentEntry?.path).toBe("docs/guide.md");
    expect(mounted.state.stack).toHaveLength(2);

    // Reject escaping relative path and external links
    mounted.state.onMarkdownLinkNavigate("../../etc/passwd");
    mounted.state.onMarkdownLinkNavigate("https://example.com");
    await flushAsync();
    expect(mounted.state.stack).toHaveLength(2);

    // Open image lightbox from markdown
    mounted.state.onPreviewMarkdownImage({
      src: "/api/room/room-1/workspace/raw?root_id=main&path=docs/pic.png",
      alt: "Diagram",
    });
    await flushAsync();
    expect(mounted.state.lightboxOpen).toBe(true);
    expect(mounted.state.lightboxImages).toEqual([
      {
        src: "/api/room/room-1/workspace/raw?root_id=main&path=docs/pic.png",
        alt: "Diagram",
      },
    ]);

    // Back 1: closes lightbox before popping stack
    mounted.state.handleBack();
    await flushAsync();
    expect(mounted.state.lightboxOpen).toBe(false);
    expect(mounted.state.currentEntry?.path).toBe("docs/guide.md");
    expect(mounted.closeSpy).not.toHaveBeenCalled();

    // Back 2: pops internal link stack back to docs/index.md via hardware back
    expect(handleMobileBack()).toBe(true);
    await flushAsync();
    expect(mounted.state.currentEntry?.path).toBe("docs/index.md");
    expect(mounted.closeSpy).not.toHaveBeenCalled();

    // Toggle preview -> source reuses fetched fileData without redundant request
    mounted.state.switchEntryViewKind("source");
    await flushAsync();
    expect(mounted.state.currentEntry?.viewKind).toBe("source");
    expect(fetchWorkspaceFileMock).toHaveBeenCalledTimes(3);

    // Back 3: emits close since preview↔source replaces top entry in place
    expect(handleMobileBack()).toBe(true);
    expect(mounted.closeSpy).toHaveBeenCalledTimes(1);

    mounted.unmount();
  });

  it("handles inline diff mode, hunk counters, and view-source-file push/disabled guard", async () => {
    fetchWorkspaceGitDiffMock.mockResolvedValueOnce(makeDiffResponse());
    fetchWorkspaceFileMock.mockResolvedValueOnce(makeFileResponse());

    const mounted = mountViewerState({
      rootId: "main",
      path: "src/app.ts",
      viewKind: "diff",
      source: "browser",
    });
    await flushAsync();

    expect(mounted.state.diffData?.modifiedExists).toBe(true);
    mounted.state.onHunkChange({ current: 1, total: 3 });
    expect(mounted.state.hunkCurrent).toBe(1);
    expect(mounted.state.hunkTotal).toBe(3);
    expect(mounted.state.statusBarRightItems).toEqual(["差异 1 / 3", "只读"]);

    // Copy in diff mode uses unifiedDiff
    await mounted.state.handleCopyContent();
    expect(copyTextMock).toHaveBeenCalledWith("@@ -1 +1 @@\n-const a = 1;\n+const a = 2;\n");

    // View source file pushes source entry onto stack
    mounted.state.openSourceFromDiff();
    await flushAsync();
    expect(mounted.state.currentEntry?.viewKind).toBe("source");
    expect(mounted.state.stack).toHaveLength(2);

    // Back pops back to diff
    expect(handleMobileBack()).toBe(true);
    await flushAsync();
    expect(mounted.state.currentEntry?.viewKind).toBe("diff");
    mounted.unmount();

    // Deleted file disables openSourceFromDiff
    fetchWorkspaceGitDiffMock.mockResolvedValueOnce(
      makeDiffResponse({ modifiedExists: false, modifiedContent: "" }),
    );
    const deletedMounted = mountViewerState({
      rootId: "main",
      path: "src/app.ts",
      viewKind: "diff",
    });
    await flushAsync();
    deletedMounted.state.openSourceFromDiff();
    await flushAsync();
    expect(deletedMounted.state.stack).toHaveLength(1);
    expect(deletedMounted.state.currentEntry?.viewKind).toBe("diff");
    deletedMounted.unmount();
  });

  it("supports SVG preview-to-source toggle and image lightbox trigger", async () => {
    fetchWorkspaceFileMock.mockResolvedValueOnce(
      makeFileResponse({ path: "assets/logo.svg", content: "<svg />", languageHint: "xml" }),
    );

    const mounted = mountViewerState({
      rootId: "main",
      path: "assets/logo.svg",
      viewKind: "preview",
    });
    await flushAsync();

    mounted.state.openImageInLightbox();
    expect(mounted.state.lightboxOpen).toBe(true);
    expect(mounted.state.lightboxImages[0]?.src).toContain("/workspace/raw?");

    mounted.state.closeLightbox();
    expect(mounted.state.lightboxOpen).toBe(false);

    mounted.state.switchEntryViewKind("source");
    await flushAsync();
    expect(mounted.state.currentEntry?.viewKind).toBe("source");
    expect(fetchWorkspaceFileMock).toHaveBeenCalledTimes(1);

    mounted.unmount();
  });

  it("aborts in-flight requests when closing the viewer", async () => {
    let capturedSignal: AbortSignal | undefined;
    fetchWorkspaceFileMock.mockImplementationOnce(
      (_roomId: string, opts: { signal?: AbortSignal }) => {
        capturedSignal = opts.signal;
        return new Promise(() => undefined);
      },
    );

    const mounted = mountViewerState({
      rootId: "main",
      path: "src/slow.ts",
      viewKind: "source",
    });
    await flushAsync();

    expect(capturedSignal?.aborted).toBe(false);
    mounted.open.value = false;
    await flushAsync();
    expect(capturedSignal?.aborted).toBe(true);

    mounted.unmount();
  });

  it("ignores stale responses when navigating rapidly between entries", async () => {
    let resolveFirst!: (val: WorkspaceFileResponse) => void;
    let resolveSecond!: (val: WorkspaceFileResponse) => void;
    let firstSignal: AbortSignal | undefined;

    fetchWorkspaceFileMock
      .mockImplementationOnce((_roomId: string, opts: { signal?: AbortSignal }) => {
        firstSignal = opts.signal;
        return new Promise<WorkspaceFileResponse>((resolve) => {
          resolveFirst = resolve;
        });
      })
      .mockImplementationOnce(
        () =>
          new Promise<WorkspaceFileResponse>((resolve) => {
            resolveSecond = resolve;
          }),
      );

    const mounted = mountViewerState({
      rootId: "main",
      path: "docs/first.md",
      viewKind: "preview",
    });
    await flushAsync();

    mounted.state.onMarkdownLinkNavigate("./second.md");
    await flushAsync();
    expect(firstSignal?.aborted).toBe(true);

    resolveSecond(makeFileResponse({ path: "docs/second.md", content: "SECOND" }));
    await flushAsync();
    resolveFirst(makeFileResponse({ path: "docs/first.md", content: "FIRST" }));
    await flushAsync();

    expect(mounted.state.fileData?.content).toBe("SECOND");
    mounted.unmount();
  });

  it("aborts slow child request and ignores late resolve/reject when popping back to a cached parent entry", async () => {
    let resolveSlow!: (val: WorkspaceFileResponse) => void;
    let rejectSlow!: (reason: unknown) => void;
    let slowSignal: AbortSignal | undefined;

    // Scenario A: late resolve after returning to cached a.md
    fetchWorkspaceFileMock
      .mockResolvedValueOnce(
        makeFileResponse({ path: "docs/a.md", content: "# A", languageHint: "markdown" }),
      )
      .mockImplementationOnce((_roomId: string, opts: { signal?: AbortSignal }) => {
        slowSignal = opts.signal;
        return new Promise<WorkspaceFileResponse>((resolve) => {
          resolveSlow = resolve;
        });
      });

    const mountedResolve = mountViewerState({
      rootId: "main",
      path: "docs/a.md",
      viewKind: "preview",
    });
    await flushAsync();
    expect(mountedResolve.state.fileData?.content).toBe("# A");

    mountedResolve.state.onMarkdownLinkNavigate("./b.md");
    await flushAsync();
    expect(mountedResolve.state.currentEntry?.path).toBe("docs/b.md");
    expect(slowSignal?.aborted).toBe(false);

    // Pop back to a.md (cache hit): must abort slow b.md and clear loading
    mountedResolve.state.handleBack();
    await flushAsync();
    expect(slowSignal?.aborted).toBe(true);
    expect(mountedResolve.state.currentEntry?.path).toBe("docs/a.md");
    expect(mountedResolve.state.loading).toBe(false);
    expect(mountedResolve.state.fileData?.content).toBe("# A");

    resolveSlow(makeFileResponse({ path: "docs/b.md", content: "# B" }));
    await flushAsync();
    expect(mountedResolve.state.fileData?.content).toBe("# A");
    expect(mountedResolve.state.error).toBeNull();
    mountedResolve.unmount();

    // Scenario B: late reject after returning to cached a.md
    fetchWorkspaceFileMock
      .mockResolvedValueOnce(
        makeFileResponse({ path: "docs/a.md", content: "# A2", languageHint: "markdown" }),
      )
      .mockImplementationOnce((_roomId: string, opts: { signal?: AbortSignal }) => {
        slowSignal = opts.signal;
        return new Promise<WorkspaceFileResponse>((_resolve, reject) => {
          rejectSlow = reject;
        });
      });

    const mountedReject = mountViewerState({
      rootId: "main",
      path: "docs/a.md",
      viewKind: "preview",
    });
    await flushAsync();
    mountedReject.state.onMarkdownLinkNavigate("./b.md");
    await flushAsync();
    mountedReject.state.handleBack();
    await flushAsync();
    expect(slowSignal?.aborted).toBe(true);

    rejectSlow(new Error("network timeout"));
    await flushAsync();
    expect(mountedReject.state.fileData?.content).toBe("# A2");
    expect(mountedReject.state.error).toBeNull();
    mountedReject.unmount();
  });

  it("increments image cacheBust only on explicit forced refresh", async () => {
    fetchWorkspaceFileMock.mockResolvedValue(
      makeFileResponse({ path: "assets/pic.png", mtimeMs: 12345, content: "" }),
    );

    const mounted = mountViewerState({
      rootId: "main",
      path: "assets/pic.png",
      viewKind: "preview",
    });
    await flushAsync();
    expect(mounted.state.activeImageUrl).toContain("v=12345");
    expect(mounted.state.activeImageUrl).not.toContain("12345-");

    // Non-force reload hits cache without changing cacheBust
    await mounted.state.loadCurrentEntry(false);
    await flushAsync();
    expect(mounted.state.activeImageUrl).toContain("v=12345");
    expect(mounted.state.activeImageUrl).not.toContain("12345-");

    // Explicit forced refresh increments imageRefreshTick
    await mounted.state.loadCurrentEntry(true);
    await flushAsync();
    expect(mounted.state.activeImageUrl).toContain("v=12345-1");
    mounted.unmount();
  });

  it("does not intercept hardware back when open is true without a currentEntry", () => {
    const mounted = mountViewerState(null);
    expect(mounted.state.currentEntry).toBeNull();
    expect(handleMobileBack()).toBe(false);
    expect(mounted.closeSpy).not.toHaveBeenCalled();
    mounted.unmount();
  });

  it("formats status bar items cleanly without stray dots and hides preview toggle for guard files", async () => {
    // Loading state: only readonly badge, no leading separator
    let resolvePending!: (val: WorkspaceFileResponse) => void;
    fetchWorkspaceFileMock.mockImplementationOnce(
      () =>
        new Promise<WorkspaceFileResponse>((resolve) => {
          resolvePending = resolve;
        }),
    );
    const loadingMounted = mountViewerState({
      rootId: "main",
      path: "docs/guide.md",
      viewKind: "preview",
    });
    await flushAsync();
    expect(loadingMounted.state.statusBarRightItems).toEqual(["只读"]);

    resolvePending(
      makeFileResponse({ path: "docs/guide.md", content: "# hi", languageHint: "markdown" }),
    );
    await flushAsync();
    expect(loadingMounted.state.statusBarRightItems).toEqual(["只读"]);
    loadingMounted.unmount();

    // SVG preview: includes natural size, file size, and readonly separated cleanly
    fetchWorkspaceFileMock.mockResolvedValueOnce(
      makeFileResponse({ path: "assets/logo.svg", size: 2048, content: "<svg/>" }),
    );
    const svgMounted = mountViewerState({
      rootId: "main",
      path: "assets/logo.svg",
      viewKind: "preview",
    });
    await flushAsync();
    svgMounted.state.imageNaturalSize = { width: 240, height: 120 };
    expect(svgMounted.state.statusBarRightItems).toEqual(["240 × 120", "2.0 KB", "只读"]);
    expect(svgMounted.state.canTogglePreviewSource).toBe(true);
    svgMounted.unmount();

    // Binary file: hides preview/source toggle and shows size + readonly
    fetchWorkspaceFileMock.mockResolvedValueOnce(
      makeFileResponse({ path: "bin/app.md", isBinary: true, size: 4096, content: "" }),
    );
    const binMounted = mountViewerState({
      rootId: "main",
      path: "bin/app.md",
      viewKind: "preview",
    });
    await flushAsync();
    expect(binMounted.state.canTogglePreviewSource).toBe(false);
    expect(binMounted.state.statusBarRightItems).toEqual(["4.0 KB", "只读"]);
    binMounted.unmount();

    // Truncated file: hides preview/source toggle and shows size + readonly
    fetchWorkspaceFileMock.mockResolvedValueOnce(
      makeFileResponse({ path: "logs/huge.md", truncated: true, size: 5242880, content: "" }),
    );
    const truncMounted = mountViewerState({
      rootId: "main",
      path: "logs/huge.md",
      viewKind: "source",
      line: 10,
    });
    await flushAsync();
    expect(truncMounted.state.canTogglePreviewSource).toBe(false);
    expect(truncMounted.state.statusBarRightItems).toEqual(["5.00 MB", "只读"]);
    truncMounted.unmount();
  });

  it("reuses initialFileData on open, renders 404 error copy, and supports encoded link line targets", async () => {
    const preloaded = makeFileResponse({
      path: "docs/设计.md",
      content: "# 设计\n",
      languageHint: "markdown",
    });

    const mounted = mountViewerState({
      rootId: "main",
      path: "docs/设计.md",
      viewKind: "preview",
      source: "chat",
      initialFileData: preloaded,
    });
    await flushAsync();

    expect(fetchWorkspaceFileMock).not.toHaveBeenCalled();
    expect(mounted.state.fileData?.content).toBe("# 设计\n");

    fetchWorkspaceFileMock.mockResolvedValueOnce(
      makeFileResponse({ path: "docs/其他 文档.ts", content: "const x = 1;\n" }),
    );
    mounted.state.onMarkdownLinkNavigate("./%E5%85%B6%E4%BB%96%20%E6%96%87%E6%A1%A3.ts#L15C2");
    await flushAsync();
    expect(mounted.state.currentEntry?.path).toBe("docs/其他 文档.ts");
    expect(mounted.state.currentEntry?.viewKind).toBe("source");
    expect(mounted.state.currentEntry?.line).toBe(15);
    expect(mounted.state.currentEntry?.column).toBe(2);

    const notFoundErr = new ApiClientError("Path not found", "http_error", {
      code: "workspace_file_not_found",
      status: 404,
    });
    fetchWorkspaceFileMock.mockRejectedValueOnce(notFoundErr);
    mounted.state.onMarkdownLinkNavigate("./missing.md");
    await flushAsync();
    expect(mounted.state.error).toBe(notFoundErr);
    expect(mounted.state.canTogglePreviewSource).toBe(false);
    mounted.unmount();
  });

  it("loads commit-diff via fetchWorkspaceGitCommitDiff with inline diff, parent subtitle, rename hint, and binary/truncated guards", async () => {
    const makeCommitDiff = (
      overrides: Partial<WorkspaceGitCommitDiffResponse> = {},
    ): WorkspaceGitCommitDiffResponse => ({
      rootId: "main",
      sha: "aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111",
      parentIndex: 1,
      parentSha: "cccc3333cccc3333cccc3333cccc3333cccc3333",
      path: "src/new-name.ts",
      oldPath: "src/old-name.ts",
      status: "R",
      languageHint: "typescript",
      originalExists: true,
      modifiedExists: true,
      originalContent: "export const v = 1;\n",
      modifiedContent: "export const v = 2;\n",
      isBinary: false,
      truncated: false,
      unifiedDiff: "@@ -1 +1 @@\n-export const v = 1;\n+export const v = 2;\n",
      ...overrides,
    });

    fetchWorkspaceGitCommitDiffMock.mockResolvedValueOnce(makeCommitDiff());

    const mounted = mountViewerState(
      {
        rootId: "main",
        path: "src/new-name.ts",
        oldPath: "src/old-name.ts",
        viewKind: "commit-diff",
        commitSha: "aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111",
        commitShortSha: "aaaa1111",
        parentSha: "cccc3333cccc3333cccc3333cccc3333cccc3333",
        parentIndex: 1,
        source: "browser",
      },
      "en",
    );
    await flushAsync();

    expect(fetchWorkspaceGitCommitDiffMock).toHaveBeenCalledTimes(1);
    const [roomId, opts] = fetchWorkspaceGitCommitDiffMock.mock.calls[0];
    expect(roomId).toBe("room-1");
    expect(opts).toMatchObject({
      rootId: "main",
      sha: "aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111",
      path: "src/new-name.ts",
      oldPath: "src/old-name.ts",
      parentIndex: 1,
    });
    expect(opts.signal).toBeInstanceOf(AbortSignal);
    expect(mounted.state.commitDiffData?.oldPath).toBe("src/old-name.ts");
    expect(mounted.state.headerSubtitle).toBe("cccc3333 → aaaa1111");

    mounted.state.onHunkChange({ current: 1, total: 2 });
    expect(mounted.state.statusBarRightItems).toEqual(["1 / 2 changes", "Read-only"]);
    await mounted.state.handleCopyContent();
    expect(copyTextMock).toHaveBeenCalledWith(
      "@@ -1 +1 @@\n-export const v = 1;\n+export const v = 2;\n",
    );

    // Switching parentIndex busts cache and re-fetches
    fetchWorkspaceGitCommitDiffMock.mockResolvedValueOnce(
      makeCommitDiff({ parentIndex: 0, parentSha: null, isBinary: true }),
    );
    mounted.entry.value = {
      rootId: "main",
      path: "src/new-name.ts",
      viewKind: "commit-diff",
      commitSha: "aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111",
      commitShortSha: "aaaa1111",
      parentSha: null,
      parentIndex: 0,
      source: "browser",
    };
    await flushAsync();
    expect(fetchWorkspaceGitCommitDiffMock).toHaveBeenCalledTimes(2);
    expect(mounted.state.headerSubtitle).toBe("Initial commit · aaaa1111");
    expect(mounted.state.statusBarRightItems).toEqual(["Read-only"]);

    // Back closes viewer
    expect(handleMobileBack()).toBe(true);
    expect(mounted.closeSpy).toHaveBeenCalledTimes(1);
    mounted.unmount();
  });
});
