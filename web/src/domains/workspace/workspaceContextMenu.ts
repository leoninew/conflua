import type { ContextMenuItem } from "@/services/contextMenu";
import { copyText } from "@/utils/clipboard";
import type { WorkspaceTab } from "./useWorkspaceMultiRoot";
import {
  resolveWorkspaceFallback,
  type WorkspaceI18nKey,
  type WorkspaceTranslateFn,
} from "./workspaceI18n";
import {
  fileBaseName,
  formatStatusLetter,
  isPreviewablePath,
  normalizeRelativePath,
} from "./workspacePaths";

export interface WorkspaceLocalTargetPayload {
  rootId: string;
  channelId: string | null;
  relativePath?: string | null;
}

export type WorkspaceDesktopOpenErrorKey =
  | "externalEditor.unavailable"
  | "desktopShell.openTerminalUnavailable"
  | "desktopShell.openPathMissing"
  | "desktopShell.openFailed";

export function resolveDesktopOpenErrorKey(result: {
  status: string;
  code?: string;
}): WorkspaceDesktopOpenErrorKey {
  if (result.status === "unsupported" && result.code === "editor_unavailable") {
    return "externalEditor.unavailable";
  }
  if (result.status === "unsupported" && result.code === "terminal_unavailable") {
    return "desktopShell.openTerminalUnavailable";
  }
  if (result.status === "missing_path" || result.status === "not_found") {
    return "desktopShell.openPathMissing";
  }
  return "desktopShell.openFailed";
}

function menuText(
  translate: WorkspaceTranslateFn,
  key: WorkspaceI18nKey,
  params?: Record<string, unknown>,
): string {
  const translated = translate(key, params);
  if (translated && translated !== key) {
    return translated;
  }
  return resolveWorkspaceFallback(key, params);
}

export function isDeletedChangeStatus(status: string | null | undefined): boolean {
  if (!status) {
    return false;
  }
  return formatStatusLetter(status) === "D";
}

/**
 * Formats a workspace relative path as an inline code span so chat message
 * markdown rendering recognizes it as a clickable file reference link.
 */
