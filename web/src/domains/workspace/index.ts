export { default as WorkspaceMultiRootSidebar } from "./WorkspaceMultiRootSidebar.vue";
export { default as WorkspaceEditorStage } from "./WorkspaceEditorStage.vue";
export { default as WorkspaceFileTree } from "./WorkspaceFileTree.vue";
export { default as WorkspaceChangesList } from "./WorkspaceChangesList.vue";
export { default as WorkspaceMarkdownView } from "./WorkspaceMarkdownView.vue";
export { default as WorkspaceMonacoEditor } from "./WorkspaceMonacoEditor.vue";
export { default as WorkspaceDiffView } from "./WorkspaceDiffView.vue";
export { default as WorkspaceGitGraphView } from "./WorkspaceGitGraphView.vue";
export { default as WorkspaceGitGraphSvgCell } from "./WorkspaceGitGraphSvgCell.vue";
export { default as WorkspaceGitBranchFilter } from "./WorkspaceGitBranchFilter.vue";
export { default as WorkspaceGitChangedFiles } from "./WorkspaceGitChangedFiles.vue";
export { default as WorkspaceGitCommitDetail } from "./WorkspaceGitCommitDetail.vue";
export { default as WorkspaceGitActionConfirmDialog } from "./WorkspaceGitActionConfirmDialog.vue";
export { default as WorkspaceGitBranchDialog } from "./WorkspaceGitBranchDialog.vue";
export type { WorkspaceGitBranchDialogMode } from "./WorkspaceGitBranchDialog.vue";
export { default as WorkspaceGitStashDialog } from "./WorkspaceGitStashDialog.vue";
export { default as WorkspaceGitTagDialog } from "./WorkspaceGitTagDialog.vue";
export { default as WorkspaceGitResetDialog } from "./WorkspaceGitResetDialog.vue";
export { default as WorkspaceGitConflictBanner } from "./WorkspaceGitConflictBanner.vue";
export { default as MobileWorkspaceBrowser } from "./MobileWorkspaceBrowser.vue";
export { default as MobileGitGraphList, MOBILE_GIT_GRAPH_GEOMETRY } from "./MobileGitGraphList.vue";
export type { MobileOpenCommitDiffPayload } from "./MobileGitGraphList.vue";
export { default as MobileGitCommitSheet } from "./MobileGitCommitSheet.vue";
export { default as MobileWorkspaceViewer } from "./MobileWorkspaceViewer.vue";
export type { MobileViewerEntry } from "./MobileWorkspaceViewer.vue";

export { useWorkspaceMultiRoot } from "./useWorkspaceMultiRoot";
export type {
  UseWorkspaceMultiRootOptions,
  WorkspaceExternalOpenPayload,
  WorkspaceGitGraphNavigationRequest,
  WorkspaceMultiRootStore,
  WorkspaceOpenCommitCompareDiffOptions,
  WorkspaceOpenCommitDiffOptions,
  WorkspaceOpenCommitFileOptions,
  WorkspaceOpenFileOptions,
  WorkspaceOpenStashDiffOptions,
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
  formatWorkspaceCommitReference,
  formatWorkspacePathReference,
} from "./workspaceContextMenu";
export type { WorkspaceLocalTargetPayload } from "./workspaceContextMenu";

export {
  WORKSPACE_DEFAULT_MESSAGES,
  WORKSPACE_I18N_KEYS,
  WORKSPACE_TRANSLATE_KEY,
  resolveWorkspaceFallback,
  useWorkspaceText,
} from "./workspaceI18n";
export type { WorkspaceI18nKey, WorkspaceTranslateFn } from "./workspaceI18n";

export {
  GIT_GRAPH_TAB_KEY,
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
  makeCommitCompareDiffTabKey,
  makeCommitDiffTabKey,
  makeCommitFileTabKey,
  makeDirKey,
  makeStashDiffTabKey,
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

export {
  GIT_GRAPH_DEFAULT_GEOMETRY,
  GIT_GRAPH_PALETTE_SIZE,
  GIT_GRAPH_STASH_PREFIX,
  GIT_GRAPH_UNCOMMITTED_SHA,
  appendGitGraphLayout,
  buildGitGraphIncomingPath,
  buildGitGraphOutgoingPath,
  buildGitGraphPassThroughPath,
  buildStashGraphRowLayout,
  buildUncommittedGraphRowLayout,
  collectIncomingRailsForRow,
  computeGitGraphLayout,
  createGitGraphLayoutState,
  gitGraphLaneCenterX,
  gitGraphNodeCenterY,
  gitGraphRowSvgWidth,
} from "./gitGraphLayout";
export type {
  GitGraphCurve,
  GitGraphEdge,
  GitGraphEdgeKind,
  GitGraphGeometry,
  GitGraphLayoutCommitInput,
  GitGraphLayoutResult,
  GitGraphLayoutState,
  GitGraphRail,
  GitGraphRowLayout,
  StashGraphRowOptions,
  UncommittedGraphRowOptions,
} from "./gitGraphLayout";

export { buildGitChangedFileTree, flattenGitChangedFileTree } from "./gitFileTree";
export type {
  GitChangedFileLike,
  GitFileTreeDirNode,
  GitFileTreeFileNode,
  GitFileTreeFlatItem,
  GitFileTreeNode,
  GitFileTreeResult,
} from "./gitFileTree";

export {
  DEFAULT_GIT_GRAPH_PAGE_SIZE,
  DEFAULT_GIT_GRAPH_SEARCH_DEBOUNCE_MS,
  useWorkspaceGitGraph,
} from "./useWorkspaceGitGraph";
export type {
  GitGraphCompareTarget,
  LoadWorkspaceGitLogOptions,
  StartCompareOptions,
  UseWorkspaceGitGraphOptions,
  WorkspaceGitGraphStore,
} from "./useWorkspaceGitGraph";
