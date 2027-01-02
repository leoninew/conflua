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
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";
import { ApiClientError } from "@/services/api";
import WorkspaceChangesList from "@/domains/workspace/WorkspaceChangesList.vue";
import WorkspaceDiffView from "@/domains/workspace/WorkspaceDiffView.vue";
import WorkspaceEditorStage from "@/domains/workspace/WorkspaceEditorStage.vue";
import WorkspaceGitActionConfirmDialog from "@/domains/workspace/WorkspaceGitActionConfirmDialog.vue";
import WorkspaceMarkdownView from "@/domains/workspace/WorkspaceMarkdownView.vue";
import WorkspaceMonacoEditor from "@/domains/workspace/WorkspaceMonacoEditor.vue";
import WorkspaceMultiRootSidebar from "@/domains/workspace/WorkspaceMultiRootSidebar.vue";
import {
  resetContextMenuForTest,
  useContextMenu,
  type ContextMenuActionItem,
} from "@/services/contextMenu";
import {
  MONACO_THEME_DARK,
  MONACO_THEME_LIGHT,
  buildMonacoThemeDefinitions,
  createReadOnlyDiffOptions,
  createReadOnlyEditorOptions,
  resolveMonacoThemeName,
  setMonacoLoaderForTest,
  type MonacoModule,
} from "@/domains/workspace/monacoLoader";
import { useWorkspaceMultiRoot } from "@/domains/workspace/useWorkspaceMultiRoot";
import { WORKSPACE_I18N_KEYS } from "@/domains/workspace/workspaceI18n";

const activeScopes: EffectScope[] = [];