export function formatWorkspacePathReference(rawPath: string): string {
  const normalized = normalizeRelativePath(rawPath.trim()).replace(/\/+$/, "");
  if (!normalized) {
    return "";
  }
  if (normalized.includes("`")) {
    const runs = normalized.match(/`+/g) ?? [""];
    const longest = Math.max(...runs.map((run) => run.length));
    const fence = "`".repeat(longest + 1);
    return `${fence} ${normalized} ${fence}`;
  }
  return `\`${normalized}\``;
}

const COMMIT_REFERENCE_SUBJECT_MAX_LENGTH = 120;

/**
 * Formats a Git commit reference for inserting into the chat composer without
 * colliding with workspace file reference links.
 */
export function formatWorkspaceCommitReference(commit: {
  shortSha: string;
  subject?: string | null;
}): string {
  const sha = commit.shortSha.trim();
  if (!sha) {
    return "";
  }
  let shaCode: string;
  if (sha.includes("`")) {
    const runs = sha.match(/`+/g) ?? [""];
    const longest = Math.max(...runs.map((run) => run.length));
    const fence = "`".repeat(longest + 1);
    shaCode = `${fence} ${sha} ${fence}`;
  } else {
    shaCode = `\`${sha}\``;
  }
  const collapsed = (commit.subject ?? "").replace(/\s+/g, " ").trim();
  if (!collapsed) {
    return shaCode;
  }
  const summary =
    collapsed.length > COMMIT_REFERENCE_SUBJECT_MAX_LENGTH
      ? `${collapsed.slice(0, COMMIT_REFERENCE_SUBJECT_MAX_LENGTH).trimEnd()}…`
      : collapsed;
  return `${shaCode} ${summary}`;
}

export interface BuildWorkspaceTabContextMenuParams {
  tab: Pick<WorkspaceTab, "key" | "path" | "viewKind" | "loading" | "error" | "diffData"> &
    Partial<Pick<WorkspaceTab, "commitDiffData" | "compareDiffData" | "stashDiffData">>;
  tabIndex: number;
  tabCount: number;
  canQuoteToChat: boolean;
  canOpenLocalActions: boolean;
  externalIdeLabel?: string;
  translate: WorkspaceTranslateFn;
  onClose: () => void;
  onCloseOthers: () => void;
  onCloseRight: () => void;
  onCloseAll: () => void;
  onRefresh: () => void | Promise<void>;
  onViewSource?: () => void;
  onOpenPreview?: () => void;
  onViewSourceFile?: () => void;
  onCopyRelativePath: () => void | Promise<void>;
  onQuotePath: () => void;
  onOpenExternalIde: () => void;
  onRevealInExplorer: () => void;
}

export function buildWorkspaceTabContextMenuItems(
  params: BuildWorkspaceTabContextMenuParams,
): ContextMenuItem[] {
  const { tab, translate } = params;
  const isDeletedDiff =
    (tab.viewKind === "diff" && tab.diffData?.modifiedExists === false) ||
    (tab.viewKind === "commit-diff" && tab.commitDiffData?.modifiedExists === false) ||
    (tab.viewKind === "commit-compare-diff" && tab.compareDiffData?.modifiedExists === false) ||
    (tab.viewKind === "stash-diff" && tab.stashDiffData?.modifiedExists === false);
  const hasError = Boolean(tab.error);
  const canCloseRight = params.tabIndex >= 0 && params.tabIndex < params.tabCount - 1;

  const items: ContextMenuItem[] = [
    {
      id: "tab-close",
      label: menuText(translate, "workspace.contextMenu.close"),
      icon: "close",
      onSelect: params.onClose,
    },
    {
      id: "tab-close-others",
      label: menuText(translate, "workspace.contextMenu.closeOthers"),
      disabled: params.tabCount <= 1,
      onSelect: params.onCloseOthers,
    },
    {
      id: "tab-close-right",
      label: menuText(translate, "workspace.contextMenu.closeRight"),
      disabled: !canCloseRight,
      onSelect: params.onCloseRight,
    },
    {
      id: "tab-close-all",
      label: menuText(translate, "workspace.contextMenu.closeAll"),
      onSelect: params.onCloseAll,
    },
  ];

  if (tab.viewKind === "git-graph") {
    return items;
  }

  items.push(
    { kind: "separator" },
    {
      id: "tab-refresh",
      label: menuText(translate, "workspace.contextMenu.refresh"),
      icon: "refresh",
      disabled: tab.loading,
      onSelect: params.onRefresh,
    },
  );

  if (tab.viewKind === "preview" && params.onViewSource) {
    items.push({
      id: "tab-view-source",
      label: menuText(translate, "workspace.contextMenu.viewSource"),
      icon: "file-text",
      disabled: hasError,
      onSelect: params.onViewSource,
    });
  } else if (tab.viewKind === "source" && isPreviewablePath(tab.path) && params.onOpenPreview) {
    items.push({
      id: "tab-open-preview",
      label: menuText(translate, "workspace.contextMenu.openPreview"),
      icon: "book-open",
      disabled: hasError,
      onSelect: params.onOpenPreview,
    });
  } else if (
    (tab.viewKind === "diff" ||
      tab.viewKind === "commit-diff" ||
      tab.viewKind === "commit-compare-diff" ||
      tab.viewKind === "stash-diff") &&
    params.onViewSourceFile
  ) {
    items.push({
      id: "tab-view-source-file",
      label: menuText(translate, "workspace.contextMenu.viewSourceFile"),
      icon: "file-text",
      disabled: isDeletedDiff,
      onSelect: params.onViewSourceFile,
    });
  }

  items.push(
    { kind: "separator" },
    {
      id: "tab-copy-relative-path",
      label: menuText(translate, "workspace.contextMenu.copyRelativePath"),
      icon: "copy",
      onSelect: params.onCopyRelativePath,
    },
    {
      id: "tab-quote-path",
      label: menuText(translate, "workspace.contextMenu.quotePath"),
      icon: "at",
      disabled: !params.canQuoteToChat,
      onSelect: params.onQuotePath,
    },
  );

  if (params.canOpenLocalActions) {
    items.push(
      { kind: "separator" },
      {
        id: "tab-open-external-ide",
        label:
          params.externalIdeLabel?.trim() ||
          menuText(translate, "workspace.contextMenu.openExternalIde"),
        icon: "external-link",
        disabled: hasError || isDeletedDiff,
        onSelect: params.onOpenExternalIde,
      },
      {
        id: "tab-reveal-in-explorer",
        label: menuText(translate, "workspace.contextMenu.revealInExplorer"),
        icon: "folder-open",
        disabled: isDeletedDiff,
        onSelect: params.onRevealInExplorer,
      },
    );
  }

  return items;
}

export interface BuildWorkspaceRootContextMenuParams {
  canOpenLocalActions: boolean;
  externalIdeLabel?: string;
  translate: WorkspaceTranslateFn;
  onRefreshRoot: () => void | Promise<void>;
  onCollapseSubdirs: () => void;
  onCopyDirPath: () => void | Promise<void>;
  onOpenExternalIde: () => void;
  onOpenInExplorer: () => void;
  onOpenInTerminal: () => void;
}

export function buildWorkspaceRootContextMenuItems(
  params: BuildWorkspaceRootContextMenuParams,
): ContextMenuItem[] {
  const { translate } = params;
  const items: ContextMenuItem[] = [
    {
      id: "root-refresh",
      label: menuText(translate, "workspace.contextMenu.refreshRoot"),
      icon: "refresh",
      onSelect: params.onRefreshRoot,
    },
    {
      id: "root-collapse-subdirs",
      label: menuText(translate, "workspace.contextMenu.collapseSubdirs"),
      icon: "chevrons-down-up",
      onSelect: params.onCollapseSubdirs,
    },
    {
      id: "root-copy-dir-path",
      label: menuText(translate, "workspace.contextMenu.copyDirPath"),
      icon: "copy",
      onSelect: params.onCopyDirPath,
    },
  ];

  if (params.canOpenLocalActions) {
    items.push(
      { kind: "separator" },
      {
        id: "root-open-external-ide",
        label:
          params.externalIdeLabel?.trim() ||
          menuText(translate, "workspace.contextMenu.openExternalIde"),
        icon: "external-link",
        onSelect: params.onOpenExternalIde,
      },
      {
        id: "root-open-in-explorer",
        label: menuText(translate, "workspace.contextMenu.openInExplorer"),
        icon: "folder-open",
        onSelect: params.onOpenInExplorer,
      },
      {
        id: "root-open-in-terminal",
        label: menuText(translate, "workspace.contextMenu.openInTerminal"),
        icon: "terminal",
        onSelect: params.onOpenInTerminal,
      },
    );
  }

  return items;
}

export interface BuildWorkspaceDirContextMenuParams {
  canOpenLocalActions: boolean;
  translate: WorkspaceTranslateFn;
  onRefreshDir: () => void | Promise<void>;
  onCopyRelativePath: () => void | Promise<void>;
  onOpenInExplorer: () => void;
  onOpenInTerminal: () => void;
}

export function buildWorkspaceDirContextMenuItems(
  params: BuildWorkspaceDirContextMenuParams,
): ContextMenuItem[] {
  const { translate } = params;
  const items: ContextMenuItem[] = [
    {
      id: "dir-refresh",
      label: menuText(translate, "workspace.contextMenu.refreshDir"),
      icon: "refresh",
      onSelect: params.onRefreshDir,
    },
    {
      id: "dir-copy-relative-path",
      label: menuText(translate, "workspace.contextMenu.copyRelativePath"),
      icon: "copy",
      onSelect: params.onCopyRelativePath,
    },
  ];

  if (params.canOpenLocalActions) {
    items.push(
      { kind: "separator" },
      {
        id: "dir-open-in-explorer",
        label: menuText(translate, "workspace.contextMenu.openInExplorer"),
        icon: "folder-open",
        onSelect: params.onOpenInExplorer,
      },
      {
        id: "dir-open-in-terminal",
        label: menuText(translate, "workspace.contextMenu.openInTerminal"),
        icon: "terminal",
        onSelect: params.onOpenInTerminal,
      },
    );
  }

  return items;
}

export interface BuildWorkspaceFileContextMenuParams {
  path: string;
  changeStatus?: string | null;
  canQuoteToChat: boolean;
  canOpenLocalActions: boolean;
  externalIdeLabel?: string;
  translate: WorkspaceTranslateFn;
  onOpen: () => void;
  onOpenPreview?: () => void;
  onOpenSource?: () => void;
  onOpenDiff?: () => void;
  onViewFileHistory?: () => void;
  onCopyRelativePath: () => void | Promise<void>;
  onCopyFileName: () => void | Promise<void>;
  onQuotePath: () => void;
  onOpenExternalIde: () => void;
  onRevealInExplorer: () => void;
}

export function buildWorkspaceFileContextMenuItems(
  params: BuildWorkspaceFileContextMenuParams,
): ContextMenuItem[] {
  const { translate } = params;
  const items: ContextMenuItem[] = [];

  if (isPreviewablePath(params.path)) {
    items.push(
      {
        id: "file-open-preview",
        label: menuText(translate, "workspace.contextMenu.openPreview"),
        icon: "book-open",
        onSelect: params.onOpenPreview ?? params.onOpen,
      },
      {
        id: "file-view-source",
        label: menuText(translate, "workspace.contextMenu.viewSource"),
        icon: "file-text",
        onSelect: params.onOpenSource ?? params.onOpen,
      },
    );
  } else {
    items.push({
      id: "file-open",
      label: menuText(translate, "workspace.contextMenu.open"),
      icon: "file-text",
      onSelect: params.onOpen,
    });
  }

  if (params.changeStatus && params.onOpenDiff) {
    items.push({
      id: "file-view-diff",
      label: menuText(translate, "workspace.contextMenu.viewDiff"),
      icon: "file-diff",
      onSelect: params.onOpenDiff,
    });
  }

  if (params.onViewFileHistory) {
    items.push({
      id: "file-view-history",
      label: menuText(translate, "workspace.gitGraph.fileMenuViewFileHistory"),
      icon: "clock-arrow-down",
      onSelect: params.onViewFileHistory,
    });
  }

  items.push(
    { kind: "separator" },
    {
      id: "file-copy-relative-path",
      label: menuText(translate, "workspace.contextMenu.copyRelativePath"),
      icon: "copy",
      onSelect: params.onCopyRelativePath,
    },
    {
      id: "file-copy-name",
      label: menuText(translate, "workspace.contextMenu.copyFileName"),
      icon: "copy",
      onSelect: params.onCopyFileName,
    },
    {
      id: "file-quote-path",
      label: menuText(translate, "workspace.contextMenu.quotePath"),
      icon: "at",
      disabled: !params.canQuoteToChat,
      onSelect: params.onQuotePath,
    },
  );

  if (params.canOpenLocalActions) {
    items.push(
      { kind: "separator" },
      {
        id: "file-open-external-ide",
        label:
          params.externalIdeLabel?.trim() ||
          menuText(translate, "workspace.contextMenu.openExternalIde"),
        icon: "external-link",
        onSelect: params.onOpenExternalIde,
      },
      {
        id: "file-reveal-in-explorer",
        label: menuText(translate, "workspace.contextMenu.revealInExplorer"),
        icon: "folder-open",
        onSelect: params.onRevealInExplorer,
      },
    );
  }

  return items;
}

export interface BuildWorkspaceChangeFileContextMenuParams {
  status: string;
  canQuoteToChat: boolean;
  canOpenLocalActions: boolean;
  externalIdeLabel?: string;
  translate: WorkspaceTranslateFn;
  onOpenDiff: () => void;
  onViewSourceFile: () => void;
  onViewFileHistory?: () => void;
  onCopyRelativePath: () => void | Promise<void>;
  onQuotePath: () => void;
  onOpenExternalIde: () => void;
  onRevealInExplorer: () => void;
}

export function buildWorkspaceChangeFileContextMenuItems(
  params: BuildWorkspaceChangeFileContextMenuParams,
): ContextMenuItem[] {
  const { translate } = params;
  const isDeleted = isDeletedChangeStatus(params.status);

  const items: ContextMenuItem[] = [
    {
      id: "change-file-view-diff",
      label: menuText(translate, "workspace.contextMenu.viewDiff"),
      icon: "file-diff",
      onSelect: params.onOpenDiff,
    },
    {
      id: "change-file-view-source",
      label: menuText(translate, "workspace.contextMenu.viewSourceFile"),
      icon: "file-text",
      disabled: isDeleted,
      onSelect: params.onViewSourceFile,
    },
    ...(params.onViewFileHistory
      ? [
          {
            id: "change-file-view-history",
            label: menuText(translate, "workspace.gitGraph.fileMenuViewFileHistory"),
            icon: "clock-arrow-down" as const,
            onSelect: params.onViewFileHistory,
          },
        ]
      : []),
    { kind: "separator" },
    {
      id: "change-file-copy-relative-path",
      label: menuText(translate, "workspace.contextMenu.copyRelativePath"),
      icon: "copy",
      onSelect: params.onCopyRelativePath,
    },
    {
      id: "change-file-quote-path",
      label: menuText(translate, "workspace.contextMenu.quotePath"),
      icon: "at",
      disabled: !params.canQuoteToChat,
      onSelect: params.onQuotePath,
    },
  ];

  if (params.canOpenLocalActions) {
    items.push(
      { kind: "separator" },
      {
        id: "change-file-open-external-ide",
        label:
          params.externalIdeLabel?.trim() ||
          menuText(translate, "workspace.contextMenu.openExternalIde"),
        icon: "external-link",
        disabled: isDeleted,
        onSelect: params.onOpenExternalIde,
      },
      {
        id: "change-file-reveal-in-explorer",
        label: menuText(translate, "workspace.contextMenu.revealInExplorer"),
        icon: "folder-open",
        disabled: isDeleted,
        onSelect: params.onRevealInExplorer,
      },
    );
  }

  return items;
}

export interface BuildWorkspaceChangeRootContextMenuParams {
  canOpenLocalActions: boolean;
  externalIdeLabel?: string;
  translate: WorkspaceTranslateFn;
  onRefreshChanges: () => void | Promise<void>;
  onOpenExternalIde: () => void;
  onOpenInExplorer: () => void;
  onOpenInTerminal: () => void;
}

export function buildWorkspaceChangeRootContextMenuItems(
  params: BuildWorkspaceChangeRootContextMenuParams,
): ContextMenuItem[] {
  const { translate } = params;
  const items: ContextMenuItem[] = [
    {
      id: "change-root-refresh",
      label: menuText(translate, "workspace.contextMenu.refreshChanges"),
      icon: "refresh",
      onSelect: params.onRefreshChanges,
    },
  ];

  if (params.canOpenLocalActions) {
    items.push(
      { kind: "separator" },
      {
        id: "change-root-open-external-ide",
        label:
          params.externalIdeLabel?.trim() ||
          menuText(translate, "workspace.contextMenu.openExternalIde"),
        icon: "external-link",
        onSelect: params.onOpenExternalIde,
      },
      {
        id: "change-root-open-in-explorer",
        label: menuText(translate, "workspace.contextMenu.openInExplorer"),
        icon: "folder-open",
        onSelect: params.onOpenInExplorer,
      },
      {
        id: "change-root-open-in-terminal",
        label: menuText(translate, "workspace.contextMenu.openInTerminal"),
        icon: "terminal",
        onSelect: params.onOpenInTerminal,
      },
    );
  }

  return items;
}

export interface BuildWorkspaceMarkdownContextMenuParams {
  selectedText?: string;
  codeText?: string | null;
  imageSrc?: string | null;
  canViewSource: boolean;
  canRefresh: boolean;
  canOpenLocalActions: boolean;
  externalIdeLabel?: string;
  translate: WorkspaceTranslateFn;
  onCopySelection: () => void | Promise<void>;
  onCopyCode: () => void | Promise<void>;
  onPreviewImage: () => void;
  onCopyImageUrl: () => void | Promise<void>;
  onViewSource: () => void;
  onRefresh: () => void | Promise<void>;
  onOpenExternalIde: () => void;
}

export function buildWorkspaceMarkdownContextMenuItems(
  params: BuildWorkspaceMarkdownContextMenuParams,
): ContextMenuItem[] {
  const { translate } = params;
  const items: ContextMenuItem[] = [];
  const hasSelection = Boolean(params.selectedText?.trim());
  const hasCode = typeof params.codeText === "string" && params.codeText.length > 0;
  const hasImage = Boolean(params.imageSrc?.trim());

  if (hasSelection) {
    items.push({
      id: "md-copy-selection",
      label: menuText(translate, "workspace.contextMenu.copySelection"),
      icon: "copy",
      onSelect: params.onCopySelection,
    });
  } else if (hasCode) {
    items.push({
      id: "md-copy-code",
      label: menuText(translate, "workspace.contextMenu.copyCode"),
      icon: "copy",
      onSelect: params.onCopyCode,
    });
  } else if (hasImage) {
    items.push(
      {
        id: "md-preview-image",
        label: menuText(translate, "workspace.contextMenu.previewImage"),
        icon: "zoom-in",
        onSelect: params.onPreviewImage,
      },
      {
        id: "md-copy-image-url",
        label: menuText(translate, "workspace.contextMenu.copyImageUrl"),
        icon: "link",
        onSelect: params.onCopyImageUrl,
      },
    );
  }

  const pageActions: ContextMenuItem[] = [];
  if (params.canViewSource) {
    pageActions.push({
      id: "md-view-source",
      label: menuText(translate, "workspace.contextMenu.viewSource"),
      icon: "file-text",
      onSelect: params.onViewSource,
    });
  }
  if (params.canRefresh) {
    pageActions.push({
      id: "md-refresh",
      label: menuText(translate, "workspace.contextMenu.refresh"),
      icon: "refresh",
      onSelect: params.onRefresh,
    });
  }

  if (pageActions.length > 0) {
    if (items.length > 0) {
      items.push({ kind: "separator" });
    }
    items.push(...pageActions);
  }

  if (params.canOpenLocalActions) {
    if (items.length > 0) {
      items.push({ kind: "separator" });
    }
    items.push({
      id: "md-open-external-ide",
      label:
        params.externalIdeLabel?.trim() ||
        menuText(translate, "workspace.contextMenu.openExternalIde"),
      icon: "external-link",
      onSelect: params.onOpenExternalIde,
    });
  }

  return items;
}

export function workspaceTextKeyLabel(
  translate: WorkspaceTranslateFn,
  key: WorkspaceI18nKey,
  params?: Record<string, unknown>,
): string {
  return menuText(translate, key, params);
}

/** Copies text while swallowing clipboard rejections to avoid unhandled promise rejections in menu callbacks. */
export function copyWorkspaceText(text: string): Promise<void> {
  return copyText(text).catch(() => undefined);
}

export function workspaceFileDisplayName(path: string): string {
  return fileBaseName(path);
}

export function workspaceNormalizedPath(path: string): string {
  return normalizeRelativePath(path);
}
