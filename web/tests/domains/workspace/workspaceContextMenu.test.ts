import { describe, expect, it, vi } from "vitest";

import type { ContextMenuActionItem, ContextMenuItem } from "@/services/contextMenu";
import {
  buildWorkspaceChangeFileContextMenuItems,
  buildWorkspaceChangeRootContextMenuItems,
  buildWorkspaceDirContextMenuItems,
  buildWorkspaceFileContextMenuItems,
  buildWorkspaceMarkdownContextMenuItems,
  buildWorkspaceRootContextMenuItems,
  buildWorkspaceTabContextMenuItems,
  copyWorkspaceText,
  formatWorkspaceCommitReference,
  formatWorkspacePathReference,
  isDeletedChangeStatus,
} from "@/domains/workspace/workspaceContextMenu";
import * as clipboardModule from "@/utils/clipboard";
import type { WorkspaceTranslateFn } from "@/domains/workspace/workspaceI18n";

const passthroughTranslate: WorkspaceTranslateFn = (key) => key;

function actionItems(items: readonly ContextMenuItem[]): ContextMenuActionItem[] {
  return items.filter((item): item is ContextMenuActionItem => item.kind !== "separator");
}

function findAction(items: readonly ContextMenuItem[], id: string): ContextMenuActionItem {
  const found = actionItems(items).find((item) => item.id === id);
  expect(found, `missing menu item ${id}`).toBeDefined();
  return found!;
}

const READONLY_FORBIDDEN_PATTERN =
  /\b(create|new|rename|delete|remove|save|stage|commit|revert)\b/i;

function assertReadOnlyMenu(items: readonly ContextMenuItem[]): void {
  for (const item of actionItems(items)) {
    expect(item.id).not.toMatch(READONLY_FORBIDDEN_PATTERN);
    expect(item.label).not.toMatch(READONLY_FORBIDDEN_PATTERN);
  }
}