function createPopulatedStore() {
  const scope = effectScope();
  activeScopes.push(scope);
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
  store.expandedRootIds.add("main");
  store.treeCache.set("main\0", {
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
    loading: false,
    error: null,
    truncated: false,
    loaded: true,
  });
  store.rootChanges.value = [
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
  store.totalChangeCount.value = 1;
  store.expandedChangeRootIds.add("channel:ch-wb");
  store.expandedChangeRootIds.add("channel:ch-docs");
  return store;
}

describe("workspace components and monaco config", () => {
  afterEach(() => {
    while (activeScopes.length > 0) {
      activeScopes.pop()?.stop();
    }
  });

  it("renders WorkspaceMultiRootSidebar files mode without add-root button or capsule bar", async () => {
    const store = createPopulatedStore();
    const html = await renderToString(
      createSSRApp({ render: () => h(WorkspaceMultiRootSidebar, { workspace: store }) }),
    );

    expect(html).toContain('data-testid="ws-toggle-changes"');
    expect(html).toContain('data-testid="ws-refresh"');
    expect(html).toContain('data-testid="ws-search-input"');
    expect(html).toContain("Ctrl");
    expect(html).toContain("Conflua");
    expect(html).toContain("develop");
    expect(html).toContain("README.md");
    expect(html).not.toContain("ws-sidebar-change-badge");
    expect(html).not.toContain("ws-root-badge");
    expect(html).not.toContain("ws-root-meta");
    expect(html).not.toContain("ws-root-changes");
    expect(html).not.toContain("Staged");
    expect(html).not.toContain("Unstaged");
    expect(html).not.toContain("folder-plus");
    expect(html).not.toContain('data-testid="ws-root-open-external"');

    const desktopHtml = await renderToString(
      createSSRApp({
        render: () =>
          h(WorkspaceMultiRootSidebar, {
            workspace: store,
            showExternalIdeButton: true,
            externalIdeLabel: "Open in VS Code",
          }),
      }),
    );
    expect(desktopHtml).toContain('data-testid="ws-root-open-external"');
    expect(desktopHtml).toContain("Open in VS Code");
  });

  it("renders WorkspaceMultiRootSidebar changes mode with active toggle, flat list, and non-git hint", async () => {
    const store = createPopulatedStore();
    store.sidebarMode.value = "changes";
    const app = createSSRApp({ render: () => h(WorkspaceMultiRootSidebar, { workspace: store }) });
    app.use(createAppI18n());
    const html = await renderToString(app);

    expect(html).toContain('aria-pressed="true"');
    expect(html).toContain("is-active");
    expect(html).toContain("middleware.py");
    expect(html).toContain("+5");
    expect(html).toContain("-1");
    expect(html).toContain("Not a Git repository");
    expect(html).not.toContain("Staged");
    expect(html).not.toContain("Unstaged");
  });

  it("renders WorkspaceEditorStage markdown preview tab, disambiguation pills, and binary guard", async () => {
    const store = createPopulatedStore();
    store.tabs.value = [
      {
        key: "main\0docs/plan.md\0preview",
        rootId: "main",
        path: "docs/plan.md",
        viewKind: "preview",
        name: "plan.md",
        loading: false,
        error: null,
        fileData: {
          rootId: "main",
          path: "docs/plan.md",
          content: "# Plan Title\n\nBody text",
          size: 24,
          mtimeMs: 1,
          isBinary: false,
          truncated: false,
          encoding: "utf-8",
          lineEnding: "lf",
          languageHint: "markdown",
        },
        diffData: null,
        commitDiffData: null,
        requestSeq: 1,
      },
      {
        key: "channel:ch-wb\0docs/plan.md\0preview",
        rootId: "channel:ch-wb",
        path: "docs/plan.md",
        viewKind: "preview",
        name: "plan.md",
        loading: false,
        error: null,
        fileData: null,
        diffData: null,
        commitDiffData: null,
        requestSeq: 1,
      },
    ];
    store.activeTabKey.value = "main\0docs/plan.md\0preview";

    const html = await renderToString(
      createSSRApp({
        render: () =>
          h(WorkspaceEditorStage, {
            workspace: store,
            showExternalIdeButton: true,
            externalIdeLabel: "VS Code",
          }),
      }),
    );

    expect(html).toContain("Preview plan.md");
    expect(html).toContain('title="docs/plan.md"');
    expect(html).toContain('data-testid="ws-tab-root-pill"');
    expect(html).toContain("file-wb");
    expect(html).toContain("ws-tab-actions");
    expect(html).toContain('title="View source"');
    expect(html).toContain('data-testid="ws-view-source"');
    expect(html).not.toContain(">View source<");
    expect(html).toContain('title="VS Code"');
    expect(html).toContain('data-testid="ws-open-external"');
    expect(html).not.toContain(">VS Code<");
    expect(html).toContain("Plan Title");
    expect(html).toMatch(/data-testid="ws-status-language"[^>]*><span[^>]*>Markdown<\/span>/);
    expect(html).not.toContain("Root:");
    expect(html).not.toContain("ws-sub-bar");
    expect(html).not.toContain("ws-root-chip");
    expect(html).not.toContain("ws-breadcrumb");
    expect(html).not.toContain("ws-meta-pill");
    expect(html).not.toContain("Save");

    store.tabs.value[0].fileData = {
      rootId: "main",
      path: "assets/logo.png",
      content: "",
      size: 2048,
      mtimeMs: 1,
      isBinary: true,
      truncated: false,
      encoding: "binary",
      lineEnding: "none",
      languageHint: "plaintext",
    };
    const binaryHtml = await renderToString(
      createSSRApp({ render: () => h(WorkspaceEditorStage, { workspace: store }) }),
    );
    expect(binaryHtml).toContain("Cannot preview this file as text");
    expect(binaryHtml).toContain("2.0 KB");

    store.tabs.value = [
      {
        key: "main\0deleted.py\0diff",
        rootId: "main",
        path: "deleted.py",
        viewKind: "diff",
        name: "deleted.py",
        loading: false,
        error: null,
        fileData: null,
        diffData: {
          rootId: "main",
          path: "deleted.py",
          oldPath: null,
          status: "D",
          languageHint: "python",
          originalExists: true,
          modifiedExists: false,
          originalContent: "print(1)\n",
          modifiedContent: "",
          isBinary: false,
          truncated: false,
          unifiedDiff: "--- a/deleted.py\n+++ /dev/null\n",
        },
        commitDiffData: null,
        requestSeq: 1,
      },
    ];
    store.activeTabKey.value = "main\0deleted.py\0diff";
    const deletedDiffHtml = await renderToString(
      createSSRApp({ render: () => h(WorkspaceEditorStage, { workspace: store }) }),
    );
    expect(deletedDiffHtml).toMatch(
      /data-testid="ws-status-language"[^>]*><span[^>]*>Python<\/span>/,
    );
    expect(deletedDiffHtml).not.toContain("Monaco DiffEditor");
    expect(deletedDiffHtml).toContain("ws-sub-bar");
    expect(deletedDiffHtml).toContain("ws-tab-actions");
    expect(deletedDiffHtml).not.toContain("ws-root-chip");
    expect(deletedDiffHtml).not.toContain("ws-breadcrumb");
    expect(deletedDiffHtml).toContain('title="View source file"');
    expect(deletedDiffHtml).toContain('data-testid="ws-diff-view-source"');
    expect(deletedDiffHtml).not.toContain(">View source file<");
    expect(deletedDiffHtml).toMatch(/disabled\b[^>]*data-testid="ws-diff-view-source"/);
  });

  it("renders inline image preview for raster images and preview/source toggle for svg files", async () => {
    const store = createPopulatedStore();
    store.tabs.value = [
      {
        key: "main\0assets/logo.png\0source",
        rootId: "main",
        path: "assets/logo.png",
        viewKind: "source",
        name: "logo.png",
        loading: false,
        error: null,
        fileData: {
          rootId: "main",
          path: "assets/logo.png",
          content: "",
          size: 4096,
          mtimeMs: 1700001234,
          isBinary: true,
          truncated: false,
          encoding: "binary",
          lineEnding: "none",
          languageHint: "plaintext",
        },
        diffData: null,
        commitDiffData: null,
        requestSeq: 1,
      },
    ];
    store.activeTabKey.value = "main\0assets/logo.png\0source";

    const pngHtml = await renderToString(
      createSSRApp({ render: () => h(WorkspaceEditorStage, { workspace: store }) }),
    );
    expect(pngHtml).toContain('data-testid="ws-image-preview"');
    expect(pngHtml).toContain(
      "/api/room/room-1/workspace/raw?root_id=main&amp;path=assets%2Flogo.png&amp;v=1700001234",
    );
    expect(pngHtml).toContain("PNG");
    expect(pngHtml).toContain("4.0 KB");
    expect(pngHtml).not.toContain("Cannot preview this file as text");
    expect(pngHtml).not.toContain('data-testid="ws-view-source"');

    const svgTab = store.openFile("channel:ch-wb", "assets/icon.svg");
    expect(svgTab.viewKind).toBe("preview");
    svgTab.loading = false;
    svgTab.fileData = {
      rootId: "channel:ch-wb",
      path: "assets/icon.svg",
      content: "<svg></svg>",
      size: 120,
      mtimeMs: 99,
      isBinary: false,
      truncated: false,
      encoding: "utf-8",
      lineEnding: "lf",
      languageHint: "xml",
    };

    const svgPreviewHtml = await renderToString(
      createSSRApp({ render: () => h(WorkspaceEditorStage, { workspace: store }) }),
    );
    expect(svgPreviewHtml).toContain('data-testid="ws-image-preview"');
    expect(svgPreviewHtml).toContain(
      "/api/room/room-1/workspace/raw?root_id=channel%3Ach-wb&amp;path=assets%2Ficon.svg&amp;v=99",
    );
    expect(svgPreviewHtml).toContain('data-testid="ws-view-source"');
    expect(svgPreviewHtml).toContain("SVG");

    const svgSourceTab = store.openMarkdownSource(svgTab);
    svgSourceTab.loading = false;
    svgSourceTab.fileData = svgTab.fileData;
    const svgSourceHtml = await renderToString(
      createSSRApp({ render: () => h(WorkspaceEditorStage, { workspace: store }) }),
    );
    expect(svgSourceHtml).toContain('data-testid="ws-open-preview"');
    expect(svgSourceHtml).not.toContain('data-testid="ws-image-preview"');
  });

  it("renders WorkspaceMarkdownView safely with syntax highlighting and relative workspace images", async () => {
    vi.useFakeTimers();
    const html = await renderToString(
      createSSRApp({
        render: () =>
          h(WorkspaceMarkdownView, {
            path: "docs/guide/intro.md",
            roomId: "room-1",
            rootId: "channel:ch-wb",
            content: [
              "# Hello",
              "",
              "<script>alert(1)</script>",
              "",
              "![arch](../assets/arch.png)",
              "![ext](https://example.com/pic.webp)",
              "![bad](file:///C:/secret.png)",
              "![escape](../../../etc/a.png)",
              "",
              "```ts",
              "const x = 1;",
              "```",
            ].join("\n"),
          }),
      }),
    );
    expect(html).toContain("<h1>Hello</h1>");
    expect(html).not.toContain("<script>alert(1)</script>");
    expect(html).toContain("&lt;script&gt;");
    expect(html).toContain('class="code-tok-keyword"');
    expect(html).toContain('data-ws-copy-code="true"');
    expect(html).toContain(
      'src="/api/room/room-1/workspace/raw?root_id=channel%3Ach-wb&amp;path=docs%2Fassets%2Farch.png"',
    );
    expect(html).toContain('src="https://example.com/pic.webp"');
    expect(html).toMatch(
      /<img[^>]*src="https:\/\/example\.com\/pic\.webp"[^>]*referrerpolicy="no-referrer"/,
    );
    expect(html).not.toContain('src="file:///C:/secret.png"');
    expect(html).not.toContain("../../../etc/a.png");
    vi.useRealTimers();
  });

  it("configures monaco themes and strict read-only options", () => {
    const defs = buildMonacoThemeDefinitions();
    expect(defs[MONACO_THEME_LIGHT].base).toBe("vs");
    expect(defs[MONACO_THEME_DARK].base).toBe("vs-dark");
    expect(resolveMonacoThemeName("light")).toBe("conflua-light");
    expect(resolveMonacoThemeName("dark")).toBe("conflua-dark");

    const editorOpts = createReadOnlyEditorOptions("light");
    expect(editorOpts.readOnly).toBe(true);
    expect(editorOpts.domReadOnly).toBe(false);
    expect(editorOpts.theme).toBe("conflua-light");
    expect(editorOpts.fontSize).toBe(13);
    expect(editorOpts.lineHeight).toBe(21);
    expect(editorOpts.folding).toBe(true);
    expect(editorOpts.contextmenu).toBe(true);
    expect(editorOpts.wordWrap).toBe("off");
    expect(editorOpts.scrollbar?.verticalScrollbarSize).toBe(10);

    const mobileEditorOpts = createReadOnlyEditorOptions("dark", {
      mobile: true,
      wordWrap: "on",
    });
    expect(mobileEditorOpts.readOnly).toBe(true);
    expect(mobileEditorOpts.domReadOnly).toBe(true);
    expect(mobileEditorOpts.theme).toBe("conflua-dark");
    expect(mobileEditorOpts.fontSize).toBe(12);
    expect(mobileEditorOpts.lineHeight).toBe(20);
    expect(mobileEditorOpts.lineNumbersMinChars).toBe(3);
    expect(mobileEditorOpts.glyphMargin).toBe(false);
    expect(mobileEditorOpts.folding).toBe(false);
    expect(mobileEditorOpts.overviewRulerLanes).toBe(0);
    expect(mobileEditorOpts.hideCursorInOverviewRuler).toBe(true);
    expect(mobileEditorOpts.contextmenu).toBe(false);
    expect(mobileEditorOpts.wordWrap).toBe("on");
    expect(mobileEditorOpts.padding).toEqual({ top: 8, bottom: 16 });
    expect(mobileEditorOpts.scrollbar).toEqual({
      verticalScrollbarSize: 6,
      horizontalScrollbarSize: 6,
    });

    const diffOpts = createReadOnlyDiffOptions("dark", false);
    expect(diffOpts.readOnly).toBe(true);
    expect(diffOpts.originalEditable).toBe(false);
    expect(diffOpts.domReadOnly).toBe(false);
    expect(diffOpts.renderSideBySide).toBe(false);
    expect(diffOpts.enableSplitViewResizing).toBe(true);
    expect(diffOpts.renderOverviewRuler).toBe(true);
    expect(diffOpts.theme).toBe("conflua-dark");
    expect(diffOpts.wordWrap).toBe("off");

    const pcSideBySideDiffOpts = createReadOnlyDiffOptions("light", true);
    expect(pcSideBySideDiffOpts.renderSideBySide).toBe(true);
    expect(pcSideBySideDiffOpts.renderOverviewRuler).toBe(true);
    expect(pcSideBySideDiffOpts.fontSize).toBe(13);
    expect(pcSideBySideDiffOpts.folding).toBe(true);

    const mobileDiffOpts = createReadOnlyDiffOptions("dark", true, {
      mobile: true,
      wordWrap: "on",
    });
    expect(mobileDiffOpts.readOnly).toBe(true);
    expect(mobileDiffOpts.originalEditable).toBe(false);
    expect(mobileDiffOpts.domReadOnly).toBe(true);
    expect(mobileDiffOpts.renderSideBySide).toBe(false);
    expect(mobileDiffOpts.enableSplitViewResizing).toBe(false);
    expect(mobileDiffOpts.hideUnchangedRegions).toEqual({ enabled: true });
    expect(mobileDiffOpts.fontSize).toBe(12);
    expect(mobileDiffOpts.lineHeight).toBe(20);
    expect(mobileDiffOpts.lineNumbersMinChars).toBe(3);
    expect(mobileDiffOpts.glyphMargin).toBe(false);
    expect(mobileDiffOpts.folding).toBe(false);
    expect(mobileDiffOpts.overviewRulerLanes).toBe(0);
    expect(mobileDiffOpts.hideCursorInOverviewRuler).toBe(true);
    expect(mobileDiffOpts.renderOverviewRuler).toBe(false);
    expect(mobileDiffOpts.contextmenu).toBe(false);
    expect(mobileDiffOpts.wordWrap).toBe("on");
    expect(mobileDiffOpts.padding).toEqual({ top: 8, bottom: 16 });
    expect(mobileDiffOpts.scrollbar).toEqual({
      verticalScrollbarSize: 6,
      horizontalScrollbarSize: 6,
    });

    expect(WORKSPACE_I18N_KEYS.length).toBeGreaterThan(30);
    expect(WORKSPACE_I18N_KEYS.every((key) => key.startsWith("workspace."))).toBe(true);
  });

  it("hides dual-pane diff header in mobile mode even when renderSideBySide is true", async () => {
    const pcHtml = await renderToString(
      createSSRApp({
        render: () =>
          h(WorkspaceDiffView, {
            originalContent: "const a = 1;\n",
            modifiedContent: "const a = 2;\n",
            path: "src/app.ts",
            renderSideBySide: true,
          }),
      }),
    );
    expect(pcHtml).toContain("ws-diff-panes-header");

    const mobileHtml = await renderToString(
      createSSRApp({
        render: () =>
          h(WorkspaceDiffView, {
            originalContent: "const a = 1;\n",
            modifiedContent: "const a = 2;\n",
            path: "src/app.ts",
            renderSideBySide: true,
            mobile: true,
            wordWrap: true,
          }),
      }),
    );
    expect(mobileHtml).not.toContain("ws-diff-panes-header");
  });

  it("applies mobile class on WorkspaceMarkdownView only when mobile prop is true", async () => {
    const pcHtml = await renderToString(
      createSSRApp({
        render: () =>
          h(WorkspaceMarkdownView, {
            content: "| A | B |\n| - | - |\n| 1 | 2 |",
          }),
      }),
    );
    expect(pcHtml).not.toContain("is-mobile");
    expect(pcHtml).toContain("<table>");

    const mobileHtml = await renderToString(
      createSSRApp({
        render: () =>
          h(WorkspaceMarkdownView, {
            content: "| A | B |\n| - | - |\n| 1 | 2 |",
            mobile: true,
          }),
      }),
    );
    expect(mobileHtml).toContain("is-mobile");
    expect(mobileHtml).toContain("<table>");
  });

  it("renders dedicated 404 error state, disables external IDE button, and omits stray status dot", async () => {
    const store = createPopulatedStore();
    store.tabs.value = [
      {
        key: "main\0src/missing.vue\0source",
        rootId: "main",
        path: "src/missing.vue",
        viewKind: "source",
        name: "missing.vue",
        loading: false,
        error: new ApiClientError("Path not found", "http_error", {
          code: "workspace_file_not_found",
          status: 404,
        }),
        fileData: null,
        diffData: null,
        commitDiffData: null,
        requestSeq: 1,
      },
    ];
    store.activeTabKey.value = "main\0src/missing.vue\0source";

    const html = await renderToString(
      createSSRApp({
        render: () =>
          h(WorkspaceEditorStage, {
            workspace: store,
            showExternalIdeButton: true,
            externalIdeLabel: "VS Code",
          }),
      }),
    );

    expect(html).toContain('data-testid="ws-stage-error"');
    expect(html).toContain("File does not exist or is outside the current workspace.");
    expect(html).toContain('data-testid="ws-stage-error-path"');
    expect(html).toContain("src/missing.vue");
    expect(html).toContain('data-testid="ws-stage-error-close"');
    expect(html).toMatch(/disabled\b[^>]*data-testid="ws-open-external"/);
    expect(html).not.toContain("ws-status-sep");
    expect(html).toContain("Read-only mode");
  });

  it("caches up to 10 ITextModels + ViewStates with LRU eviction and zero leaks in WorkspaceMonacoEditor and WorkspaceDiffView", async () => {
    type FakeModel = {
      id: number;
      value: string;
      language: string;
      disposed: boolean;
      setValueCalls: number;
      getValue: () => string;
      setValue: (next: string) => void;
      getLineCount: () => number;
      dispose: () => void;
    };

    const createdModels: FakeModel[] = [];
    let currentEditorModel: FakeModel | null = null;
    const savedViewStates = new Map<number, { scrollTop: number }>();
    const restoredViewStates: Array<{ scrollTop: number }> = [];
    let nextScrollTop = 100;
    const setModelLanguageMock = vi.fn((model: FakeModel, lang: string) => {
      model.language = lang;
    });

    const makeModel = (value: string, language: string): FakeModel => {
      const m: FakeModel = {
        id: createdModels.length + 1,
        value,
        language,
        disposed: false,
        setValueCalls: 0,
        getValue: () => m.value,
        setValue: (next: string) => {
          m.value = next;
          m.setValueCalls += 1;
        },
        getLineCount: () => Math.max(1, m.value.split("\n").length),
        dispose: () => {
          m.disposed = true;
        },
      };
      createdModels.push(m);
      return m;
    };

    let diffOriginalModel: FakeModel | null = null;
    let diffModifiedModel: FakeModel | null = null;
    const diffRestoredStates: Array<{ pane: string; scrollTop: number }> = [];
    const fakeOriginalPane = {
      saveViewState: vi.fn(() =>
        diffOriginalModel ? { scrollTop: diffOriginalModel.id * 10 } : null,
      ),
      restoreViewState: vi.fn((state: { scrollTop: number }) => {
        diffRestoredStates.push({ pane: "orig", scrollTop: state.scrollTop });
      }),
    };
    const fakeModifiedPane = {
      saveViewState: vi.fn(() =>
        diffModifiedModel ? { scrollTop: diffModifiedModel.id * 20 } : null,
      ),
      restoreViewState: vi.fn((state: { scrollTop: number }) => {
        diffRestoredStates.push({ pane: "mod", scrollTop: state.scrollTop });
      }),
      revealLineInCenter: vi.fn(),
      setPosition: vi.fn(),
    };

    const fakeMonaco = {
      Range: class {
        constructor(
          public startLineNumber: number,
          public startColumn: number,
          public endLineNumber: number,
          public endColumn: number,
        ) {}
      },
      editor: {
        defineTheme: vi.fn(),
        setTheme: vi.fn(),
        setModelLanguage: setModelLanguageMock,
        createModel: vi.fn((value: string, language: string) => makeModel(value, language)),
        create: vi.fn((_el: unknown, opts: { model?: FakeModel }) => {
          currentEditorModel = opts.model ?? null;
          return {
            setModel: vi.fn((next: FakeModel | null) => {
              currentEditorModel = next;
            }),
            saveViewState: vi.fn(() => {
              if (!currentEditorModel) {
                return null;
              }
              const st = { scrollTop: (nextScrollTop += 10) };
              savedViewStates.set(currentEditorModel.id, st);
              return st;
            }),
            restoreViewState: vi.fn((state: { scrollTop: number }) => {
              restoredViewStates.push(state);
            }),
            setScrollTop: vi.fn(),
            setScrollLeft: vi.fn(),
            setPosition: vi.fn(),
            revealLineInCenter: vi.fn(),
            createDecorationsCollection: vi.fn(() => ({ set: vi.fn(), clear: vi.fn() })),
            updateOptions: vi.fn(),
            focus: vi.fn(),
            dispose: vi.fn(),
          };
        }),
        createDiffEditor: vi.fn(() => ({
          setModel: vi.fn((pair: { original: FakeModel; modified: FakeModel } | null) => {
            diffOriginalModel = pair?.original ?? null;
            diffModifiedModel = pair?.modified ?? null;
          }),
          getOriginalEditor: () => fakeOriginalPane,
          getModifiedEditor: () => fakeModifiedPane,
          getLineChanges: () => [],
          onDidUpdateDiff: () => ({ dispose: vi.fn() }),
          updateOptions: vi.fn(),
          dispose: vi.fn(),
        })),
      },
    } as unknown as MonacoModule;

    setMonacoLoaderForTest(async () => fakeMonaco);

    type MockNode = {
      tag: string;
      props: Record<string, unknown>;
      children: MockNode[];
      parent: MockNode | null;
    };
    const makeNode = (tag: string): MockNode => ({ tag, props: {}, children: [], parent: null });
    const renderer = createRenderer<MockNode, MockNode>({
      createElement: (tag) => makeNode(tag),
      createText: () => makeNode("#text"),
      createComment: () => makeNode("#comment"),
      setText: () => undefined,
      setElementText: () => undefined,
      insert: (child, parent) => {
        child.parent = parent;
        parent.children.push(child);
      },
      remove: (child) => {
        if (child.parent) {
          const idx = child.parent.children.indexOf(child);
          if (idx >= 0) {
            child.parent.children.splice(idx, 1);
          }
          child.parent = null;
        }
      },
      parentNode: (n) => n.parent,
      nextSibling: () => null,
      patchProp: (el, key, _prev, next) => {
        el.props[key] = next;
      },
    });

    const flush = async () => {
      await Promise.resolve();
      await nextTick();
      await Promise.resolve();
    };

    try {
      // 1. Test WorkspaceMonacoEditor LRU pool (max 10, ViewState restore, incremental setValue, unmount dispose)
      const editorCacheKey = ref("main\0src/file-0.ts\0source");
      const editorPath = ref("src/file-0.ts");
      const editorContent = ref("const f = 0;");
      const editorLang = ref("typescript");

      const MonacoHost = {
        ...WorkspaceMonacoEditor,
        ssrRender: undefined,
        render() {
          return h("div", { ref: "containerRef" });
        },
      } as unknown as Component;
      const editorApp = renderer.createApp({
        render: () =>
          h(MonacoHost, {
            cacheKey: editorCacheKey.value,
            path: editorPath.value,
            content: editorContent.value,
            language: editorLang.value,
          }),
      });
      editorApp.provide(ssrContextKey, { modules: new Set() });
      editorApp.mount(makeNode("root"));
      await flush();

      expect(createdModels).toHaveLength(1);
      const firstModel = createdModels[0]!;

      // Switch to same relative path in a different worktree root (different cacheKey): allocates isolated model & ViewState
      editorCacheKey.value = "wt-1\0src/file-0.ts\0source";
      editorPath.value = "src/file-0.ts";
      editorContent.value = "const f = 1; // worktree";
      await flush();
      expect(createdModels).toHaveLength(2);
      const worktreeModel = createdModels[1]!;

      // Switch back to main file-0 with updated content: reuses model #1, calls setValue, restores main's ViewState
      editorCacheKey.value = "main\0src/file-0.ts\0source";
      editorPath.value = "src/file-0.ts";
      editorContent.value = "const f = 0; // edited";
      await flush();
      expect(createdModels).toHaveLength(2);
      expect(firstModel.setValueCalls).toBe(1);
      expect(firstModel.value).toBe("const f = 0; // edited");
      expect(worktreeModel.value).toBe("const f = 1; // worktree");
      expect(restoredViewStates).toEqual([savedViewStates.get(firstModel.id)]);

      // Open 9 more unique files (total 11 distinct cacheKeys) -> worktree model (LRU) gets evicted & disposed
      for (let i = 2; i <= 10; i += 1) {
        editorCacheKey.value = `main\0src/file-${i}.ts\0source`;
        editorPath.value = `src/file-${i}.ts`;
        editorContent.value = `const f = ${i};`;
        await flush();
      }
      expect(createdModels).toHaveLength(11);
      expect(createdModels[1]!.disposed).toBe(true); // wt-1 was LRU (main file-0 was touched more recently)
      expect(firstModel.disposed).toBe(false);

      // Unmount disposes all remaining 10 cached models (zero leaks)
      editorApp.unmount();
      expect(createdModels.every((m) => m.disposed)).toBe(true);

      // 2. Test WorkspaceDiffView LRU pool (max 10 pairs, ViewState restore, eviction, unmount dispose)
      const diffStartCount = createdModels.length;
      const diffPath = ref("src/d-0.ts");
      const diffOrig = ref("a0");
      const diffMod = ref("b0");

      const DiffHost = {
        ...WorkspaceDiffView,
        ssrRender: undefined,
        render() {
          return h("div", { ref: "containerRef" });
        },
      } as unknown as Component;
      const diffApp = renderer.createApp({
        render: () =>
          h(DiffHost, {
            path: diffPath.value,
            originalContent: diffOrig.value,
            modifiedContent: diffMod.value,
            language: "typescript",
          }),
      });
      diffApp.provide(ssrContextKey, { modules: new Set() });
      diffApp.mount(makeNode("root"));
      await flush();

      expect(createdModels.length - diffStartCount).toBe(2);
      const d0Orig = createdModels[diffStartCount]!;
      const d0Mod = createdModels[diffStartCount + 1]!;

      diffPath.value = "src/d-1.ts";
      diffOrig.value = "a1";
      diffMod.value = "b1";
      await flush();
      expect(createdModels.length - diffStartCount).toBe(4);

      // Switch back to d-0 with updated modified content: reuses pair, calls setValue, restores ViewStates
      diffPath.value = "src/d-0.ts";
      diffOrig.value = "a0";
      diffMod.value = "b0-updated";
      await flush();
      expect(createdModels.length - diffStartCount).toBe(4);
      expect(d0Orig.setValueCalls).toBe(0);
      expect(d0Mod.setValueCalls).toBe(1);
      expect(diffRestoredStates.length).toBe(2);

      // Open 9 more diff files (total 11 pairs) -> d-1 pair gets evicted & disposed
      for (let i = 2; i <= 10; i += 1) {
        diffPath.value = `src/d-${i}.ts`;
        diffOrig.value = `a${i}`;
        diffMod.value = `b${i}`;
        await flush();
      }
      expect(createdModels[diffStartCount + 2]!.disposed).toBe(true);
      expect(createdModels[diffStartCount + 3]!.disposed).toBe(true);
      expect(d0Orig.disposed).toBe(false);

      diffApp.unmount();
      expect(createdModels.slice(diffStartCount).every((m) => m.disposed)).toBe(true);
    } finally {
      setMonacoLoaderForTest(null);
    }
  });

  it("keeps Git Graph button permanently visible in WorkspaceEditorStage topbar with divider and singleton tab semantics", async () => {
    const scope = effectScope();
    activeScopes.push(scope);
    const store = scope.run(() =>
      useWorkspaceMultiRoot({ roomId: "room-1", activeChannelId: "ch-wb", autoLoad: false }),
    )!;
    expect(store.activeChannelId.value).toBe("ch-wb");

    // 1. Empty state: Git Graph trigger visible, no divider, not active
    const emptyHtml = await renderToString(
      createSSRApp({ render: () => h(WorkspaceEditorStage, { workspace: store }) }),
    );
    expect(emptyHtml).toContain('data-testid="ws-open-git-graph"');
    expect(emptyHtml).not.toContain('data-testid="ws-tab-actions-divider"');
    expect(emptyHtml).toContain('aria-pressed="false"');
    expect(emptyHtml).not.toContain('data-testid="ws-git-graph-view"');

    // 2. Active file tab: divider separates file actions from permanent Git Graph button
    store.tabs.value = [
      {
        key: "main\0Git Graph\0source",
        rootId: "main",
        path: "Git Graph",
        viewKind: "source",
        name: "Git Graph",
        loading: false,
        error: null,
        fileData: {
          rootId: "main",
          path: "Git Graph",
          content: "notes",
          size: 5,
          mtimeMs: 1,
          isBinary: false,
          truncated: false,
          encoding: "utf-8",
          lineEnding: "lf",
          languageHint: "plaintext",
        },
        diffData: null,
        commitDiffData: null,
        requestSeq: 1,
      },
    ];
    store.activeTabKey.value = "main\0Git Graph\0source";

    const fileHtml = await renderToString(
      createSSRApp({ render: () => h(WorkspaceEditorStage, { workspace: store }) }),
    );
    expect(fileHtml).toContain('data-testid="ws-stage-refresh"');
    expect(fileHtml).toContain('data-testid="ws-tab-actions-divider"');
    expect(fileHtml).toContain('data-testid="ws-open-git-graph"');
    expect(fileHtml).not.toContain('data-testid="ws-tab-root-pill"');

    // 3. openGitGraph opens a single tab, excludes disambiguation, and refreshTab is a no-op
    const ggTab = store.openGitGraph();
    expect(ggTab.key).toBe("__git-graph__");
    expect(store.openGitGraph()).toBe(ggTab);
    expect(store.tabs.value.filter((tab) => tab.viewKind === "git-graph")).toHaveLength(1);
    expect(store.needsRootDisambiguation(ggTab)).toBe(false);
    expect(store.needsRootDisambiguation(store.tabs.value[0]!)).toBe(false);
    await store.refreshTab(ggTab.key);

    // 4. Active Git Graph tab highlights button, omits file actions/divider, and mounts view
    const activeGgApp = createSSRApp({
      render: () => h(WorkspaceEditorStage, { workspace: store }),
    });
    activeGgApp.use(createAppI18n());
    const activeGgHtml = await renderToString(activeGgApp);
    expect(activeGgHtml).toContain('data-testid="ws-open-git-graph"');
    expect(activeGgHtml).toContain('aria-pressed="true"');
    expect(activeGgHtml).toMatch(
      /class="[^"]*\bws-git-graph-trigger\b[^"]*\bis-active\b[^"]*"|class="[^"]*\bis-active\b[^"]*\bws-git-graph-trigger\b[^"]*"/,
    );
    expect(activeGgHtml).not.toContain('data-testid="ws-tab-actions-divider"');
    expect(activeGgHtml).not.toContain('data-testid="ws-stage-refresh"');
    expect(activeGgHtml).toContain('data-testid="ws-git-graph-view"');
    expect(activeGgHtml).not.toContain("ws-stage-empty");

    // 5. Closing and reopening works cleanly
    store.closeTab(ggTab.key);
    expect(store.tabs.value.some((tab) => tab.viewKind === "git-graph")).toBe(false);
    expect(store.activeTabKey.value).toBe("main\0Git Graph\0source");
    const reopened = store.openGitGraph();
    expect(reopened.key).toBe("__git-graph__");
  });

  it("supports custom pane labels in WorkspaceDiffView and renders commit-diff tabs with guards in WorkspaceEditorStage", async () => {
    const defaultHtml = await renderToString(
      createSSRApp({
        render: () =>
          h(WorkspaceDiffView, {
            originalContent: "a",
            modifiedContent: "b",
            path: "src/app.ts",
            headSha: "1234567890abcdef",
          }),
      }),
    );
    expect(defaultHtml).toContain("Original · HEAD (12345678)");
    expect(defaultHtml).toContain("Working Tree");

    const customHtml = await renderToString(
      createSSRApp({
        render: () =>
          h(WorkspaceDiffView, {
            originalContent: "a",
            modifiedContent: "b",
            path: "src/app.ts",
            originalLabel: "Parent (bbbb2222)",
            modifiedLabel: "Commit (aaaa1111)",
          }),
      }),
    );
    expect(customHtml).toContain("Parent (bbbb2222)");
    expect(customHtml).toContain("Commit (aaaa1111)");
    expect(customHtml).not.toContain("Working Tree");

    const store = createPopulatedStore();
    store.tabs.value = [
      {
        key: "main\0aaaa1111\0src/app.ts\0commit-diff",
        rootId: "main",
        path: "src/app.ts",
        viewKind: "commit-diff",
        name: "app.ts",
        commitSha: "aaaa111122223333",
        commitShortSha: "aaaa1111",
        oldPath: "src/old-app.ts",
        loading: false,
        error: null,
        fileData: null,
        diffData: null,
        commitDiffData: {
          rootId: "main",
          sha: "aaaa111122223333",
          parentSha: "bbbb222233334444",
          path: "src/app.ts",
          oldPath: "src/old-app.ts",
          status: "R",
          languageHint: "typescript",
          originalExists: true,
          modifiedExists: true,
          originalContent: "const a = 1;\n",
          modifiedContent: "const a = 2;\n",
          isBinary: false,
          truncated: true,
          unifiedDiff: "@@ -1 +1 @@\n-const a = 1;\n+const a = 2;\n",
        },
        requestSeq: 1,
      },
    ];
    store.activeTabKey.value = store.tabs.value[0]!.key;

    const commitDiffHtml = await renderToString(
      createSSRApp({ render: () => h(WorkspaceEditorStage, { workspace: store }) }),
    );
    expect(commitDiffHtml).toContain("app.ts @ aaaa1111");
    expect(commitDiffHtml).toContain('data-view-kind="commit-diff"');
    expect(commitDiffHtml).toContain('data-testid="ws-commit-diff-meta"');
    expect(commitDiffHtml).toContain("bbbb2222 → aaaa1111");
    expect(commitDiffHtml).toContain("src/old-app.ts → src/app.ts");
    expect(commitDiffHtml).toContain("Parent (bbbb2222)");
    expect(commitDiffHtml).toContain("Commit (aaaa1111)");
    expect(commitDiffHtml).toContain("ws-truncated-banner");
    expect(commitDiffHtml).toContain('data-testid="ws-diff-side-by-side"');
    expect(commitDiffHtml).toContain('data-testid="ws-diff-inline"');
    expect(commitDiffHtml).toContain("TypeScript");

    // Root commit (parentSha: null) shows empty root label
    store.tabs.value[0]!.commitDiffData = {
      ...store.tabs.value[0]!.commitDiffData!,
      parentSha: null,
      oldPath: null,
      status: "A",
      originalExists: false,
      originalContent: "",
      truncated: false,
    };
    const rootCommitHtml = await renderToString(
      createSSRApp({ render: () => h(WorkspaceEditorStage, { workspace: store }) }),
    );
    expect(rootCommitHtml).toContain("Empty (Root commit)");
    expect(rootCommitHtml).not.toContain("ws-truncated-banner");

    // Binary commit diff shows binary guard card
    store.tabs.value[0]!.commitDiffData = {
      ...store.tabs.value[0]!.commitDiffData!,
      isBinary: true,
      originalContent: "",
      modifiedContent: "",
    };
    const binaryCommitHtml = await renderToString(
      createSSRApp({ render: () => h(WorkspaceEditorStage, { workspace: store }) }),
    );
    expect(binaryCommitHtml).toContain("Cannot preview this file as text");
    expect(binaryCommitHtml).toContain("Binary file diff cannot be displayed inline.");

    // Error state shows diff error + retry button
    store.tabs.value[0]!.commitDiffData = null;
    store.tabs.value[0]!.error = new Error("boom");
    const errorCommitHtml = await renderToString(
      createSSRApp({ render: () => h(WorkspaceEditorStage, { workspace: store }) }),
    );
    expect(errorCommitHtml).toContain('data-testid="ws-stage-error"');
    expect(errorCommitHtml).toContain("Failed to load diff content.");
    expect(errorCommitHtml).toContain("Retry");

    // WorkspaceGitActionConfirmDialog mounts cleanly with AppDialog/i18n when closed
    const dialogApp = createSSRApp({
      render: () =>
        h(WorkspaceGitActionConfirmDialog, {
          open: false,
          title: "Busy agents detected",
          description: "Proceed?",
          confirmLabel: "Continue",
          busyAgents: [
            { memberId: "m-1", name: "Backend", channelId: "ch-1", channelName: "git-graph" },
          ],
          gitStderr: "fatal: error",
          conflictedFiles: ["src/a.ts"],
        }),
    });
    dialogApp.use(createAppI18n());
    await expect(renderToString(dialogApp)).resolves.toBeTypeOf("string");
  });

  it("wires tab, sidebar, changes, and markdown context menus without switching active tab or intercepting mobile", async () => {
    vi.stubGlobal("window", {
      matchMedia: () => ({ matches: false }),
      innerWidth: 1280,
      getSelection: () => ({ toString: () => "selected markdown" }),
    });
    vi.stubGlobal(
      "HTMLElement",
      class MockHTMLElement {
        closest() {
          return null;
        }
      },
    );
    resetContextMenuForTest();
    const ctx = useContextMenu();

    type MockNode = {
      tag: string;
      props: Record<string, unknown>;
      children: MockNode[];
      parent: MockNode | null;
    };
    const makeNode = (tag: string): MockNode => ({ tag, props: {}, children: [], parent: null });
    const renderer = createRenderer<MockNode, MockNode>({
      createElement: (tag) => makeNode(tag),
      createText: () => makeNode("#text"),
      createComment: () => makeNode("#comment"),
      setText: () => undefined,
      setElementText: () => undefined,
      insert: (child, parent) => {
        child.parent = parent;
        parent.children.push(child);
      },
      remove: (child) => {
        if (child.parent) {
          const idx = child.parent.children.indexOf(child);
          if (idx >= 0) {
            child.parent.children.splice(idx, 1);
          }
          child.parent = null;
        }
      },
      parentNode: (n) => n.parent,
      nextSibling: () => null,
      patchProp: (el, key, _prev, next) => {
        el.props[key] = next;
      },
    });

    function mountSetup<T>(comp: Component, props: Record<string, unknown>) {
      let exposed!: T;
      const Wrapper = {
        ...(comp as Record<string, unknown>),
        ssrRender: undefined,
        setup(p: Record<string, unknown>, setupCtx: unknown) {
          const result = (
            comp as unknown as {
              setup: (propsArg: Record<string, unknown>, ctxArg: unknown) => T;
            }
          ).setup(p, setupCtx);
          exposed = result;
          return result;
        },
        render() {
          return h("div");
        },
      } as unknown as Component;
      const app = renderer.createApp(Wrapper, props);
      app.provide(ssrContextKey, { modules: new Set() });
      app.mount(makeNode("root"));
      return { exposed, unmount: () => app.unmount() };
    }

    try {
      const store = createPopulatedStore();
      store.tabs.value = [
        {
          key: "main\0a.ts\0source",
          rootId: "main",
          path: "a.ts",
          viewKind: "source",
          name: "a.ts",
          loading: false,
          error: null,
          fileData: null,
          diffData: null,
          commitDiffData: null,
          requestSeq: 1,
        },
        {
          key: "main\0b.ts\0source",
          rootId: "main",
          path: "b.ts",
          viewKind: "source",
          name: "b.ts",
          loading: false,
          error: null,
          fileData: null,
          diffData: null,
          commitDiffData: null,
          requestSeq: 1,
        },
      ];
      store.activeTabKey.value = "main\0a.ts\0source";

      const onQuotePath = vi.fn();
      const onOpenExplorer = vi.fn();
      const stageMounted = mountSetup<{
        onTabContextMenu: (
          event: MouseEvent,
          tab: (typeof store.tabs.value)[number],
          index: number,
        ) => void;
      }>(WorkspaceEditorStage, {
        workspace: store,
        showExternalIdeButton: true,
        canQuoteToChat: true,
        externalIdeLabel: "VS Code",
        onQuotePath,
        onOpenExplorer,
      });

      // Right-clicking inactive tab b.ts keeps a.ts active
      stageMounted.exposed.onTabContextMenu(
        {
          clientX: 120,
          clientY: 40,
          currentTarget: null,
          preventDefault: vi.fn(),
          stopPropagation: vi.fn(),
        } as unknown as MouseEvent,
        store.tabs.value[1]!,
        1,
      );
      expect(ctx.state.open).toBe(true);
      expect(store.activeTabKey.value).toBe("main\0a.ts\0source");

      const quoteAction = ctx.state.items.find(
        (item): item is ContextMenuActionItem =>
          item.kind !== "separator" && item.id === "tab-quote-path",
      )!;
      quoteAction.onSelect();
      expect(onQuotePath).toHaveBeenCalledWith("b.ts");

      const revealAction = ctx.state.items.find(
        (item): item is ContextMenuActionItem =>
          item.kind !== "separator" && item.id === "tab-reveal-in-explorer",
      )!;
      revealAction.onSelect();
      expect(onOpenExplorer).toHaveBeenCalledWith({
        rootId: "main",
        channelId: null,
        relativePath: "b.ts",
      });

      const closeOthersAction = ctx.state.items.find(
        (item): item is ContextMenuActionItem =>
          item.kind !== "separator" && item.id === "tab-close-others",
      )!;
      closeOthersAction.onSelect();
      expect(store.tabs.value.map((tab) => tab.key)).toEqual(["main\0b.ts\0source"]);
      expect(store.activeTabKey.value).toBe("main\0b.ts\0source");
      stageMounted.unmount();

      // Changes list deleted file disables source, external IDE, and reveal
      const onChangeExplorer = vi.fn();
      const onChangeExternal = vi.fn();
      const changesMounted = mountSetup<{
        onChangeFileContextMenu: (
          event: MouseEvent,
          group: (typeof store.rootChanges.value)[number],
          file: (typeof store.rootChanges.value)[number]["files"][number],
        ) => void;
      }>(WorkspaceChangesList, {
        workspace: store,
        showExternalIdeButton: true,
        canQuoteToChat: true,
        onOpenExplorer: onChangeExplorer,
        onOpenExternal: onChangeExternal,
      });

      changesMounted.exposed.onChangeFileContextMenu(
        {
          clientX: 80,
          clientY: 160,
          currentTarget: null,
          preventDefault: vi.fn(),
          stopPropagation: vi.fn(),
        } as unknown as MouseEvent,
        store.rootChanges.value[0]!,
        {
          path: "src/deleted.py",
          oldPath: null,
          status: "D",
          insertions: 0,
          deletions: 10,
        },
      );
      const deletedIds = ctx.state.items.filter(
        (item): item is ContextMenuActionItem => item.kind !== "separator",
      );
      const deletedReveal = deletedIds.find(
        (item) => item.id === "change-file-reveal-in-explorer",
      )!;
      const deletedIde = deletedIds.find((item) => item.id === "change-file-open-external-ide")!;
      const viewHistoryAction = deletedIds.find((item) => item.id === "change-file-view-history")!;
      expect(deletedReveal.disabled).toBe(true);
      expect(deletedIde.disabled).toBe(true);
      deletedReveal.onSelect();
      deletedIde.onSelect();
      viewHistoryAction.onSelect();
      expect(store.gitGraphNavigationRequest.value).toEqual({
        seq: 1,
        rootId: "channel:ch-wb",
        path: "src/deleted.py",
      });
      expect(onChangeExplorer).not.toHaveBeenCalled();
      expect(onChangeExternal).not.toHaveBeenCalled();
      changesMounted.unmount();

      // Markdown view skips context menu when mobile: true and opens selection menu on desktop
      resetContextMenuForTest();
      const mdMobileMounted = mountSetup<{ onContentContextMenu: (event: MouseEvent) => void }>(
        WorkspaceMarkdownView,
        { content: "hello", mobile: true, canViewSource: true, canRefresh: true },
      );
      const preventMobile = vi.fn();
      mdMobileMounted.exposed.onContentContextMenu({
        clientX: 20,
        clientY: 20,
        target: null,
        preventDefault: preventMobile,
        stopPropagation: vi.fn(),
      } as unknown as MouseEvent);
      expect(ctx.state.open).toBe(false);
      expect(preventMobile).not.toHaveBeenCalled();
      mdMobileMounted.unmount();

      const mdDesktopMounted = mountSetup<{ onContentContextMenu: (event: MouseEvent) => void }>(
        WorkspaceMarkdownView,
        {
          content: "hello",
          mobile: false,
          canViewSource: true,
          canRefresh: true,
          canOpenLocalActions: true,
        },
      );
      mdDesktopMounted.exposed.onContentContextMenu({
        clientX: 20,
        clientY: 20,
        target: null,
        preventDefault: vi.fn(),
        stopPropagation: vi.fn(),
      } as unknown as MouseEvent);
      expect(ctx.state.open).toBe(true);
      const mdActions = ctx.state.items.filter(
        (item): item is ContextMenuActionItem => item.kind !== "separator",
      );
      expect(mdActions[0]?.id).toBe("md-copy-selection");
      mdDesktopMounted.unmount();

      // Markdown view normalizes #text/SVGElement targets and ignores selection outside scrollRef
      class MockNode {
        parentElement: MockElement | null;
        constructor(parentElement: MockElement | null = null) {
          this.parentElement = parentElement;
        }
      }
      class MockElement extends MockNode {
        constructor(
          private readonly codeBlock: MockElement | null = null,
          private readonly codeEl: { textContent: string } | null = null,
          parentElement: MockElement | null = null,
        ) {
          super(parentElement);
        }
        closest(selector: string) {
          return selector === ".ws-md-code-block" ? this.codeBlock : null;
        }
        querySelector(selector: string) {
          return selector === "pre > code" ? this.codeEl : null;
        }
        getAttribute() {
          return null;
        }
      }
      vi.stubGlobal("Node", MockNode);
      vi.stubGlobal("Element", MockElement);

      const codeBlock = new MockElement(null, { textContent: "const ok = true;" });
      codeBlock.closest = (selector: string) =>
        selector === ".ws-md-code-block" ? codeBlock : null;
      const svgIcon = new MockElement(codeBlock);
      const textNode = new MockNode(svgIcon);
      const outsideNode = new MockNode();

      vi.stubGlobal("window", {
        matchMedia: () => ({ matches: false }),
        innerWidth: 1280,
        getSelection: () => ({
          toString: () => "stale outside selection",
          anchorNode: outsideNode,
          focusNode: outsideNode,
        }),
      });

      const mdBoundaryMounted = mountSetup<{
        scrollRef: { value: { contains: (node: unknown) => boolean } | null };
        onContentContextMenu: (event: MouseEvent) => void;
      }>(WorkspaceMarkdownView, {
        content: "```ts\nconst ok = true;\n```",
        mobile: false,
        canViewSource: true,
        canRefresh: true,
      });
      mdBoundaryMounted.exposed.scrollRef.value = {
        contains: (node: unknown) => node !== outsideNode,
      };

      resetContextMenuForTest();
      mdBoundaryMounted.exposed.onContentContextMenu({
        clientX: 30,
        clientY: 30,
        target: textNode,
        preventDefault: vi.fn(),
        stopPropagation: vi.fn(),
      } as unknown as MouseEvent);
      expect(ctx.state.open).toBe(true);
      expect(
        ctx.state.items.filter(
          (item): item is ContextMenuActionItem => item.kind !== "separator",
        )[0]?.id,
      ).toBe("md-copy-code");

      resetContextMenuForTest();
      mdBoundaryMounted.exposed.onContentContextMenu({
        clientX: 30,
        clientY: 30,
        target: svgIcon,
        preventDefault: vi.fn(),
        stopPropagation: vi.fn(),
      } as unknown as MouseEvent);
      expect(ctx.state.open).toBe(true);
      expect(
        ctx.state.items.filter(
          (item): item is ContextMenuActionItem => item.kind !== "separator",
        )[0]?.id,
      ).toBe("md-copy-code");
      mdBoundaryMounted.unmount();
    } finally {
      resetContextMenuForTest();
      vi.unstubAllGlobals();
    }
  });

  it("renders commit-file historical snapshots and commit-compare-diff tabs inside WorkspaceEditorStage", async () => {
    const store = createPopulatedStore();
    store.tabs.value = [
      {
        key: "main\0aaaa1111\0src/app.ts\0commit-file",
        rootId: "main",
        path: "src/app.ts",
        viewKind: "commit-file",
        name: "app.ts",
        commitSha: "aaaa111122223333",
        commitShortSha: "aaaa1111",
        loading: false,
        error: null,
        fileData: null,
        diffData: null,
        commitDiffData: null,
        commitFileData: {
          rootId: "main",
          sha: "aaaa111122223333",
          shortSha: "aaaa1111",
          path: "src/app.ts",
          content: "export const snapshot = 1;\n",
          size: 27,
          isBinary: false,
          truncated: false,
          encoding: "utf-8",
          lineEnding: "lf",
          languageHint: "typescript",
        },
        compareDiffData: null,
        requestSeq: 1,
      },
      {
        key: "main\0bbbb2222\0WORKING\0src/app.ts\0commit-compare-diff",
        rootId: "main",
        path: "src/app.ts",
        viewKind: "commit-compare-diff",
        name: "app.ts",
        oldPath: "src/old.ts",
        compareBaseSha: "bbbb222233334444",
        compareBaseShortSha: "bbbb2222",
        compareHeadSha: null,
        compareHeadShortSha: "WORKING",
        compareHeadIsWorking: true,
        loading: false,
        error: null,
        fileData: null,
        diffData: null,
        commitDiffData: null,
        commitFileData: null,
        compareDiffData: {
          rootId: "main",
          baseSha: "bbbb222233334444",
          headSha: null,
          headIsWorking: true,
          path: "src/app.ts",
          oldPath: "src/old.ts",
          status: "R",
          languageHint: "typescript",
          originalExists: true,
          modifiedExists: true,
          originalContent: "const a = 1;\n",
          modifiedContent: "const a = 2;\n",
          isBinary: false,
          truncated: false,
          unifiedDiff: "@@ -1 +1 @@\n-const a = 1;\n+const a = 2;\n",
        },
        requestSeq: 1,
      },
    ];
    store.activeTabKey.value = store.tabs.value[0]!.key;

    const snapshotHtml = await renderToString(
      createSSRApp({ render: () => h(WorkspaceEditorStage, { workspace: store }) }),
    );
    expect(snapshotHtml).toContain('data-view-kind="commit-file"');
    expect(snapshotHtml).toContain('data-testid="ws-commit-file-subbar"');
    expect(snapshotHtml).toContain("aaaa1111 · Read-only snapshot");
    expect(snapshotHtml).toContain('data-testid="ws-commit-file-view-working"');
    expect(snapshotHtml).toContain("TypeScript");
    expect(snapshotHtml).toContain("UTF-8");

    store.activeTabKey.value = store.tabs.value[1]!.key;
    const compareDiffHtml = await renderToString(
      createSSRApp({ render: () => h(WorkspaceEditorStage, { workspace: store }) }),
    );
    expect(compareDiffHtml).toContain('data-view-kind="commit-compare-diff"');
    expect(compareDiffHtml).toContain('data-testid="ws-compare-diff-meta"');
    expect(compareDiffHtml).toContain("bbbb2222 → Working Tree");
    expect(compareDiffHtml).toContain("Base (bbbb2222)");
    expect(compareDiffHtml).toContain("Working Tree");
    expect(compareDiffHtml).toContain("src/old.ts → src/app.ts");

    // Stash diff tab renders stash@{N} badge and Base (<parentShort>) -> stash@{N} labels
    store.tabs.value.push({
      key: "main\0stash@0\0src/stashed.ts\0stash-diff",
      rootId: "main",
      path: "src/stashed.ts",
      viewKind: "stash-diff",
      name: "stashed.ts",
      oldPath: "src/before.ts",
      stashIndex: 0,
      stashSelector: "stash@{0}",
      loading: false,
      error: null,
      fileData: null,
      diffData: null,
      commitDiffData: null,
      commitFileData: null,
      compareDiffData: null,
      stashDiffData: {
        rootId: "main",
        index: 0,
        selector: "stash@{0}",
        sha: "eeee111122223333444455556666777788889999",
        parentSha: "cccc333344445555666677778888999900001111",
        path: "src/stashed.ts",
        oldPath: "src/before.ts",
        status: "R",
        languageHint: "typescript",
        originalExists: true,
        modifiedExists: true,
        originalContent: "const a = 1;\n",
        modifiedContent: "const a = 3;\n",
        isBinary: false,
        truncated: false,
        unifiedDiff: "@@ -1 +1 @@\n-const a = 1;\n+const a = 3;\n",
      },
      requestSeq: 1,
    });
    store.activeTabKey.value = store.tabs.value[2]!.key;

    const stashDiffHtml = await renderToString(
      createSSRApp({ render: () => h(WorkspaceEditorStage, { workspace: store }) }),
    );
    expect(stashDiffHtml).toContain('data-view-kind="stash-diff"');
    expect(stashDiffHtml).toContain('data-testid="ws-stash-diff-meta"');
    expect(stashDiffHtml).toContain("cccc3333 → stash@{0}");
    expect(stashDiffHtml).toContain("Base (cccc3333)");
    expect(stashDiffHtml).toContain("stashed.ts (stash@{0})");
    expect(stashDiffHtml).toContain("src/before.ts → src/stashed.ts");
  });
});
