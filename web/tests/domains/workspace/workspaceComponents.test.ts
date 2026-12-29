import { describe, expect, it, vi } from "vitest";
import { createSSRApp, h } from "vue";
import { renderToString } from "vue/server-renderer";

import { ApiClientError } from "@/services/api";
import WorkspaceDiffView from "@/domains/workspace/WorkspaceDiffView.vue";
import WorkspaceEditorStage from "@/domains/workspace/WorkspaceEditorStage.vue";
import WorkspaceMarkdownView from "@/domains/workspace/WorkspaceMarkdownView.vue";
import WorkspaceMultiRootSidebar from "@/domains/workspace/WorkspaceMultiRootSidebar.vue";
import {
  MONACO_THEME_DARK,
  MONACO_THEME_LIGHT,
  buildMonacoThemeDefinitions,
  createReadOnlyDiffOptions,
  createReadOnlyEditorOptions,
  resolveMonacoThemeName,
} from "@/domains/workspace/monacoLoader";
import { useWorkspaceMultiRoot } from "@/domains/workspace/useWorkspaceMultiRoot";
import { WORKSPACE_I18N_KEYS } from "@/domains/workspace/workspaceI18n";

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
    const html = await renderToString(
      createSSRApp({ render: () => h(WorkspaceMultiRootSidebar, { workspace: store }) }),
    );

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
});
