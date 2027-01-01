import { getCurrentInstance, inject } from "vue";
import type { InjectionKey } from "vue";

export type WorkspaceTranslateFn = (key: string, params?: Record<string, unknown>) => string;

export const WORKSPACE_TRANSLATE_KEY: InjectionKey<WorkspaceTranslateFn> =
  Symbol("workspace-translate");

export const WORKSPACE_DEFAULT_MESSAGES = {
  "workspace.sidebar.title": "Files",
  "workspace.sidebar.toggleChanges": "Show uncommitted changes",
  "workspace.sidebar.toggleFiles": "Back to file tree",
  "workspace.sidebar.refresh": "Refresh workspace",
  "workspace.sidebar.searchPlaceholder": "Search files across roots...",
  "workspace.sidebar.clearSearch": "Clear search",
  "workspace.sidebar.searchLoading": "Searching files...",
  "workspace.sidebar.searchEmpty": "No matching files found.",
  "workspace.sidebar.searchError": "Failed to search workspace files.",
  "workspace.sidebar.searchTruncated": "Showing first {count} matches.",
  "workspace.sidebar.rootsLoading": "Loading workspace roots...",
  "workspace.sidebar.rootsEmpty": "No workspace directories available.",
  "workspace.sidebar.rootsError": "Failed to load workspace roots.",
  "workspace.sidebar.retry": "Retry",
  "workspace.sidebar.treeLoading": "Loading directory...",
  "workspace.sidebar.treeEmpty": "Empty directory",
  "workspace.sidebar.treeError": "Failed to load directory.",
  "workspace.sidebar.treeTruncated": "Directory listing truncated.",
  "workspace.sidebar.changesLoading": "Loading changes...",
  "workspace.sidebar.changesError": "Failed to load Git changes.",
  "workspace.sidebar.changesEmptyTitle": "No uncommitted changes",
  "workspace.sidebar.changesEmptyHint": "Main workspace and all active worktrees match HEAD.",
  "workspace.sidebar.changesTruncated": "Change list truncated.",
  "workspace.sidebar.nonGitRepoTitle": "Not a Git repository",
  "workspace.sidebar.nonGitRepoHint":
    "Git changes are unavailable for this root. Switch back to files to browse read-only.",
  "workspace.sidebar.rootMainBadge": "Main",
  "workspace.sidebar.rootWorktreeBadge": "WT",
  "workspace.sidebar.rootChangesCount": "{count} changes",
  "workspace.sidebar.rootDirectoryLabel": "Root directory",
  "workspace.stage.emptyTitle": "Read-only file workbench",
  "workspace.stage.emptyHint":
    "Select a file or uncommitted change on the left to inspect it here.",
  "workspace.stage.tabPreviewPrefix": "Preview {name}",
  "workspace.stage.tabDiffSuffix": "{name} (Diff)",
  "workspace.stage.closeTab": "Close {title}",
  "workspace.stage.closeCurrentTab": "Close tab",
  "workspace.stage.markdownBadge": "Markdown preview",
  "workspace.stage.readonlyBadge": "Read-only",
  "workspace.stage.viewSource": "View source",
  "workspace.stage.openPreview": "Open preview",
  "workspace.stage.viewSourceFile": "View source file",
  "workspace.stage.refresh": "Refresh",
  "workspace.stage.openExternalIde": "Open in external IDE",
  "workspace.stage.diffSideBySide": "Side by side",
  "workspace.stage.diffInline": "Inline",
  "workspace.stage.diffPrevChange": "Previous change",
  "workspace.stage.diffNextChange": "Next change",
  "workspace.stage.diffOriginalLabel": "Original · HEAD",
  "workspace.stage.diffModifiedLabel": "Working Tree",
  "workspace.stage.diffHunkCounter": "{current} / {total}",
  "workspace.stage.diffEmpty": "No line differences",
  "workspace.stage.loadingFile": "Loading file...",
  "workspace.stage.loadingDiff": "Loading diff...",
  "workspace.stage.loadingEditor": "Loading editor...",
  "workspace.stage.loadFileError": "Failed to load file content.",
  "workspace.stage.fileNotFoundError": "File does not exist or is outside the current workspace.",
  "workspace.stage.loadDiffError": "Failed to load diff content.",
  "workspace.stage.loadEditorError": "Failed to load code viewer.",
  "workspace.stage.binaryTitle": "Cannot preview this file as text",
  "workspace.stage.binaryHint": "Binary file ({size}). Open it in an external application.",
  "workspace.stage.truncatedTitle": "File exceeds inline preview limit",
  "workspace.stage.truncatedHint":
    "This file is larger than the read-only text limit ({size}). Open it in an external IDE to inspect the full content.",
  "workspace.stage.diffBinaryHint": "Binary file diff cannot be displayed inline.",
  "workspace.stage.diffTruncatedHint": "Diff content exceeded size limit and was truncated.",
  "workspace.stage.imageLoadError": "Failed to load image preview.",
  "workspace.stage.imageLoadErrorHint":
    "The image may be unavailable or exceed the preview limit. Try refreshing or opening it externally.",
  "workspace.stage.statusPreview": "Markdown preview · Read-only",
  "workspace.stage.statusSource": "Monaco · Read-only",
  "workspace.stage.statusDiff": "Monaco DiffEditor · Read-only",
  "workspace.stage.statusRoot": "Root: {root}",
  "workspace.stage.statusReadonlyMode": "Read-only mode",
  "workspace.stage.statusChanges": "{current} / {total} changes",
  "workspace.markdown.copyCode": "Copy",
  "workspace.markdown.copiedCode": "Copied",
  "workspace.markdown.empty": "This Markdown file is empty.",
  "workspace.link.notFound": "File not found in workspace: {path}",
  "workspace.link.multipleMatches": "Multiple matching files found. Select one from the list.",
  "workspace.link.openFailed": "Failed to open file: {path}",
  "workspace.mobile.rootPickerTitle": "Select workspace",
  "workspace.mobile.openSearch": "Search files",
  "workspace.mobile.closeSearch": "Close search",
  "workspace.mobile.searchMatchesCount": "{count} matches",
  "workspace.mobile.parentDir": "Parent directory",
  "workspace.mobile.back": "Back",
  "workspace.mobile.fromChat": "From chat",
  "workspace.mobile.fromChatLine": "From chat · Line {line}",
  "workspace.mobile.wordWrapOn": "Enable word wrap",
  "workspace.mobile.wordWrapOff": "Disable word wrap",
  "workspace.mobile.copyContent": "Copy content",
  "workspace.mobile.copiedContent": "Copied",
  "workspace.mobile.binaryHint": "Binary file ({size}). Text preview is not available on mobile.",
  "workspace.mobile.truncatedHint":
    "This file exceeds the read-only text limit ({size}). Inspect it on desktop for the full content.",
  "workspace.mobile.diffHeaderSubtitle": "vs HEAD · {sha}",
  "workspace.mobile.diffHeaderNoHead": "vs HEAD",
  "workspace.mobile.inlineDiffLabel": "Inline Diff",
  "workspace.mobile.viewImageFullscreen": "View image fullscreen",
  "workspace.contextMenu.tabLabel": "Tab actions",
  "workspace.contextMenu.rootLabel": "Root directory actions",
  "workspace.contextMenu.dirLabel": "Directory actions",
  "workspace.contextMenu.fileLabel": "File actions",
  "workspace.contextMenu.changeRootLabel": "Change group actions",
  "workspace.contextMenu.changeFileLabel": "Changed file actions",
  "workspace.contextMenu.markdownLabel": "Markdown preview actions",
  "workspace.contextMenu.close": "Close",
  "workspace.contextMenu.closeOthers": "Close other tabs",
  "workspace.contextMenu.closeRight": "Close tabs to the right",
  "workspace.contextMenu.closeAll": "Close all tabs",
  "workspace.contextMenu.refresh": "Refresh",
  "workspace.contextMenu.refreshRoot": "Refresh root",
  "workspace.contextMenu.refreshDir": "Refresh directory",
  "workspace.contextMenu.refreshChanges": "Refresh changes",
  "workspace.contextMenu.collapseSubdirs": "Collapse subdirectories",
  "workspace.contextMenu.open": "Open",
  "workspace.contextMenu.openPreview": "Open preview",
  "workspace.contextMenu.viewSource": "View source",
  "workspace.contextMenu.viewSourceFile": "View source file",
  "workspace.contextMenu.viewDiff": "View diff",
  "workspace.contextMenu.copyRelativePath": "Copy relative path",
  "workspace.contextMenu.copyDirPath": "Copy directory path",
  "workspace.contextMenu.copyFileName": "Copy file name",
  "workspace.contextMenu.copySelection": "Copy selection",
  "workspace.contextMenu.copyCode": "Copy code",
  "workspace.contextMenu.copyImageUrl": "Copy image URL",
  "workspace.contextMenu.previewImage": "View full image",
  "workspace.contextMenu.quotePath": "Quote path in chat",
  "workspace.contextMenu.openExternalIde": "Open in external IDE",
  "workspace.contextMenu.revealInExplorer": "Reveal in file explorer",
  "workspace.contextMenu.openInExplorer": "Open in file explorer",
  "workspace.contextMenu.openInTerminal": "Open in terminal",
  "workspace.monaco.copyPathAndLine": "Copy path and line",
  "workspace.monaco.quoteLocation": "Quote location in chat",
  "workspace.monaco.openExternalIdeAtLine": "Open current line in external IDE",
} as const satisfies Record<string, string>;

