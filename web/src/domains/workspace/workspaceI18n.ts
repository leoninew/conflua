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
  "workspace.gitGraph.tabTitle": "Git Graph",
  "workspace.gitGraph.openTooltip": "Open Git Graph",
  "workspace.gitGraph.repoLabel": "Repo",
  "workspace.gitGraph.branchesLabel": "Branches",
  "workspace.gitGraph.allBranches": "All branches",
  "workspace.gitGraph.localBranches": "Local branches",
  "workspace.gitGraph.remoteBranches": "Remote branches",
  "workspace.gitGraph.tags": "Tags",
  "workspace.gitGraph.showRemotes": "Show remotes",
  "workspace.gitGraph.searchPlaceholder": "Search message or SHA...",
  "workspace.gitGraph.clearSearch": "Clear search",
  "workspace.gitGraph.refresh": "Refresh history",
  "workspace.gitGraph.colGraph": "Graph",
  "workspace.gitGraph.colDescription": "Description",
  "workspace.gitGraph.colDate": "Date",
  "workspace.gitGraph.colAuthor": "Author",
  "workspace.gitGraph.colCommit": "Commit",
  "workspace.gitGraph.noSubject": "(no commit message)",
  "workspace.gitGraph.copySha": "Copy full SHA: {sha}",
  "workspace.gitGraph.copiedSha": "Copied {sha}",
  "workspace.gitGraph.headBadge": "HEAD",
  "workspace.gitGraph.detachedHead": "Detached HEAD",
  "workspace.gitGraph.loadMore": "Load more",
  "workspace.gitGraph.loadingMore": "Loading more...",
  "workspace.gitGraph.loading": "Loading commit history...",
  "workspace.gitGraph.loadError": "Failed to load commit history.",
  "workspace.gitGraph.noRoots": "No workspace repositories available.",
  "workspace.gitGraph.nonGitRepoTitle": "Not a Git repository",
  "workspace.gitGraph.nonGitRepoHint":
    "Select another Git repository or worktree to inspect commit history.",
  "workspace.gitGraph.nonGitSuffix": "(non-Git)",
  "workspace.gitGraph.emptyRepoTitle": "No commits yet",
  "workspace.gitGraph.emptyRepoHint": "This repository does not have any commits yet.",
  "workspace.gitGraph.emptySearchTitle": "No matching commits",
  "workspace.gitGraph.commitCount": "{count} commits",
  "workspace.gitGraph.tabCommitDiff": "{name} @ {sha}",
  "workspace.gitGraph.diffParentLabel": "Parent ({sha})",
  "workspace.gitGraph.diffRootEmptyLabel": "Empty (Root commit)",
  "workspace.gitGraph.diffCommitLabel": "Commit ({sha})",
  "workspace.gitGraph.detailClose": "Close commit details",
  "workspace.gitGraph.detailLoading": "Loading commit details...",
  "workspace.gitGraph.detailLoadError": "Failed to load commit details.",
  "workspace.gitGraph.detailCommitLabel": "Commit",
  "workspace.gitGraph.detailAuthorLabel": "Author",
  "workspace.gitGraph.detailCommitterLabel": "Committer",
  "workspace.gitGraph.detailParentsLabel": "Parents",
  "workspace.gitGraph.rootCommitNoParent": "Root commit (no parents)",
  "workspace.gitGraph.parentNotInLoadedList":
    "This parent commit is outside the loaded list; showing its details.",
  "workspace.gitGraph.filesChanged": "{count} files changed",
  "workspace.gitGraph.filesTruncated": "Showing first {shown} of {total} files.",
  "workspace.gitGraph.noChangedFiles": "No changed files in this commit.",
  "workspace.gitGraph.binaryFile": "Binary",
  "workspace.gitGraph.commitDiffRenameLabel": "{oldPath} → {path}",
  "workspace.gitGraph.fetch": "Fetch",
  "workspace.gitGraph.pull": "Pull",
  "workspace.gitGraph.push": "Push",
  "workspace.gitGraph.fetchTooltip": "Fetch latest remote refs (git fetch --prune)",
  "workspace.gitGraph.pullTooltip": "Pull remote commits (fast-forward only by default)",
  "workspace.gitGraph.pushTooltip": "Push current branch to remote",
  "workspace.gitGraph.aheadBadge": "{count} commits ahead",
  "workspace.gitGraph.behindBadge": "{count} commits behind",
  "workspace.gitGraph.syncingFetch": "Fetching...",
  "workspace.gitGraph.syncingPull": "Pulling...",
  "workspace.gitGraph.syncingPush": "Pushing...",
  "workspace.gitGraph.syncCancel": "Cancel",
  "workspace.gitGraph.syncConfirm": "Continue",
  "workspace.gitGraph.syncClose": "Close",
  "workspace.gitGraph.syncErrorDetails": "Git error details",
  "workspace.gitGraph.syncConflictedFiles": "Conflicted files",
  "workspace.gitGraph.syncRequestId": "Request ID: {id}",
  "workspace.gitGraph.syncSuccessFallback": "{action} completed.",
  "workspace.gitGraph.busyAgentsTitle": "Busy agents detected",
  "workspace.gitGraph.busyAgentsDescription":
    "Agents are currently busy in this workspace. Continuing with {action} may interfere with their work. Proceed?",
  "workspace.gitGraph.busyAgentItem": "{name} (channel: {channel})",
  "workspace.gitGraph.pullDivergedTitle": "Branch has diverged",
  "workspace.gitGraph.pullDivergedDescription":
    "Fast-forward pull is not possible. Confirm to run a standard merge pull (git pull --no-rebase).",
  "workspace.gitGraph.pullMergeConfirm": "Pull with merge",
  "workspace.gitGraph.pushSetUpstreamTitle": "Set upstream and push",
  "workspace.gitGraph.pushSetUpstreamDescription":
    'Branch "{branch}" has no upstream tracking branch. Push with -u to set upstream automatically?',
  "workspace.gitGraph.pushSetUpstreamNoBranchDescription":
    "The current branch has no upstream tracking branch. Push with -u to set upstream automatically?",
  "workspace.gitGraph.pushSetUpstreamConfirm": "Set upstream & push",
  "workspace.gitGraph.pushRejectedTitle": "Push rejected",
  "workspace.gitGraph.pushRejectedDescription":
    "Remote contains newer commits. Pull first before pushing (force push is intentionally unsupported).",
  "workspace.gitGraph.syncFailedTitle": "{action} failed",
  "workspace.gitGraph.syncConflictDescription":
    "The operation resulted in merge conflicts. Inspect the conflicted files before continuing.",
  "workspace.gitGraph.syncDetachedHeadDescription":
    "Cannot perform this action while HEAD is detached.",
  "workspace.gitGraph.syncDirtyWorktreeDescription":
    "Uncommitted changes prevent this action. Commit or clean them first.",
  "workspace.gitGraph.syncRemoteRequiredDescription":
    "No remote is configured for this repository.",
  "workspace.gitGraph.syncFallbackDescription":
    "Git command failed. Expand details to inspect raw output.",
  "workspace.gitGraph.conflictOpMerge": "Merge in progress",
  "workspace.gitGraph.conflictOpCherryPick": "Cherry-pick in progress",
  "workspace.gitGraph.conflictOpRebase": "Rebase in progress",
  "workspace.gitGraph.conflictOpRevert": "Revert in progress",
  "workspace.gitGraph.conflictOpUnknown": "Unresolved conflicts",
  "workspace.gitGraph.conflictCount": "{count} conflicted",
  "workspace.gitGraph.conflictBannerHint":
    "Inspect conflicted files in read-only Diff here, resolve them in an external IDE, or abort the in-progress operation.",
  "workspace.gitGraph.conflictAbort": "Abort operation",
  "workspace.gitGraph.conflictOpenExternalIde": "Open in external IDE",
  "workspace.gitGraph.conflictOpenFileDiff": "Open read-only diff for {path}",
  "workspace.gitGraph.menuCheckout": "Checkout {ref}",
  "workspace.gitGraph.menuMergeInto": "Merge {ref} into {target}",
  "workspace.gitGraph.menuMergeDetached": "Merge {ref} (detached HEAD)",
  "workspace.gitGraph.menuDeleteBranch": "Delete branch {branch}",
  "workspace.gitGraph.menuCreateBranchHere": "Create branch here...",
  "workspace.gitGraph.menuCherryPick": "Cherry-pick this commit",
  "workspace.gitGraph.menuCherryPickMergeDisabled":
    "Cherry-pick this commit (merge commits unsupported)",
  "workspace.gitGraph.menuCopyFullSha": "Copy full SHA",
  "workspace.gitGraph.menuCopySubject": "Copy commit subject",
  "workspace.gitGraph.menuGroupBranch": "Branch: {branch}",
  "workspace.gitGraph.menuGroupCommit": "Commit",
  "workspace.gitGraph.createBranchTitle": "Create branch",
  "workspace.gitGraph.createBranchStartPoint": "Start point",
  "workspace.gitGraph.createBranchNameLabel": "Branch name",
  "workspace.gitGraph.createBranchNamePlaceholder": "e.g. feat/my-change",
  "workspace.gitGraph.createBranchNameRequired": "Branch name is required.",
  "workspace.gitGraph.createBranchNameInvalid": "Enter a valid Git branch name.",
  "workspace.gitGraph.createBranchCheckout": "Checkout after creating",
  "workspace.gitGraph.createBranchConfirm": "Create branch",
  "workspace.gitGraph.actionCheckout": "checkout",
  "workspace.gitGraph.actionCreateBranch": "create branch",
  "workspace.gitGraph.actionDeleteBranch": "delete branch",
  "workspace.gitGraph.actionMerge": "merge",
  "workspace.gitGraph.actionCherryPick": "cherry-pick",
  "workspace.gitGraph.actionAbort": "abort",
  "workspace.gitGraph.deleteBranchConfirmTitle": "Delete local branch",
  "workspace.gitGraph.deleteBranchConfirmDescription":
    'Safely delete local branch "{branch}" (git branch -d). Unmerged branches will not be force-deleted.',
  "workspace.gitGraph.deleteBranchConfirmAction": "Delete branch",
  "workspace.gitGraph.mergeConfirmTitle": "Merge branch",
  "workspace.gitGraph.mergeConfirmDescription": 'Merge "{ref}" into "{target}"?',
  "workspace.gitGraph.mergeConfirmAction": "Merge",
  "workspace.gitGraph.cherryPickConfirmTitle": "Cherry-pick commit",
  "workspace.gitGraph.cherryPickConfirmDescription":
    'Apply commit {sha} ("{subject}") onto the current branch?',
  "workspace.gitGraph.cherryPickConfirmAction": "Cherry-pick",
  "workspace.gitGraph.abortConfirmTitle": "Abort in-progress operation",
  "workspace.gitGraph.abortConfirmDescription":
    "Abort the current {op} operation and restore the repository state? Conflicted changes from this operation will be discarded.",
  "workspace.gitGraph.abortConfirmAction": "Abort operation",
  "workspace.gitGraph.branchExistsDescription": "A branch with this name already exists.",
  "workspace.gitGraph.branchUnmergedDescription":
    "This branch has unmerged commits and cannot be safely deleted (-d). Force delete (-D) is intentionally unsupported.",
  "workspace.gitGraph.branchCheckedOutDescription":
    "This branch is currently checked out in a workspace or worktree and cannot be deleted.",
  "workspace.gitGraph.mergeCommitUnsupportedDescription":
    "Merge commits cannot be cherry-picked here.",
  "workspace.gitGraph.noOpInProgressDescription":
    "There is no merge, cherry-pick, rebase, or revert operation in progress.",
  "workspace.gitGraph.copiedSubject": "Commit subject copied.",
  "workspace.changes.sectionConflicted": "Conflicted",
  "workspace.changes.sectionStaged": "Staged",
  "workspace.changes.sectionChanges": "Changes",
  "workspace.changes.stageFile": "Stage {name}",
  "workspace.changes.stageAll": "Stage all",
  "workspace.changes.unstageFile": "Unstage {name}",
  "workspace.changes.unstageAll": "Unstage all",
  "workspace.changes.discardFile": "Discard changes for {name}",
  "workspace.changes.commitPlaceholder": "Commit message (Ctrl/Cmd + Enter to commit)",
  "workspace.changes.commit": "Commit",
  "workspace.changes.commitWithCount": "Commit ({count})",
  "workspace.changes.discardConfirmTitle": "Discard uncommitted changes",
  "workspace.changes.discardConfirmDescription":
    'Uncommitted changes in "{path}" will be permanently discarded (untracked files will be deleted). This cannot be undone.',
  "workspace.changes.discardConfirmAction": "Discard changes",
  "workspace.changes.actionStage": "stage",
  "workspace.changes.actionUnstage": "unstage",
  "workspace.changes.actionCommit": "commit",
  "workspace.changes.actionFailedTitle": "{action} failed",
  "workspace.changes.nothingToCommit": "No staged changes are ready to commit.",
  "workspace.changes.conflictBadge": "Conflict",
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