describe("workspaceContextMenu", () => {
  it("formats relative workspace paths as inline code references", () => {
    expect(formatWorkspacePathReference("src/main.rs")).toBe("`src/main.rs`");
    expect(formatWorkspacePathReference("./src\\my file.ts/")).toBe("`src/my file.ts`");
    expect(formatWorkspacePathReference("/docs/guide.md")).toBe("`docs/guide.md`");
    expect(formatWorkspacePathReference("   ")).toBe("");
    expect(formatWorkspacePathReference("dir/a`b.md")).toBe("`` dir/a`b.md ``");
    expect(formatWorkspacePathReference("src/main.rs:42")).toBe("`src/main.rs:42`");
    expect(formatWorkspacePathReference("./src\\main.rs#L10-L20")).toBe("`src/main.rs#L10-L20`");
    expect(formatWorkspacePathReference("/docs/a`b.md:7")).toBe("`` docs/a`b.md:7 ``");
  });

  it("formats commit references safely for chat quoting", () => {
    expect(
      formatWorkspaceCommitReference({
        shortSha: "86e3bdfd",
        subject: "feat(git-graph): add stash workflow",
      }),
    ).toBe("`86e3bdfd` feat(git-graph): add stash workflow");

    // Collapses multiline whitespace and trims
    expect(
      formatWorkspaceCommitReference({
        shortSha: "  a1b2c3d4 ",
        subject: "  fix:\n  collapse   spaces \t here  ",
      }),
    ).toBe("`a1b2c3d4` fix: collapse spaces here");

    // Truncates overly long subjects to 120 chars + ellipsis
    const longSubject = "a".repeat(150);
    const formattedLong = formatWorkspaceCommitReference({
      shortSha: "12345678",
      subject: longSubject,
    });
    expect(formattedLong).toBe(`\`12345678\` ${"a".repeat(120)}…`);

    // Handles empty subject, blank sha, and backticks in sha safely
    expect(formatWorkspaceCommitReference({ shortSha: "deadbeef", subject: "   " })).toBe(
      "`deadbeef`",
    );
    expect(formatWorkspaceCommitReference({ shortSha: "   ", subject: "ignored" })).toBe("");
    expect(formatWorkspaceCommitReference({ shortSha: "ab`cd", subject: "rare" })).toBe(
      "`` ab`cd `` rare",
    );
  });

  it("identifies deleted git statuses accurately", () => {
    expect(isDeletedChangeStatus("D")).toBe(true);
    expect(isDeletedChangeStatus("d")).toBe(true);
    expect(isDeletedChangeStatus("deleted")).toBe(true);
    expect(isDeletedChangeStatus("M")).toBe(false);
    expect(isDeletedChangeStatus("A")).toBe(false);
    expect(isDeletedChangeStatus("??")).toBe(false);
    expect(isDeletedChangeStatus(null)).toBe(false);
  });

  it("builds tab context menu with batch close guards, preview/source toggles, deleted diff disablement, and local gating", () => {
    const callbacks = {
      onClose: vi.fn(),
      onCloseOthers: vi.fn(),
      onCloseRight: vi.fn(),
      onCloseAll: vi.fn(),
      onRefresh: vi.fn(),
      onViewSource: vi.fn(),
      onOpenPreview: vi.fn(),
      onViewSourceFile: vi.fn(),
      onCopyRelativePath: vi.fn(),
      onQuotePath: vi.fn(),
      onOpenExternalIde: vi.fn(),
      onRevealInExplorer: vi.fn(),
    };

    // Single markdown preview tab with local actions disabled and quote disabled (archived channel)
    const singlePreview = buildWorkspaceTabContextMenuItems({
      tab: {
        key: "main\0README.md\0preview",
        path: "README.md",
        viewKind: "preview",
        loading: false,
        error: null,
        diffData: null,
      },
      tabIndex: 0,
      tabCount: 1,
      canQuoteToChat: false,
      canOpenLocalActions: false,
      translate: passthroughTranslate,
      ...callbacks,
    });
    assertReadOnlyMenu(singlePreview);
    expect(findAction(singlePreview, "tab-close-others").disabled).toBe(true);
    expect(findAction(singlePreview, "tab-close-right").disabled).toBe(true);
    expect(findAction(singlePreview, "tab-view-source").disabled).toBe(false);
    expect(findAction(singlePreview, "tab-quote-path").disabled).toBe(true);
    expect(actionItems(singlePreview).some((item) => item.id === "tab-open-external-ide")).toBe(
      false,
    );
    expect(actionItems(singlePreview).some((item) => item.id === "tab-reveal-in-explorer")).toBe(
      false,
    );

    // Markdown source tab at index 0 of 3 enables close-others, close-right, and open-preview
    const mdSource = buildWorkspaceTabContextMenuItems({
      tab: {
        key: "main\0README.md\0source",
        path: "README.md",
        viewKind: "source",
        loading: true,
        error: null,
        diffData: null,
      },
      tabIndex: 0,
      tabCount: 3,
      canQuoteToChat: true,
      canOpenLocalActions: true,
      externalIdeLabel: "VS Code",
      translate: passthroughTranslate,
      ...callbacks,
    });
    expect(findAction(mdSource, "tab-close-others").disabled).toBe(false);
    expect(findAction(mdSource, "tab-close-right").disabled).toBe(false);
    expect(findAction(mdSource, "tab-refresh").disabled).toBe(true);
    expect(findAction(mdSource, "tab-open-preview").label).toBe("Open preview");
    expect(findAction(mdSource, "tab-open-external-ide").label).toBe("VS Code");
    expect(findAction(mdSource, "tab-reveal-in-explorer").disabled).toBe(false);

    // Deleted diff tab disables view source file, external IDE, and reveal in explorer
    const deletedDiff = buildWorkspaceTabContextMenuItems({
      tab: {
        key: "main\0old.ts\0diff",
        path: "old.ts",
        viewKind: "diff",
        loading: false,
        error: null,
        diffData: {
          rootId: "main",
          path: "old.ts",
          oldPath: null,
          status: "D",
          languageHint: "typescript",
          originalExists: true,
          modifiedExists: false,
          originalContent: "a",
          modifiedContent: "",
          isBinary: false,
          truncated: false,
          unifiedDiff: "",
        },
      },
      tabIndex: 1,
      tabCount: 2,
      canQuoteToChat: true,
      canOpenLocalActions: true,
      translate: passthroughTranslate,
      ...callbacks,
    });
    expect(findAction(deletedDiff, "tab-close-right").disabled).toBe(true);
    expect(findAction(deletedDiff, "tab-view-source-file").disabled).toBe(true);
    expect(findAction(deletedDiff, "tab-open-external-ide").disabled).toBe(true);
    expect(findAction(deletedDiff, "tab-reveal-in-explorer").disabled).toBe(true);
  });

  it("builds root and subdirectory context menus with local gating", () => {
    const rootRemote = buildWorkspaceRootContextMenuItems({
      canOpenLocalActions: false,
      translate: passthroughTranslate,
      onRefreshRoot: vi.fn(),
      onCollapseSubdirs: vi.fn(),
      onCopyDirPath: vi.fn(),
      onOpenExternalIde: vi.fn(),
      onOpenInExplorer: vi.fn(),
      onOpenInTerminal: vi.fn(),
    });
    assertReadOnlyMenu(rootRemote);
    expect(actionItems(rootRemote).map((item) => item.id)).toEqual([
      "root-refresh",
      "root-collapse-subdirs",
      "root-copy-dir-path",
    ]);

    const rootLocal = buildWorkspaceRootContextMenuItems({
      canOpenLocalActions: true,
      externalIdeLabel: "Cursor",
      translate: passthroughTranslate,
      onRefreshRoot: vi.fn(),
      onCollapseSubdirs: vi.fn(),
      onCopyDirPath: vi.fn(),
      onOpenExternalIde: vi.fn(),
      onOpenInExplorer: vi.fn(),
      onOpenInTerminal: vi.fn(),
    });
    expect(actionItems(rootLocal).map((item) => item.id)).toEqual([
      "root-refresh",
      "root-collapse-subdirs",
      "root-copy-dir-path",
      "root-open-external-ide",
      "root-open-in-explorer",
      "root-open-in-terminal",
    ]);
    expect(findAction(rootLocal, "root-open-external-ide").label).toBe("Cursor");

    const dirLocal = buildWorkspaceDirContextMenuItems({
      canOpenLocalActions: true,
      translate: passthroughTranslate,
      onRefreshDir: vi.fn(),
      onCopyRelativePath: vi.fn(),
      onOpenInExplorer: vi.fn(),
      onOpenInTerminal: vi.fn(),
    });
    assertReadOnlyMenu(dirLocal);
    expect(actionItems(dirLocal).map((item) => item.id)).toEqual([
      "dir-refresh",
      "dir-copy-relative-path",
      "dir-open-in-explorer",
      "dir-open-in-terminal",
    ]);

    const dirRemote = buildWorkspaceDirContextMenuItems({
      canOpenLocalActions: false,
      translate: passthroughTranslate,
      onRefreshDir: vi.fn(),
      onCopyRelativePath: vi.fn(),
      onOpenInExplorer: vi.fn(),
      onOpenInTerminal: vi.fn(),
    });
    expect(actionItems(dirRemote).map((item) => item.id)).toEqual([
      "dir-refresh",
      "dir-copy-relative-path",
    ]);
  });

  it("builds file/search and git change menus respecting previewability, git status, and deletion", () => {
    const mdChangedFile = buildWorkspaceFileContextMenuItems({
      path: "docs/plan.md",
      changeStatus: "M",
      canQuoteToChat: true,
      canOpenLocalActions: true,
      translate: passthroughTranslate,
      onOpen: vi.fn(),
      onOpenPreview: vi.fn(),
      onOpenSource: vi.fn(),
      onOpenDiff: vi.fn(),
      onCopyRelativePath: vi.fn(),
      onCopyFileName: vi.fn(),
      onQuotePath: vi.fn(),
      onOpenExternalIde: vi.fn(),
      onRevealInExplorer: vi.fn(),
    });
    assertReadOnlyMenu(mdChangedFile);
    expect(actionItems(mdChangedFile).map((item) => item.id)).toEqual([
      "file-open-preview",
      "file-view-source",
      "file-view-diff",
      "file-copy-relative-path",
      "file-copy-name",
      "file-quote-path",
      "file-open-external-ide",
      "file-reveal-in-explorer",
    ]);

    const plainCleanFile = buildWorkspaceFileContextMenuItems({
      path: "src/main.rs",
      changeStatus: null,
      canQuoteToChat: false,
      canOpenLocalActions: false,
      translate: passthroughTranslate,
      onOpen: vi.fn(),
      onCopyRelativePath: vi.fn(),
      onCopyFileName: vi.fn(),
      onQuotePath: vi.fn(),
      onOpenExternalIde: vi.fn(),
      onRevealInExplorer: vi.fn(),
    });
    expect(actionItems(plainCleanFile).map((item) => item.id)).toEqual([
      "file-open",
      "file-copy-relative-path",
      "file-copy-name",
      "file-quote-path",
    ]);
    expect(findAction(plainCleanFile, "file-quote-path").disabled).toBe(true);

    const deletedChangeFile = buildWorkspaceChangeFileContextMenuItems({
      status: "D",
      canQuoteToChat: true,
      canOpenLocalActions: true,
      translate: passthroughTranslate,
      onOpenDiff: vi.fn(),
      onViewSourceFile: vi.fn(),
      onCopyRelativePath: vi.fn(),
      onQuotePath: vi.fn(),
      onOpenExternalIde: vi.fn(),
      onRevealInExplorer: vi.fn(),
    });
    assertReadOnlyMenu(deletedChangeFile);
    expect(findAction(deletedChangeFile, "change-file-view-diff").disabled).toBeUndefined();
    expect(findAction(deletedChangeFile, "change-file-view-source").disabled).toBe(true);
    expect(findAction(deletedChangeFile, "change-file-open-external-ide").disabled).toBe(true);
    expect(findAction(deletedChangeFile, "change-file-reveal-in-explorer").disabled).toBe(true);

    const modifiedChangeFile = buildWorkspaceChangeFileContextMenuItems({
      status: "M",
      canQuoteToChat: false,
      canOpenLocalActions: true,
      translate: passthroughTranslate,
      onOpenDiff: vi.fn(),
      onViewSourceFile: vi.fn(),
      onCopyRelativePath: vi.fn(),
      onQuotePath: vi.fn(),
      onOpenExternalIde: vi.fn(),
      onRevealInExplorer: vi.fn(),
    });
    expect(findAction(modifiedChangeFile, "change-file-view-source").disabled).toBe(false);
    expect(findAction(modifiedChangeFile, "change-file-quote-path").disabled).toBe(true);
    expect(findAction(modifiedChangeFile, "change-file-open-external-ide").disabled).toBe(false);
    expect(findAction(modifiedChangeFile, "change-file-reveal-in-explorer").disabled).toBe(false);

    const changeRootLocal = buildWorkspaceChangeRootContextMenuItems({
      canOpenLocalActions: true,
      translate: passthroughTranslate,
      onRefreshChanges: vi.fn(),
      onOpenExternalIde: vi.fn(),
      onOpenInExplorer: vi.fn(),
      onOpenInTerminal: vi.fn(),
    });
    assertReadOnlyMenu(changeRootLocal);
    expect(actionItems(changeRootLocal).map((item) => item.id)).toEqual([
      "change-root-refresh",
      "change-root-open-external-ide",
      "change-root-open-in-explorer",
      "change-root-open-in-terminal",
    ]);
  });

  it("prioritizes selection, code block, and image actions in markdown preview menu and supports custom translate", () => {
    const base = {
      canViewSource: true,
      canRefresh: true,
      canOpenLocalActions: true,
      translate: passthroughTranslate,
      onCopySelection: vi.fn(),
      onCopyCode: vi.fn(),
      onPreviewImage: vi.fn(),
      onCopyImageUrl: vi.fn(),
      onViewSource: vi.fn(),
      onRefresh: vi.fn(),
      onOpenExternalIde: vi.fn(),
    };

    const selectionMenu = buildWorkspaceMarkdownContextMenuItems({
      ...base,
      selectedText: "hello",
      codeText: "const a = 1;",
      imageSrc: "https://example.com/a.png",
    });
    assertReadOnlyMenu(selectionMenu);
    expect(actionItems(selectionMenu)[0]?.id).toBe("md-copy-selection");

    const codeMenu = buildWorkspaceMarkdownContextMenuItems({
      ...base,
      selectedText: "   ",
      codeText: "const a = 1;",
      imageSrc: null,
    });
    expect(actionItems(codeMenu)[0]?.id).toBe("md-copy-code");

    const imageMenu = buildWorkspaceMarkdownContextMenuItems({
      ...base,
      selectedText: "",
      codeText: null,
      imageSrc: "https://example.com/a.png",
    });
    expect(
      actionItems(imageMenu)
        .slice(0, 2)
        .map((item) => item.id),
    ).toEqual(["md-preview-image", "md-copy-image-url"]);

    const blankMenu = buildWorkspaceMarkdownContextMenuItems({
      ...base,
      canOpenLocalActions: false,
      translate: (key) => (key === "workspace.contextMenu.viewSource" ? "查看源码" : key),
    });
    expect(actionItems(blankMenu).map((item) => item.id)).toEqual(["md-view-source", "md-refresh"]);
    expect(findAction(blankMenu, "md-view-source").label).toBe("查看源码");
  });

  it("swallows clipboard rejections in copyWorkspaceText", async () => {
    const spy = vi.spyOn(clipboardModule, "copyText").mockRejectedValueOnce(new Error("denied"));
    try {
      await expect(copyWorkspaceText("src/main.rs")).resolves.toBeUndefined();
      expect(spy).toHaveBeenCalledWith("src/main.rs");
    } finally {
      spy.mockRestore();
    }
  });
});
