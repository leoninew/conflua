export { default as WorkspaceMultiRootSidebar } from "./WorkspaceMultiRootSidebar.vue";
export { default as WorkspaceEditorStage } from "./WorkspaceEditorStage.vue";
export { default as WorkspaceFileTree } from "./WorkspaceFileTree.vue";
export { default as WorkspaceChangesList } from "./WorkspaceChangesList.vue";
export { default as WorkspaceMarkdownView } from "./WorkspaceMarkdownView.vue";
export { default as WorkspaceMonacoEditor } from "./WorkspaceMonacoEditor.vue";
export { default as WorkspaceDiffView } from "./WorkspaceDiffView.vue";
export { default as MobileWorkspaceBrowser } from "./MobileWorkspaceBrowser.vue";
export { default as MobileWorkspaceViewer } from "./MobileWorkspaceViewer.vue";
export type { MobileViewerEntry } from "./MobileWorkspaceViewer.vue";

export { useWorkspaceMultiRoot } from "./useWorkspaceMultiRoot";
export type {
  UseWorkspaceMultiRootOptions,
  WorkspaceExternalOpenPayload,
  WorkspaceMultiRootStore,
  WorkspaceOpenFileOptions,
  WorkspaceSidebarMode,
  WorkspaceTab,
  WorkspaceTabTarget,
  WorkspaceTreeNodeState,
} from "./useWorkspaceMultiRoot";

export {
  isWorkspaceFileNotFoundError,
  isWorkspaceRequestCanceledError,
  resolveWorkspaceFileLink,
} from "./resolveWorkspaceFileLink";
export type {
  ResolveWorkspaceFileLinkParams,
  ResolveWorkspaceFileLinkResult,
} from "./resolveWorkspaceFileLink";

export {
  WORKSPACE_DEFAULT_MESSAGES,
  WORKSPACE_I18N_KEYS,
  WORKSPACE_TRANSLATE_KEY,
  resolveWorkspaceFallback,
  useWorkspaceText,
} from "./workspaceI18n";
export type { WorkspaceI18nKey, WorkspaceTranslateFn } from "./workspaceI18n";

export {
  fileBaseName,
  fileExtension,
  fileParentDir,
  formatFileSize,
  formatStatusLetter,
  inferLanguageFromPath,
  isImagePath,
  isMarkdownPath,
  isPreviewablePath,
  isSvgPath,
  makeDirKey,
  makeTabKey,
  normalizeRelativePath,
  parseMarkdownLineFragment,
  resolveRelativeAssetPath,
  shortRootBadge,
  statusTone,
  summarizeRootChanges,
} from "./workspacePaths";
export type { WorkspaceTabViewKind } from "./workspacePaths";

export {
  MONACO_THEME_DARK,
  MONACO_THEME_LIGHT,
  buildMonacoThemeDefinitions,
  createReadOnlyDiffOptions,
  createReadOnlyEditorOptions,
  loadMonaco,
  observeMonacoTheme,
  registerConfluaMonacoThemes,
  resolveMonacoThemeName,
  setMonacoLoaderForTest,
} from "./monacoLoader";
export type { MonacoModule, MonacoReadOnlyViewOptions, MonacoThemeName } from "./monacoLoader";