export type WorkspaceI18nKey = keyof typeof WORKSPACE_DEFAULT_MESSAGES;

export const WORKSPACE_I18N_KEYS = Object.keys(WORKSPACE_DEFAULT_MESSAGES) as WorkspaceI18nKey[];

function interpolate(template: string, params?: Record<string, unknown>): string {
  if (!params) {
    return template;
  }
  return template.replace(/\{(\w+)\}/g, (match, name: string) => {
    const value = params[name];
    return value === undefined || value === null ? match : String(value);
  });
}

export function resolveWorkspaceFallback(key: string, params?: Record<string, unknown>): string {
  const template =
    key in WORKSPACE_DEFAULT_MESSAGES ? WORKSPACE_DEFAULT_MESSAGES[key as WorkspaceI18nKey] : key;
  return interpolate(template, params);
}

export function useWorkspaceText(): WorkspaceTranslateFn {
  const injected = inject(WORKSPACE_TRANSLATE_KEY, null);
  const instance = getCurrentInstance();

  return (key: string, params?: Record<string, unknown>): string => {
    if (injected) {
      const result = injected(key, params);
      if (result && result !== key) {
        return result;
      }
    }

    const globalProps = instance?.appContext.config.globalProperties as
      | {
          $t?: (k: string, p?: Record<string, unknown>) => string;
          $te?: (k: string) => boolean;
        }
      | undefined;
    if (typeof globalProps?.$te === "function" && typeof globalProps.$t === "function") {
      if (globalProps.$te(key)) {
        return params ? globalProps.$t(key, params) : globalProps.$t(key);
      }
    }

    return resolveWorkspaceFallback(key, params);
  };
}
