import axios from "axios";
import type { RawAxiosHeaders } from "axios";

import { ApiClientError, HTTP_TIMEOUT_MS, apiClient } from "@/services/api";
import { resolveRemoteApiUrl } from "@/services/remoteContext";

export type WorkspaceRootKind = "main" | "worktree" | "extra";

export type WorkspaceRoot = {
  rootId: string;
  kind: WorkspaceRootKind;
  label: string;
  branch: string | null;
  channelId: string | null;
  channelName: string | null;
  path: string;
  isGitRepo: boolean;
};

export type WorkspaceRootsResponse = {
  roomId: string;
  roots: WorkspaceRoot[];
};

export type WorkspaceTreeEntry = {
  name: string;
  path: string;
  kind: "dir" | "file";
  size: number | null;
  mtimeMs: number | null;
  hidden: boolean;
  ignored: boolean;
};

export type WorkspaceTreeResponse = {
  rootId: string;
  rootPath: string;
  currentPath: string;
  entries: WorkspaceTreeEntry[];
  truncated: boolean;
};

export type WorkspaceSearchMatch = {
  rootId: string;
  rootLabel: string;
  path: string;
  name: string;
  directory: string;
};

export type WorkspaceSearchResponse = {
  query: string;
  matches: WorkspaceSearchMatch[];
  truncated: boolean;
};

export type WorkspaceFileResponse = {
  rootId: string;
  path: string;
  content: string;
  size: number;
  mtimeMs: number | null;
  isBinary: boolean;
  truncated: boolean;
  encoding: string;
  lineEnding: string;
  languageHint: string;
};

export type WorkspaceGitInProgressOp = "merge" | "cherry-pick" | "rebase" | "revert";

export type WorkspaceBusyAgent = {
  memberId: string;
  name: string;
  channelId: string;
  channelName: string;
};

export type WorkspaceGitWriteResult = {
  rootId: string;
  operation: string;
  summary: string;
  output: string;
  headBranch: string | null;
  headSha: string | null;
  upstream: string | null;
  ahead: number;
  behind: number;
  inProgressOp: WorkspaceGitInProgressOp | null;
  conflictedFiles: string[];
};

export type WorkspaceChangedFile = {
  path: string;
  oldPath: string | null;
  status: string;
  insertions: number | null;
  deletions: number | null;
  indexStatus?: string;
  worktreeStatus?: string;
  staged?: boolean;
  unstaged?: boolean;
  conflicted?: boolean;
};

export type WorkspaceRootChanges = {
  rootId: string;
  rootLabel: string;
  kind: WorkspaceRootKind;
  channelId: string | null;
  channelName: string | null;
  isGitRepo: boolean;
  branch: string | null;
  headSha: string | null;
  upstream?: string | null;
  ahead?: number;
  behind?: number;
  inProgressOp?: WorkspaceGitInProgressOp | null;
  stagedCount?: number;
  unstagedCount?: number;
  conflictedCount?: number;
  busyAgents?: WorkspaceBusyAgent[];
  files: WorkspaceChangedFile[];
  truncated: boolean;
};

export type WorkspaceGitChangesResponse = {
  roomId: string;
  totalCount: number;
  roots: WorkspaceRootChanges[];
};

export type WorkspaceGitDiffResponse = {
  rootId: string;
  path: string;
  oldPath: string | null;
  status: string;
  languageHint: string;
  originalExists: boolean;
  modifiedExists: boolean;
  originalContent: string;
  modifiedContent: string;
  isBinary: boolean;
  truncated: boolean;
  unifiedDiff: string;
};

export type WorkspaceGitRefKind = "local" | "remote" | "tag";

export interface WorkspaceGitCheckedOutWorktree {
  rootId: string | null;
  channelId: string | null;
  channelName: string | null;
  label: string;
  isMain: boolean;
  isCurrentRoot: boolean;
}

export type WorkspaceGitRef = {
  name: string;
  fullName: string;
  kind: WorkspaceGitRefKind;
  commitSha: string;
  isHead: boolean;
  upstream: string | null;
  remote: string | null;
  checkedOutWorktree?: WorkspaceGitCheckedOutWorktree | null;
};

export type WorkspaceGitRefItem = WorkspaceGitRef;

export type WorkspaceGitRefsResponse = {
  rootId: string;
  headBranch: string | null;
  headSha: string | null;
  isDetached: boolean;
  upstream?: string | null;
  ahead?: number;
  behind?: number;
  inProgressOp?: WorkspaceGitInProgressOp | null;
  busyAgents?: WorkspaceBusyAgent[];
  refs: WorkspaceGitRef[];
};

export type WorkspaceGitCommitRef = {
  name: string;
  fullName: string;
  kind: WorkspaceGitRefKind;
  isHead: boolean;
  remote: string | null;
  checkedOutWorktree?: WorkspaceGitCheckedOutWorktree | null;
};

export type WorkspaceGitCommit = {
  sha: string;
  shortSha: string;
  parents: string[];
  subject: string;
  authorName: string;
  authorEmail: string;
  authoredAt: string;
  committerName: string;
  committerEmail: string;
  committedAt: string;
  refs: WorkspaceGitCommitRef[];
  isHead: boolean;
};

export type WorkspaceGitLogResponse = {
  rootId: string;
  headSha: string | null;
  headBranch: string | null;
  isDetached: boolean;
  commits: WorkspaceGitCommit[];
  hasMore: boolean;
  nextSkip: number;
};

export type WorkspaceGitCommitFile = {
  path: string;
  oldPath: string | null;
  status: string;
  insertions: number | null;
  deletions: number | null;
  isBinary: boolean;
};

export type WorkspaceGitCommitStats = {
  insertions: number;
  deletions: number;
};

export type WorkspaceGitLogOrder = "topo" | "date" | "author-date";

export const WORKSPACE_GIT_COMPARE_WORKING = "WORKING" as const;

export type WorkspaceGitCommitDetailResponse = {
  rootId: string;
  sha: string;
  shortSha: string;
  parents: string[];
  parentIndex?: number;
  parentSha?: string | null;
  subject: string;
  body: string;
  authorName: string;
  authorEmail: string;
  authoredAt: string;
  committerName: string;
  committerEmail: string;
  committedAt: string;
  refs: WorkspaceGitCommitRef[];
  isHead: boolean;
  files: WorkspaceGitCommitFile[];
  totalFiles: number;
  truncated: boolean;
  stats: WorkspaceGitCommitStats;
};

export type WorkspaceGitCommitDiffResponse = {
  rootId: string;
  sha: string;
  parentIndex?: number;
  parentSha: string | null;
  path: string;
  oldPath: string | null;
  status: string;
  languageHint: string;
  originalExists: boolean;
  modifiedExists: boolean;
  originalContent: string;
  modifiedContent: string;
  isBinary: boolean;
  truncated: boolean;
  unifiedDiff: string;
};

export type WorkspaceGitCommitFileResponse = {
  rootId: string;
  sha: string;
  shortSha: string;
  path: string;
  content: string;
  size: number;
  isBinary: boolean;
  truncated: boolean;
  encoding: string;
  lineEnding: string;
  languageHint: string;
};

export type WorkspaceGitCompareResponse = {
  rootId: string;
  baseSha: string;
  headSha: string | null;
  headIsWorking: boolean;
  baseCommit: WorkspaceGitCommit;
  headCommit: WorkspaceGitCommit | null;
  files: WorkspaceGitCommitFile[];
  totalFiles: number;
  truncated: boolean;
  stats: WorkspaceGitCommitStats;
};

export type WorkspaceGitCompareDiffResponse = {
  rootId: string;
  baseSha: string;
  headSha: string | null;
  headIsWorking: boolean;
  path: string;
  oldPath: string | null;
  status: string;
  languageHint: string;
  originalExists: boolean;
  modifiedExists: boolean;
  originalContent: string;
  modifiedContent: string;
  isBinary: boolean;
  truncated: boolean;
  unifiedDiff: string;
};

export type WorkspaceGitRemote = {
  name: string;
  fetchUrl: string;
  pushUrl: string;
};

export type WorkspaceGitRemotesResponse = {
  rootId: string;
  remotes: WorkspaceGitRemote[];
};

export type WorkspaceGitStash = {
  index: number;
  selector: string;
  sha: string;
  shortSha: string;
  parentSha: string;
  branchName: string | null;
  createdAt: string;
  message: string;
};

export type WorkspaceGitStashesResponse = {
  rootId: string;
  stashes: WorkspaceGitStash[];
};

export type WorkspaceGitStashDetailResponse = WorkspaceGitStash & {
  rootId: string;
  files: WorkspaceGitCommitFile[];
  totalFiles: number;
  truncated: boolean;
  stats: WorkspaceGitCommitStats;
};

export type WorkspaceGitStashDiffResponse = {
  rootId: string;
  index: number;
  selector: string;
  sha: string;
  parentSha: string;
  path: string;
  oldPath: string | null;
  status: string;
  languageHint: string;
  originalExists: boolean;
  modifiedExists: boolean;
  originalContent: string;
  modifiedContent: string;
  isBinary: boolean;
  truncated: boolean;
  unifiedDiff: string;
};

export type WorkspaceGitTagDetailResponse = {
  rootId: string;
  name: string;
  fullName: string;
  isAnnotated: boolean;
  targetSha: string;
  targetShortSha: string;
  taggerName: string | null;
  taggerEmail: string | null;
  taggedAt: string | null;
  message: string;
};

export type WorkspaceGitResetMode = "soft" | "mixed" | "hard";

export type WorkspaceRequestOptions = {
  signal?: AbortSignal;
};

export type FetchWorkspaceTreeOptions = WorkspaceRequestOptions & {
  rootId?: string;
  path?: string;
  includeHidden?: boolean;
  limit?: number;
};

export type SearchWorkspaceFilesOptions = WorkspaceRequestOptions & {
  query: string;
  rootId?: string;
  limit?: number;
};

export type FetchWorkspaceFileOptions = WorkspaceRequestOptions & {
  rootId?: string;
  path: string;
};

export type FetchWorkspaceGitChangesOptions = WorkspaceRequestOptions & {
  rootId?: string;
};

export type FetchWorkspaceGitDiffOptions = WorkspaceRequestOptions & {
  rootId?: string;
  path: string;
};

export type FetchWorkspaceGitRefsOptions = WorkspaceRequestOptions & {
  rootId?: string;
};

export type FetchWorkspaceGitLogOptions = WorkspaceRequestOptions & {
  rootId?: string;
  branch?: string;
  branches?: readonly string[];
  includeRemotes?: boolean;
  query?: string;
  author?: string;
  path?: string;
  order?: WorkspaceGitLogOrder;
  firstParent?: boolean;
  limit?: number;
  skip?: number;
};

export type FetchWorkspaceGitCommitDetailOptions = WorkspaceRequestOptions & {
  rootId?: string;
  sha: string;
  parentIndex?: number;
};

export type FetchWorkspaceGitCommitDiffOptions = WorkspaceRequestOptions & {
  rootId?: string;
  sha: string;
  path: string;
  oldPath?: string | null;
  parentIndex?: number;
};

export type FetchWorkspaceGitCommitFileOptions = WorkspaceRequestOptions & {
  rootId?: string;
  sha: string;
  path: string;
};

export type FetchWorkspaceGitCompareOptions = WorkspaceRequestOptions & {
  rootId?: string;
  base: string;
  head: string;
};

export type FetchWorkspaceGitCompareDiffOptions = WorkspaceRequestOptions & {
  rootId?: string;
  base: string;
  head: string;
  path: string;
  oldPath?: string | null;
};

export type FetchWorkspaceGitRemotesOptions = WorkspaceRequestOptions & {
  rootId?: string;
};

export type FetchWorkspaceGitStashesOptions = WorkspaceRequestOptions & {
  rootId?: string;
};

export type FetchWorkspaceGitStashDetailOptions = WorkspaceRequestOptions & {
  rootId?: string;
  index: number;
};

export type FetchWorkspaceGitStashDiffOptions = WorkspaceRequestOptions & {
  rootId?: string;
  index: number;
  path: string;
  oldPath?: string | null;
};

export type FetchWorkspaceGitTagDetailOptions = WorkspaceRequestOptions & {
  rootId?: string;
  name: string;
};

export type PostWorkspaceGitFetchOptions = WorkspaceRequestOptions & {
  rootId?: string;
  remote?: string;
  prune?: boolean;
};

export type WorkspaceGitPullMode = "ff-only" | "merge";

export type PostWorkspaceGitPullOptions = WorkspaceRequestOptions & {
  rootId?: string;
  mode?: WorkspaceGitPullMode;
};

export type PostWorkspaceGitPushOptions = WorkspaceRequestOptions & {
  rootId?: string;
  remote?: string;
  setUpstream?: boolean;
  forceWithLease?: boolean;
};

export type PostWorkspaceGitStageOptions = WorkspaceRequestOptions & {
  rootId?: string;
  paths?: string[];
  all?: boolean;
};

export type PostWorkspaceGitUnstageOptions = WorkspaceRequestOptions & {
  rootId?: string;
  paths?: string[];
  all?: boolean;
};

export type PostWorkspaceGitDiscardOptions = WorkspaceRequestOptions & {
  rootId?: string;
  paths: string[];
};

export type PostWorkspaceGitCommitOptions = WorkspaceRequestOptions & {
  rootId?: string;
  message: string;
  amend?: boolean;
};

export type PostWorkspaceGitCheckoutOptions = WorkspaceRequestOptions & {
  rootId?: string;
  ref: string;
  detach?: boolean;
};

export type PostWorkspaceGitCreateBranchOptions = WorkspaceRequestOptions & {
  rootId?: string;
  name: string;
  startPoint?: string;
  checkout?: boolean;
};

export type PostWorkspaceGitDeleteBranchOptions = WorkspaceRequestOptions & {
  rootId?: string;
  name: string;
  force?: boolean;
};

export type PostWorkspaceGitMergeOptions = WorkspaceRequestOptions & {
  rootId?: string;
  ref: string;
};

export type PostWorkspaceGitCherryPickOptions = WorkspaceRequestOptions & {
  rootId?: string;
  sha: string;
};

export type PostWorkspaceGitAbortOptions = WorkspaceRequestOptions & {
  rootId?: string;
};

export type PostWorkspaceGitStashPushOptions = WorkspaceRequestOptions & {
  rootId?: string;
  message?: string;
  includeUntracked?: boolean;
};

export type PostWorkspaceGitStashIndexOptions = WorkspaceRequestOptions & {
  rootId?: string;
  index: number;
};

export type PostWorkspaceGitStashBranchOptions = WorkspaceRequestOptions & {
  rootId?: string;
  index: number;
  name: string;
};

export type PostWorkspaceGitCreateTagOptions = WorkspaceRequestOptions & {
  rootId?: string;
  name: string;
  targetSha?: string;
  annotated?: boolean;
  message?: string;
  push?: boolean;
  remote?: string;
};

export type PostWorkspaceGitDeleteTagOptions = WorkspaceRequestOptions & {
  rootId?: string;
  name: string;
  deleteRemote?: boolean;
  remote?: string;
};

export type PostWorkspaceGitPushTagOptions = WorkspaceRequestOptions & {
  rootId?: string;
  name: string;
  remote?: string;
};

export type PostWorkspaceGitRenameBranchOptions = WorkspaceRequestOptions & {
  rootId?: string;
  oldName: string;
  newName: string;
};

export type PostWorkspaceGitPushBranchOptions = WorkspaceRequestOptions & {
  rootId?: string;
  name: string;
  remote?: string;
  setUpstream?: boolean;
  forceWithLease?: boolean;
};

export type PostWorkspaceGitDeleteRemoteBranchOptions = WorkspaceRequestOptions & {
  rootId?: string;
  remote: string;
  branch: string;
};

export type PostWorkspaceGitRevertOptions = WorkspaceRequestOptions & {
  rootId?: string;
  sha: string;
};

export type PostWorkspaceGitRebaseOptions = WorkspaceRequestOptions & {
  rootId?: string;
  ref: string;
};

export type PostWorkspaceGitResetOptions = WorkspaceRequestOptions & {
  rootId?: string;
  sha: string;
  mode: WorkspaceGitResetMode;
};

export type PostWorkspaceGitContinueOptions = WorkspaceRequestOptions & {
  rootId?: string;
};

function isRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === "object" && !Array.isArray(value);
}

function isNonEmptyString(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0;
}

function isNullableString(value: unknown): value is string | null {
  return value === null || typeof value === "string";
}

function isNullableFiniteNumber(value: unknown): value is number | null {
  return value === null || (typeof value === "number" && Number.isFinite(value));
}

function isFiniteNumber(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value);
}

function isNonNegativeInteger(value: unknown): value is number {
  return typeof value === "number" && Number.isInteger(value) && value >= 0;
}

function isGitRefKind(value: unknown): value is WorkspaceGitRefKind {
  return value === "local" || value === "remote" || value === "tag";
}

function isOptionalString(value: unknown): value is string | undefined {
  return value === undefined || typeof value === "string";
}

function isOptionalBoolean(value: unknown): value is boolean | undefined {
  return value === undefined || typeof value === "boolean";
}

function isOptionalNullableString(value: unknown): value is string | null | undefined {
  return value === undefined || value === null || typeof value === "string";
}

function isOptionalNonNegativeInteger(value: unknown): value is number | undefined {
  return value === undefined || isNonNegativeInteger(value);
}

function isGitInProgressOp(value: unknown): value is WorkspaceGitInProgressOp {
  return value === "merge" || value === "cherry-pick" || value === "rebase" || value === "revert";
}

function isNullableGitInProgressOp(value: unknown): value is WorkspaceGitInProgressOp | null {
  return value === null || isGitInProgressOp(value);
}

function isOptionalNullableGitInProgressOp(
  value: unknown,
): value is WorkspaceGitInProgressOp | null | undefined {
  return value === undefined || isNullableGitInProgressOp(value);
}

function isWorkspaceBusyAgent(value: unknown): value is WorkspaceBusyAgent {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.memberId) &&
    typeof value.name === "string" &&
    isNonEmptyString(value.channelId) &&
    typeof value.channelName === "string"
  );
}

function isOptionalBusyAgents(value: unknown): value is WorkspaceBusyAgent[] | undefined {
  return value === undefined || (Array.isArray(value) && value.every(isWorkspaceBusyAgent));
}

function isWorkspaceGitWriteResult(value: unknown): value is WorkspaceGitWriteResult {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.rootId) &&
    isNonEmptyString(value.operation) &&
    typeof value.summary === "string" &&
    typeof value.output === "string" &&
    isNullableString(value.headBranch) &&
    isNullableString(value.headSha) &&
    isNullableString(value.upstream) &&
    isNonNegativeInteger(value.ahead) &&
    isNonNegativeInteger(value.behind) &&
    isNullableGitInProgressOp(value.inProgressOp) &&
    Array.isArray(value.conflictedFiles) &&
    value.conflictedFiles.every((item) => typeof item === "string")
  );
}

function isRootKind(value: unknown): value is WorkspaceRootKind {
  return value === "main" || value === "worktree" || value === "extra";
}

function isWorkspaceRoot(value: unknown): value is WorkspaceRoot {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.rootId) &&
    isRootKind(value.kind) &&
    typeof value.label === "string" &&
    isNullableString(value.branch) &&
    isNullableString(value.channelId) &&
    isNullableString(value.channelName) &&
    typeof value.path === "string" &&
    typeof value.isGitRepo === "boolean"
  );
}

function isWorkspaceRootsResponse(value: unknown): value is WorkspaceRootsResponse {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.roomId) &&
    Array.isArray(value.roots) &&
    value.roots.every(isWorkspaceRoot)
  );
}

function isWorkspaceTreeEntry(value: unknown): value is WorkspaceTreeEntry {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.name) &&
    isNonEmptyString(value.path) &&
    (value.kind === "dir" || value.kind === "file") &&
    isNullableFiniteNumber(value.size) &&
    isNullableFiniteNumber(value.mtimeMs) &&
    typeof value.hidden === "boolean" &&
    typeof value.ignored === "boolean"
  );
}

function isWorkspaceTreeResponse(value: unknown): value is WorkspaceTreeResponse {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.rootId) &&
    typeof value.rootPath === "string" &&
    typeof value.currentPath === "string" &&
    Array.isArray(value.entries) &&
    value.entries.every(isWorkspaceTreeEntry) &&
    typeof value.truncated === "boolean"
  );
}

function isWorkspaceSearchMatch(value: unknown): value is WorkspaceSearchMatch {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.rootId) &&
    typeof value.rootLabel === "string" &&
    isNonEmptyString(value.path) &&
    isNonEmptyString(value.name) &&
    typeof value.directory === "string"
  );
}

function isWorkspaceSearchResponse(value: unknown): value is WorkspaceSearchResponse {
  if (!isRecord(value)) {
    return false;
  }
  return (
    typeof value.query === "string" &&
    Array.isArray(value.matches) &&
    value.matches.every(isWorkspaceSearchMatch) &&
    typeof value.truncated === "boolean"
  );
}

function isWorkspaceFileResponse(value: unknown): value is WorkspaceFileResponse {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.rootId) &&
    isNonEmptyString(value.path) &&
    typeof value.content === "string" &&
    isFiniteNumber(value.size) &&
    isNullableFiniteNumber(value.mtimeMs) &&
    typeof value.isBinary === "boolean" &&
    typeof value.truncated === "boolean" &&
    typeof value.encoding === "string" &&
    typeof value.lineEnding === "string" &&
    typeof value.languageHint === "string"
  );
}

function isWorkspaceChangedFile(value: unknown): value is WorkspaceChangedFile {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.path) &&
    isNullableString(value.oldPath) &&
    isNonEmptyString(value.status) &&
    isNullableFiniteNumber(value.insertions) &&
    isNullableFiniteNumber(value.deletions) &&
    isOptionalString(value.indexStatus) &&
    isOptionalString(value.worktreeStatus) &&
    isOptionalBoolean(value.staged) &&
    isOptionalBoolean(value.unstaged) &&
    isOptionalBoolean(value.conflicted)
  );
}

function isWorkspaceRootChanges(value: unknown): value is WorkspaceRootChanges {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.rootId) &&
    typeof value.rootLabel === "string" &&
    isRootKind(value.kind) &&
    isNullableString(value.channelId) &&
    isNullableString(value.channelName) &&
    typeof value.isGitRepo === "boolean" &&
    isNullableString(value.branch) &&
    isNullableString(value.headSha) &&
    isOptionalNullableString(value.upstream) &&
    isOptionalNonNegativeInteger(value.ahead) &&
    isOptionalNonNegativeInteger(value.behind) &&
    isOptionalNullableGitInProgressOp(value.inProgressOp) &&
    isOptionalNonNegativeInteger(value.stagedCount) &&
    isOptionalNonNegativeInteger(value.unstagedCount) &&
    isOptionalNonNegativeInteger(value.conflictedCount) &&
    isOptionalBusyAgents(value.busyAgents) &&
    Array.isArray(value.files) &&
    value.files.every(isWorkspaceChangedFile) &&
    typeof value.truncated === "boolean"
  );
}

function isWorkspaceGitChangesResponse(value: unknown): value is WorkspaceGitChangesResponse {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.roomId) &&
    isFiniteNumber(value.totalCount) &&
    Array.isArray(value.roots) &&
    value.roots.every(isWorkspaceRootChanges)
  );
}

function isWorkspaceGitDiffResponse(value: unknown): value is WorkspaceGitDiffResponse {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.rootId) &&
    isNonEmptyString(value.path) &&
    isNullableString(value.oldPath) &&
    isNonEmptyString(value.status) &&
    typeof value.languageHint === "string" &&
    typeof value.originalExists === "boolean" &&
    typeof value.modifiedExists === "boolean" &&
    typeof value.originalContent === "string" &&
    typeof value.modifiedContent === "string" &&
    typeof value.isBinary === "boolean" &&
    typeof value.truncated === "boolean" &&
    typeof value.unifiedDiff === "string"
  );
}

function isWorkspaceGitCheckedOutWorktree(value: unknown): value is WorkspaceGitCheckedOutWorktree {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNullableString(value.rootId) &&
    isNullableString(value.channelId) &&
    isNullableString(value.channelName) &&
    isNonEmptyString(value.label) &&
    typeof value.isMain === "boolean" &&
    typeof value.isCurrentRoot === "boolean"
  );
}

function isOptionalNullableCheckedOutWorktree(
  value: unknown,
): value is WorkspaceGitCheckedOutWorktree | null | undefined {
  return value === undefined || value === null || isWorkspaceGitCheckedOutWorktree(value);
}

function isWorkspaceGitRef(value: unknown): value is WorkspaceGitRef {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.name) &&
    isNonEmptyString(value.fullName) &&
    isGitRefKind(value.kind) &&
    isNonEmptyString(value.commitSha) &&
    typeof value.isHead === "boolean" &&
    isNullableString(value.upstream) &&
    isNullableString(value.remote) &&
    isOptionalNullableCheckedOutWorktree(value.checkedOutWorktree)
  );
}

function isWorkspaceGitRefsResponse(value: unknown): value is WorkspaceGitRefsResponse {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.rootId) &&
    isNullableString(value.headBranch) &&
    isNullableString(value.headSha) &&
    typeof value.isDetached === "boolean" &&
    isOptionalNullableString(value.upstream) &&
    isOptionalNonNegativeInteger(value.ahead) &&
    isOptionalNonNegativeInteger(value.behind) &&
    isOptionalNullableGitInProgressOp(value.inProgressOp) &&
    isOptionalBusyAgents(value.busyAgents) &&
    Array.isArray(value.refs) &&
    value.refs.every(isWorkspaceGitRef)
  );
}

function isWorkspaceGitCommitRef(value: unknown): value is WorkspaceGitCommitRef {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.name) &&
    isNonEmptyString(value.fullName) &&
    isGitRefKind(value.kind) &&
    typeof value.isHead === "boolean" &&
    isNullableString(value.remote) &&
    isOptionalNullableCheckedOutWorktree(value.checkedOutWorktree)
  );
}

function isWorkspaceGitCommit(value: unknown): value is WorkspaceGitCommit {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.sha) &&
    isNonEmptyString(value.shortSha) &&
    Array.isArray(value.parents) &&
    value.parents.every(isNonEmptyString) &&
    typeof value.subject === "string" &&
    typeof value.authorName === "string" &&
    typeof value.authorEmail === "string" &&
    typeof value.authoredAt === "string" &&
    typeof value.committerName === "string" &&
    typeof value.committerEmail === "string" &&
    typeof value.committedAt === "string" &&
    Array.isArray(value.refs) &&
    value.refs.every(isWorkspaceGitCommitRef) &&
    typeof value.isHead === "boolean"
  );
}

function isWorkspaceGitLogResponse(value: unknown): value is WorkspaceGitLogResponse {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.rootId) &&
    isNullableString(value.headSha) &&
    isNullableString(value.headBranch) &&
    typeof value.isDetached === "boolean" &&
    Array.isArray(value.commits) &&
    value.commits.every(isWorkspaceGitCommit) &&
    typeof value.hasMore === "boolean" &&
    isNonNegativeInteger(value.nextSkip)
  );
}

function isWorkspaceGitCommitFile(value: unknown): value is WorkspaceGitCommitFile {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.path) &&
    isNullableString(value.oldPath) &&
    isNonEmptyString(value.status) &&
    isNullableFiniteNumber(value.insertions) &&
    isNullableFiniteNumber(value.deletions) &&
    typeof value.isBinary === "boolean"
  );
}

function isWorkspaceGitCommitStats(value: unknown): value is WorkspaceGitCommitStats {
  if (!isRecord(value)) {
    return false;
  }
  return isNonNegativeInteger(value.insertions) && isNonNegativeInteger(value.deletions);
}

function isWorkspaceGitCommitDetailResponse(
  value: unknown,
): value is WorkspaceGitCommitDetailResponse {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.rootId) &&
    isNonEmptyString(value.sha) &&
    isNonEmptyString(value.shortSha) &&
    Array.isArray(value.parents) &&
    value.parents.every(isNonEmptyString) &&
    isOptionalNonNegativeInteger(value.parentIndex) &&
    isOptionalNullableString(value.parentSha) &&
    typeof value.subject === "string" &&
    typeof value.body === "string" &&
    typeof value.authorName === "string" &&
    typeof value.authorEmail === "string" &&
    typeof value.authoredAt === "string" &&
    typeof value.committerName === "string" &&
    typeof value.committerEmail === "string" &&
    typeof value.committedAt === "string" &&
    Array.isArray(value.refs) &&
    value.refs.every(isWorkspaceGitCommitRef) &&
    typeof value.isHead === "boolean" &&
    Array.isArray(value.files) &&
    value.files.every(isWorkspaceGitCommitFile) &&
    isNonNegativeInteger(value.totalFiles) &&
    typeof value.truncated === "boolean" &&
    isWorkspaceGitCommitStats(value.stats)
  );
}

function isWorkspaceGitCommitDiffResponse(value: unknown): value is WorkspaceGitCommitDiffResponse {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.rootId) &&
    isNonEmptyString(value.sha) &&
    isOptionalNonNegativeInteger(value.parentIndex) &&
    isNullableString(value.parentSha) &&
    isNonEmptyString(value.path) &&
    isNullableString(value.oldPath) &&
    isNonEmptyString(value.status) &&
    typeof value.languageHint === "string" &&
    typeof value.originalExists === "boolean" &&
    typeof value.modifiedExists === "boolean" &&
    typeof value.originalContent === "string" &&
    typeof value.modifiedContent === "string" &&
    typeof value.isBinary === "boolean" &&
    typeof value.truncated === "boolean" &&
    typeof value.unifiedDiff === "string"
  );
}

function isWorkspaceGitCommitFileResponse(value: unknown): value is WorkspaceGitCommitFileResponse {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.rootId) &&
    isNonEmptyString(value.sha) &&
    isNonEmptyString(value.shortSha) &&
    isNonEmptyString(value.path) &&
    typeof value.content === "string" &&
    isNonNegativeInteger(value.size) &&
    typeof value.isBinary === "boolean" &&
    typeof value.truncated === "boolean" &&
    typeof value.encoding === "string" &&
    typeof value.lineEnding === "string" &&
    typeof value.languageHint === "string"
  );
}

function isWorkspaceGitCompareResponse(value: unknown): value is WorkspaceGitCompareResponse {
  if (!isRecord(value)) {
    return false;
  }
  if (typeof value.headIsWorking !== "boolean") {
    return false;
  }
  const headValid = value.headIsWorking
    ? value.headSha === null && value.headCommit === null
    : isNonEmptyString(value.headSha) && isWorkspaceGitCommit(value.headCommit);
  return (
    isNonEmptyString(value.rootId) &&
    isNonEmptyString(value.baseSha) &&
    headValid &&
    isWorkspaceGitCommit(value.baseCommit) &&
    Array.isArray(value.files) &&
    value.files.every(isWorkspaceGitCommitFile) &&
    isNonNegativeInteger(value.totalFiles) &&
    typeof value.truncated === "boolean" &&
    isWorkspaceGitCommitStats(value.stats)
  );
}

function isWorkspaceGitCompareDiffResponse(
  value: unknown,
): value is WorkspaceGitCompareDiffResponse {
  if (!isRecord(value)) {
    return false;
  }
  if (typeof value.headIsWorking !== "boolean") {
    return false;
  }
  const headValid = value.headIsWorking ? value.headSha === null : isNonEmptyString(value.headSha);
  return (
    isNonEmptyString(value.rootId) &&
    isNonEmptyString(value.baseSha) &&
    headValid &&
    isNonEmptyString(value.path) &&
    isNullableString(value.oldPath) &&
    isNonEmptyString(value.status) &&
    typeof value.languageHint === "string" &&
    typeof value.originalExists === "boolean" &&
    typeof value.modifiedExists === "boolean" &&
    typeof value.originalContent === "string" &&
    typeof value.modifiedContent === "string" &&
    typeof value.isBinary === "boolean" &&
    typeof value.truncated === "boolean" &&
    typeof value.unifiedDiff === "string"
  );
}

function isWorkspaceGitRemote(value: unknown): value is WorkspaceGitRemote {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.name) &&
    typeof value.fetchUrl === "string" &&
    typeof value.pushUrl === "string"
  );
}

function isWorkspaceGitRemotesResponse(value: unknown): value is WorkspaceGitRemotesResponse {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.rootId) &&
    Array.isArray(value.remotes) &&
    value.remotes.every(isWorkspaceGitRemote)
  );
}

function isWorkspaceGitStash(value: unknown): value is WorkspaceGitStash {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonNegativeInteger(value.index) &&
    isNonEmptyString(value.selector) &&
    isNonEmptyString(value.sha) &&
    isNonEmptyString(value.shortSha) &&
    isNonEmptyString(value.parentSha) &&
    isNullableString(value.branchName) &&
    typeof value.createdAt === "string" &&
    typeof value.message === "string"
  );
}

function isWorkspaceGitStashesResponse(value: unknown): value is WorkspaceGitStashesResponse {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.rootId) &&
    Array.isArray(value.stashes) &&
    value.stashes.every(isWorkspaceGitStash)
  );
}

function isWorkspaceGitStashDetailResponse(
  value: unknown,
): value is WorkspaceGitStashDetailResponse {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.rootId) &&
    Array.isArray(value.files) &&
    value.files.every(isWorkspaceGitCommitFile) &&
    isNonNegativeInteger(value.totalFiles) &&
    typeof value.truncated === "boolean" &&
    isWorkspaceGitCommitStats(value.stats) &&
    isWorkspaceGitStash(value)
  );
}

function isWorkspaceGitStashDiffResponse(value: unknown): value is WorkspaceGitStashDiffResponse {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.rootId) &&
    isNonNegativeInteger(value.index) &&
    isNonEmptyString(value.selector) &&
    isNonEmptyString(value.sha) &&
    isNonEmptyString(value.parentSha) &&
    isNonEmptyString(value.path) &&
    isNullableString(value.oldPath) &&
    isNonEmptyString(value.status) &&
    typeof value.languageHint === "string" &&
    typeof value.originalExists === "boolean" &&
    typeof value.modifiedExists === "boolean" &&
    typeof value.originalContent === "string" &&
    typeof value.modifiedContent === "string" &&
    typeof value.isBinary === "boolean" &&
    typeof value.truncated === "boolean" &&
    typeof value.unifiedDiff === "string"
  );
}

function isWorkspaceGitTagDetailResponse(value: unknown): value is WorkspaceGitTagDetailResponse {
  if (!isRecord(value)) {
    return false;
  }
  return (
    isNonEmptyString(value.rootId) &&
    isNonEmptyString(value.name) &&
    isNonEmptyString(value.fullName) &&
    typeof value.isAnnotated === "boolean" &&
    isNonEmptyString(value.targetSha) &&
    isNonEmptyString(value.targetShortSha) &&
    isNullableString(value.taggerName) &&
    isNullableString(value.taggerEmail) &&
    isNullableString(value.taggedAt) &&
    typeof value.message === "string"
  );
}

function isWorkspaceGitResetMode(value: unknown): value is WorkspaceGitResetMode {
  return value === "soft" || value === "mixed" || value === "hard";
}

function requireStashIndex(index: number): number {
  if (!isNonNegativeInteger(index) || index > 999) {
    throw new ApiClientError(
      "Stash index must be an integer between 0 and 999.",
      "contract_mismatch",
    );
  }
  return index;
}

function responseRequestId(headers: unknown): string | undefined {
  const value = axios.AxiosHeaders.from(headers as RawAxiosHeaders | undefined).get("X-Request-Id");
  return typeof value === "string" ? value : undefined;
}

function workspaceBaseUrl(roomId: string): string {
  const trimmed = roomId.trim();
  if (!trimmed) {
    throw new ApiClientError("Room ID is required.", "contract_mismatch");
  }
  return `/api/room/${encodeURIComponent(trimmed)}/workspace`;
}

function requireNonEmptyParam(raw: string, message: string): string {
  const trimmed = raw.trim();
  if (!trimmed) {
    throw new ApiClientError(message, "contract_mismatch");
  }
  return trimmed;
}

function ensureContract<T>(
  data: unknown,
  guard: (value: unknown) => value is T,
  message: string,
  headers: unknown,
  status: number,
): T {
  if (!guard(data)) {
    throw new ApiClientError(message, "contract_mismatch", {
      requestId: responseRequestId(headers),
      status,
    });
  }
  return data;
}

export function buildWorkspaceRawUrl(
  roomId: string,
  rootId: string,
  path: string,
  cacheBust?: number | string | null,
): string {
  const trimmedRoom = roomId.trim();
  const trimmedPath = path.trim();
  if (!trimmedRoom || !trimmedPath) {
    return "";
  }
  const params = new URLSearchParams({
    root_id: rootId.trim() || "main",
    path: trimmedPath,
  });
  if (cacheBust !== undefined && cacheBust !== null) {
    const token = String(cacheBust).trim();
    if (token) {
      params.set("v", token);
    }
  }
  const raw = `/api/room/${encodeURIComponent(trimmedRoom)}/workspace/raw?${params.toString()}`;
  return resolveRemoteApiUrl(raw);
}

export async function fetchWorkspaceRoots(
  roomId: string,
  options: WorkspaceRequestOptions = {},
): Promise<WorkspaceRootsResponse> {
  const response = await apiClient.get<unknown>(`${workspaceBaseUrl(roomId)}/roots`, {
    signal: options.signal,
  });
  return ensureContract(
    response.data,
    isWorkspaceRootsResponse,
    "Unexpected workspace roots response.",
    response.headers,
    response.status,
  );
}

export async function fetchWorkspaceTree(
  roomId: string,
  options: FetchWorkspaceTreeOptions = {},
): Promise<WorkspaceTreeResponse> {
  const rootId = options.rootId?.trim() || "main";
  const path = options.path ?? "";
  const response = await apiClient.get<unknown>(`${workspaceBaseUrl(roomId)}/tree`, {
    signal: options.signal,
    params: {
      root_id: rootId,
      path,
      ...(options.includeHidden !== undefined ? { include_hidden: options.includeHidden } : {}),
      ...(options.limit !== undefined ? { limit: options.limit } : {}),
    },
  });
  return ensureContract(
    response.data,
    isWorkspaceTreeResponse,
    "Unexpected workspace tree response.",
    response.headers,
    response.status,
  );
}

export async function searchWorkspaceFiles(
  roomId: string,
  options: SearchWorkspaceFilesOptions,
): Promise<WorkspaceSearchResponse> {
  const rootId = options.rootId?.trim();
  const response = await apiClient.get<unknown>(`${workspaceBaseUrl(roomId)}/search`, {
    signal: options.signal,
    params: {
      q: options.query,
      ...(rootId ? { root_id: rootId } : {}),
      ...(options.limit !== undefined ? { limit: options.limit } : {}),
    },
  });
  return ensureContract(
    response.data,
    isWorkspaceSearchResponse,
    "Unexpected workspace search response.",
    response.headers,
    response.status,
  );
}

export async function fetchWorkspaceFile(
  roomId: string,
  options: FetchWorkspaceFileOptions,
): Promise<WorkspaceFileResponse> {
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.get<unknown>(`${workspaceBaseUrl(roomId)}/file`, {
    signal: options.signal,
    params: {
      root_id: rootId,
      path: options.path,
    },
  });
  return ensureContract(
    response.data,
    isWorkspaceFileResponse,
    "Unexpected workspace file response.",
    response.headers,
    response.status,
  );
}

export async function fetchWorkspaceGitChanges(
  roomId: string,
  options: FetchWorkspaceGitChangesOptions = {},
): Promise<WorkspaceGitChangesResponse> {
  const rootId = options.rootId?.trim();
  const response = await apiClient.get<unknown>(`${workspaceBaseUrl(roomId)}/git/changes`, {
    signal: options.signal,
    params: {
      ...(rootId ? { root_id: rootId } : {}),
    },
  });
  return ensureContract(
    response.data,
    isWorkspaceGitChangesResponse,
    "Unexpected workspace git changes response.",
    response.headers,
    response.status,
  );
}

export async function fetchWorkspaceGitDiff(
  roomId: string,
  options: FetchWorkspaceGitDiffOptions,
): Promise<WorkspaceGitDiffResponse> {
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.get<unknown>(`${workspaceBaseUrl(roomId)}/git/diff`, {
    signal: options.signal,
    params: {
      root_id: rootId,
      path: options.path,
    },
  });
  return ensureContract(
    response.data,
    isWorkspaceGitDiffResponse,
    "Unexpected workspace git diff response.",
    response.headers,
    response.status,
  );
}

export async function fetchWorkspaceGitRefs(
  roomId: string,
  options: FetchWorkspaceGitRefsOptions = {},
): Promise<WorkspaceGitRefsResponse> {
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.get<unknown>(`${workspaceBaseUrl(roomId)}/git/refs`, {
    signal: options.signal,
    params: {
      root_id: rootId,
    },
  });
  return ensureContract(
    response.data,
    isWorkspaceGitRefsResponse,
    "Unexpected workspace git refs response.",
    response.headers,
    response.status,
  );
}

function requireOptionalParentIndex(parentIndex: number | undefined): number | undefined {
  if (parentIndex === undefined) {
    return undefined;
  }
  if (!isNonNegativeInteger(parentIndex)) {
    throw new ApiClientError(
      "Commit parent index must be a non-negative integer.",
      "contract_mismatch",
    );
  }
  return parentIndex;
}

function normalizeBranchList(branches: readonly string[] | undefined): string[] {
  if (!branches || branches.length === 0) {
    return [];
  }
  const seen = new Set<string>();
  const normalized: string[] = [];
  for (const raw of branches) {
    const trimmed = raw.trim();
    if (!trimmed || seen.has(trimmed)) {
      continue;
    }
    seen.add(trimmed);
    normalized.push(trimmed);
  }
  return normalized;
}

export async function fetchWorkspaceGitLog(
  roomId: string,
  options: FetchWorkspaceGitLogOptions = {},
): Promise<WorkspaceGitLogResponse> {
  const rootId = options.rootId?.trim() || "main";
  const branch = options.branch?.trim();
  const branches = normalizeBranchList(options.branches);
  const query = options.query?.trim();
  const author = options.author?.trim();
  const path = options.path?.trim();
  const response = await apiClient.get<unknown>(`${workspaceBaseUrl(roomId)}/git/log`, {
    signal: options.signal,
    params: {
      root_id: rootId,
      ...(branch ? { branch } : {}),
      ...(branches.length > 0 ? { branches: branches.join(",") } : {}),
      ...(options.includeRemotes !== undefined ? { include_remotes: options.includeRemotes } : {}),
      ...(query ? { q: query } : {}),
      ...(author ? { author } : {}),
      ...(path ? { path } : {}),
      ...(options.order !== undefined ? { order: options.order } : {}),
      ...(options.firstParent !== undefined ? { first_parent: options.firstParent } : {}),
      ...(options.limit !== undefined ? { limit: options.limit } : {}),
      ...(options.skip !== undefined ? { skip: options.skip } : {}),
    },
  });
  return ensureContract(
    response.data,
    isWorkspaceGitLogResponse,
    "Unexpected workspace git log response.",
    response.headers,
    response.status,
  );
}

export async function fetchWorkspaceGitCommitDetail(
  roomId: string,
  options: FetchWorkspaceGitCommitDetailOptions,
): Promise<WorkspaceGitCommitDetailResponse> {
  const baseUrl = workspaceBaseUrl(roomId);
  const sha = requireNonEmptyParam(options.sha, "Commit SHA is required.");
  const parentIndex = requireOptionalParentIndex(options.parentIndex);
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.get<unknown>(
    `${baseUrl}/git/commits/${encodeURIComponent(sha)}`,
    {
      signal: options.signal,
      params: {
        root_id: rootId,
        ...(parentIndex !== undefined ? { parent_index: parentIndex } : {}),
      },
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitCommitDetailResponse,
    "Unexpected workspace git commit detail response.",
    response.headers,
    response.status,
  );
}

export async function fetchWorkspaceGitCommitDiff(
  roomId: string,
  options: FetchWorkspaceGitCommitDiffOptions,
): Promise<WorkspaceGitCommitDiffResponse> {
  const baseUrl = workspaceBaseUrl(roomId);
  const sha = requireNonEmptyParam(options.sha, "Commit SHA is required.");
  const parentIndex = requireOptionalParentIndex(options.parentIndex);
  const rootId = options.rootId?.trim() || "main";
  const oldPath = options.oldPath?.trim();
  const response = await apiClient.get<unknown>(
    `${baseUrl}/git/commits/${encodeURIComponent(sha)}/diff`,
    {
      signal: options.signal,
      params: {
        root_id: rootId,
        path: options.path,
        ...(oldPath ? { old_path: oldPath } : {}),
        ...(parentIndex !== undefined ? { parent_index: parentIndex } : {}),
      },
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitCommitDiffResponse,
    "Unexpected workspace git commit diff response.",
    response.headers,
    response.status,
  );
}

export async function fetchWorkspaceGitCommitFile(
  roomId: string,
  options: FetchWorkspaceGitCommitFileOptions,
): Promise<WorkspaceGitCommitFileResponse> {
  const baseUrl = workspaceBaseUrl(roomId);
  const sha = requireNonEmptyParam(options.sha, "Commit SHA is required.");
  const path = requireNonEmptyParam(options.path, "File path is required.");
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.get<unknown>(
    `${baseUrl}/git/commits/${encodeURIComponent(sha)}/file`,
    {
      signal: options.signal,
      params: {
        root_id: rootId,
        path,
      },
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitCommitFileResponse,
    "Unexpected workspace git commit file response.",
    response.headers,
    response.status,
  );
}

export async function fetchWorkspaceGitCompare(
  roomId: string,
  options: FetchWorkspaceGitCompareOptions,
): Promise<WorkspaceGitCompareResponse> {
  const baseUrl = workspaceBaseUrl(roomId);
  const base = requireNonEmptyParam(options.base, "Base commit SHA is required.");
  const head = requireNonEmptyParam(options.head, "Head commit SHA or WORKING is required.");
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.get<unknown>(`${baseUrl}/git/compare`, {
    signal: options.signal,
    params: {
      root_id: rootId,
      base,
      head,
    },
  });
  return ensureContract(
    response.data,
    isWorkspaceGitCompareResponse,
    "Unexpected workspace git compare response.",
    response.headers,
    response.status,
  );
}

export async function fetchWorkspaceGitCompareDiff(
  roomId: string,
  options: FetchWorkspaceGitCompareDiffOptions,
): Promise<WorkspaceGitCompareDiffResponse> {
  const baseUrl = workspaceBaseUrl(roomId);
  const base = requireNonEmptyParam(options.base, "Base commit SHA is required.");
  const head = requireNonEmptyParam(options.head, "Head commit SHA or WORKING is required.");
  const path = requireNonEmptyParam(options.path, "File path is required.");
  const rootId = options.rootId?.trim() || "main";
  const oldPath = options.oldPath?.trim();
  const response = await apiClient.get<unknown>(`${baseUrl}/git/compare/diff`, {
    signal: options.signal,
    params: {
      root_id: rootId,
      base,
      head,
      path,
      ...(oldPath ? { old_path: oldPath } : {}),
    },
  });
  return ensureContract(
    response.data,
    isWorkspaceGitCompareDiffResponse,
    "Unexpected workspace git compare diff response.",
    response.headers,
    response.status,
  );
}

export async function fetchWorkspaceGitRemotes(
  roomId: string,
  options: FetchWorkspaceGitRemotesOptions = {},
): Promise<WorkspaceGitRemotesResponse> {
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.get<unknown>(`${workspaceBaseUrl(roomId)}/git/remotes`, {
    signal: options.signal,
    params: {
      root_id: rootId,
    },
  });
  return ensureContract(
    response.data,
    isWorkspaceGitRemotesResponse,
    "Unexpected workspace git remotes response.",
    response.headers,
    response.status,
  );
}

export async function fetchWorkspaceGitStashes(
  roomId: string,
  options: FetchWorkspaceGitStashesOptions = {},
): Promise<WorkspaceGitStashesResponse> {
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.get<unknown>(`${workspaceBaseUrl(roomId)}/git/stashes`, {
    signal: options.signal,
    params: {
      root_id: rootId,
    },
  });
  return ensureContract(
    response.data,
    isWorkspaceGitStashesResponse,
    "Unexpected workspace git stashes response.",
    response.headers,
    response.status,
  );
}

export async function fetchWorkspaceGitStashDetail(
  roomId: string,
  options: FetchWorkspaceGitStashDetailOptions,
): Promise<WorkspaceGitStashDetailResponse> {
  const baseUrl = workspaceBaseUrl(roomId);
  const index = requireStashIndex(options.index);
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.get<unknown>(`${baseUrl}/git/stashes/${index}`, {
    signal: options.signal,
    params: {
      root_id: rootId,
    },
  });
  return ensureContract(
    response.data,
    isWorkspaceGitStashDetailResponse,
    "Unexpected workspace git stash detail response.",
    response.headers,
    response.status,
  );
}

export async function fetchWorkspaceGitStashDiff(
  roomId: string,
  options: FetchWorkspaceGitStashDiffOptions,
): Promise<WorkspaceGitStashDiffResponse> {
  const baseUrl = workspaceBaseUrl(roomId);
  const index = requireStashIndex(options.index);
  const path = requireNonEmptyParam(options.path, "File path is required.");
  const rootId = options.rootId?.trim() || "main";
  const oldPath = options.oldPath?.trim();
  const response = await apiClient.get<unknown>(`${baseUrl}/git/stashes/${index}/diff`, {
    signal: options.signal,
    params: {
      root_id: rootId,
      path,
      ...(oldPath ? { old_path: oldPath } : {}),
    },
  });
  return ensureContract(
    response.data,
    isWorkspaceGitStashDiffResponse,
    "Unexpected workspace git stash diff response.",
    response.headers,
    response.status,
  );
}

export async function fetchWorkspaceGitTagDetail(
  roomId: string,
  options: FetchWorkspaceGitTagDetailOptions,
): Promise<WorkspaceGitTagDetailResponse> {
  const baseUrl = workspaceBaseUrl(roomId);
  const name = requireNonEmptyParam(options.name, "Tag name is required.");
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.get<unknown>(`${baseUrl}/git/tag`, {
    signal: options.signal,
    params: {
      root_id: rootId,
      name,
    },
  });
  return ensureContract(
    response.data,
    isWorkspaceGitTagDetailResponse,
    "Unexpected workspace git tag detail response.",
    response.headers,
    response.status,
  );
}

export async function postWorkspaceGitFetch(
  roomId: string,
  options: PostWorkspaceGitFetchOptions = {},
): Promise<WorkspaceGitWriteResult> {
  const rootId = options.rootId?.trim() || "main";
  const remote = options.remote?.trim();
  const response = await apiClient.post<unknown>(
    `${workspaceBaseUrl(roomId)}/git/fetch`,
    {
      rootId,
      ...(remote ? { remote } : {}),
      ...(options.prune !== undefined ? { prune: options.prune } : {}),
    },
    {
      signal: options.signal,
      timeout: HTTP_TIMEOUT_MS.runtime,
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitWriteResult,
    "Unexpected workspace git fetch response.",
    response.headers,
    response.status,
  );
}

export async function postWorkspaceGitPull(
  roomId: string,
  options: PostWorkspaceGitPullOptions = {},
): Promise<WorkspaceGitWriteResult> {
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.post<unknown>(
    `${workspaceBaseUrl(roomId)}/git/pull`,
    {
      rootId,
      mode: options.mode ?? "ff-only",
    },
    {
      signal: options.signal,
      timeout: HTTP_TIMEOUT_MS.runtime,
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitWriteResult,
    "Unexpected workspace git pull response.",
    response.headers,
    response.status,
  );
}

export async function postWorkspaceGitPush(
  roomId: string,
  options: PostWorkspaceGitPushOptions = {},
): Promise<WorkspaceGitWriteResult> {
  const rootId = options.rootId?.trim() || "main";
  const remote = options.remote?.trim();
  const response = await apiClient.post<unknown>(
    `${workspaceBaseUrl(roomId)}/git/push`,
    {
      rootId,
      ...(remote ? { remote } : {}),
      ...(options.setUpstream !== undefined ? { setUpstream: options.setUpstream } : {}),
      ...(options.forceWithLease !== undefined ? { forceWithLease: options.forceWithLease } : {}),
    },
    {
      signal: options.signal,
      timeout: HTTP_TIMEOUT_MS.runtime,
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitWriteResult,
    "Unexpected workspace git push response.",
    response.headers,
    response.status,
  );
}

export async function postWorkspaceGitStage(
  roomId: string,
  options: PostWorkspaceGitStageOptions = {},
): Promise<WorkspaceGitWriteResult> {
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.post<unknown>(
    `${workspaceBaseUrl(roomId)}/git/stage`,
    {
      rootId,
      ...(options.paths !== undefined ? { paths: options.paths } : {}),
      ...(options.all !== undefined ? { all: options.all } : {}),
    },
    {
      signal: options.signal,
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitWriteResult,
    "Unexpected workspace git stage response.",
    response.headers,
    response.status,
  );
}

export async function postWorkspaceGitUnstage(
  roomId: string,
  options: PostWorkspaceGitUnstageOptions = {},
): Promise<WorkspaceGitWriteResult> {
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.post<unknown>(
    `${workspaceBaseUrl(roomId)}/git/unstage`,
    {
      rootId,
      ...(options.paths !== undefined ? { paths: options.paths } : {}),
      ...(options.all !== undefined ? { all: options.all } : {}),
    },
    {
      signal: options.signal,
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitWriteResult,
    "Unexpected workspace git unstage response.",
    response.headers,
    response.status,
  );
}

export async function postWorkspaceGitDiscard(
  roomId: string,
  options: PostWorkspaceGitDiscardOptions,
): Promise<WorkspaceGitWriteResult> {
  const baseUrl = workspaceBaseUrl(roomId);
  if (
    !Array.isArray(options.paths) ||
    options.paths.length === 0 ||
    options.paths.some((path) => !path.trim())
  ) {
    throw new ApiClientError(
      "At least one non-empty path is required to discard changes.",
      "contract_mismatch",
    );
  }
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.post<unknown>(
    `${baseUrl}/git/discard`,
    {
      rootId,
      paths: options.paths,
    },
    {
      signal: options.signal,
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitWriteResult,
    "Unexpected workspace git discard response.",
    response.headers,
    response.status,
  );
}

export async function postWorkspaceGitCommit(
  roomId: string,
  options: PostWorkspaceGitCommitOptions,
): Promise<WorkspaceGitWriteResult> {
  const baseUrl = workspaceBaseUrl(roomId);
  if (!options.message.trim()) {
    throw new ApiClientError("Commit message is required.", "contract_mismatch");
  }
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.post<unknown>(
    `${baseUrl}/git/commit`,
    {
      rootId,
      message: options.message,
      ...(options.amend !== undefined ? { amend: options.amend } : {}),
    },
    {
      signal: options.signal,
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitWriteResult,
    "Unexpected workspace git commit response.",
    response.headers,
    response.status,
  );
}

export async function postWorkspaceGitCheckout(
  roomId: string,
  options: PostWorkspaceGitCheckoutOptions,
): Promise<WorkspaceGitWriteResult> {
  const baseUrl = workspaceBaseUrl(roomId);
  const targetRef = requireNonEmptyParam(options.ref, "Target ref is required to checkout.");
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.post<unknown>(
    `${baseUrl}/git/checkout`,
    {
      rootId,
      ref: targetRef,
      ...(options.detach !== undefined ? { detach: options.detach } : {}),
    },
    {
      signal: options.signal,
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitWriteResult,
    "Unexpected workspace git checkout response.",
    response.headers,
    response.status,
  );
}

export async function postWorkspaceGitCreateBranch(
  roomId: string,
  options: PostWorkspaceGitCreateBranchOptions,
): Promise<WorkspaceGitWriteResult> {
  const baseUrl = workspaceBaseUrl(roomId);
  const name = requireNonEmptyParam(options.name, "Branch name is required.");
  const startPoint = options.startPoint?.trim();
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.post<unknown>(
    `${baseUrl}/git/branches`,
    {
      rootId,
      name,
      ...(startPoint ? { startPoint } : {}),
      ...(options.checkout !== undefined ? { checkout: options.checkout } : {}),
    },
    {
      signal: options.signal,
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitWriteResult,
    "Unexpected workspace git create branch response.",
    response.headers,
    response.status,
  );
}

export async function postWorkspaceGitDeleteBranch(
  roomId: string,
  options: PostWorkspaceGitDeleteBranchOptions,
): Promise<WorkspaceGitWriteResult> {
  const baseUrl = workspaceBaseUrl(roomId);
  const name = requireNonEmptyParam(options.name, "Branch name is required to delete.");
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.post<unknown>(
    `${baseUrl}/git/branch/delete`,
    {
      rootId,
      name,
      ...(options.force !== undefined ? { force: options.force } : {}),
    },
    {
      signal: options.signal,
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitWriteResult,
    "Unexpected workspace git delete branch response.",
    response.headers,
    response.status,
  );
}

export async function postWorkspaceGitMerge(
  roomId: string,
  options: PostWorkspaceGitMergeOptions,
): Promise<WorkspaceGitWriteResult> {
  const baseUrl = workspaceBaseUrl(roomId);
  const targetRef = requireNonEmptyParam(options.ref, "Target ref is required to merge.");
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.post<unknown>(
    `${baseUrl}/git/merge`,
    {
      rootId,
      ref: targetRef,
    },
    {
      signal: options.signal,
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitWriteResult,
    "Unexpected workspace git merge response.",
    response.headers,
    response.status,
  );
}

export async function postWorkspaceGitCherryPick(
  roomId: string,
  options: PostWorkspaceGitCherryPickOptions,
): Promise<WorkspaceGitWriteResult> {
  const baseUrl = workspaceBaseUrl(roomId);
  const sha = requireNonEmptyParam(options.sha, "Commit SHA is required to cherry-pick.");
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.post<unknown>(
    `${baseUrl}/git/cherry-pick`,
    {
      rootId,
      sha,
    },
    {
      signal: options.signal,
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitWriteResult,
    "Unexpected workspace git cherry-pick response.",
    response.headers,
    response.status,
  );
}

export async function postWorkspaceGitAbort(
  roomId: string,
  options: PostWorkspaceGitAbortOptions = {},
): Promise<WorkspaceGitWriteResult> {
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.post<unknown>(
    `${workspaceBaseUrl(roomId)}/git/abort`,
    {
      rootId,
    },
    {
      signal: options.signal,
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitWriteResult,
    "Unexpected workspace git abort response.",
    response.headers,
    response.status,
  );
}

export async function postWorkspaceGitStashPush(
  roomId: string,
  options: PostWorkspaceGitStashPushOptions = {},
): Promise<WorkspaceGitWriteResult> {
  const rootId = options.rootId?.trim() || "main";
  const message = options.message?.trim();
  const response = await apiClient.post<unknown>(
    `${workspaceBaseUrl(roomId)}/git/stash/push`,
    {
      rootId,
      ...(message ? { message } : {}),
      ...(options.includeUntracked !== undefined
        ? { includeUntracked: options.includeUntracked }
        : {}),
    },
    {
      signal: options.signal,
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitWriteResult,
    "Unexpected workspace git stash push response.",
    response.headers,
    response.status,
  );
}

export async function postWorkspaceGitStashApply(
  roomId: string,
  options: PostWorkspaceGitStashIndexOptions,
): Promise<WorkspaceGitWriteResult> {
  const baseUrl = workspaceBaseUrl(roomId);
  const index = requireStashIndex(options.index);
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.post<unknown>(
    `${baseUrl}/git/stash/apply`,
    {
      rootId,
      index,
    },
    {
      signal: options.signal,
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitWriteResult,
    "Unexpected workspace git stash apply response.",
    response.headers,
    response.status,
  );
}

export async function postWorkspaceGitStashPop(
  roomId: string,
  options: PostWorkspaceGitStashIndexOptions,
): Promise<WorkspaceGitWriteResult> {
  const baseUrl = workspaceBaseUrl(roomId);
  const index = requireStashIndex(options.index);
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.post<unknown>(
    `${baseUrl}/git/stash/pop`,
    {
      rootId,
      index,
    },
    {
      signal: options.signal,
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitWriteResult,
    "Unexpected workspace git stash pop response.",
    response.headers,
    response.status,
  );
}

export async function postWorkspaceGitStashDrop(
  roomId: string,
  options: PostWorkspaceGitStashIndexOptions,
): Promise<WorkspaceGitWriteResult> {
  const baseUrl = workspaceBaseUrl(roomId);
  const index = requireStashIndex(options.index);
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.post<unknown>(
    `${baseUrl}/git/stash/drop`,
    {
      rootId,
      index,
    },
    {
      signal: options.signal,
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitWriteResult,
    "Unexpected workspace git stash drop response.",
    response.headers,
    response.status,
  );
}

export async function postWorkspaceGitStashBranch(
  roomId: string,
  options: PostWorkspaceGitStashBranchOptions,
): Promise<WorkspaceGitWriteResult> {
  const baseUrl = workspaceBaseUrl(roomId);
  const index = requireStashIndex(options.index);
  const name = requireNonEmptyParam(options.name, "Branch name is required.");
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.post<unknown>(
    `${baseUrl}/git/stash/branch`,
    {
      rootId,
      index,
      name,
    },
    {
      signal: options.signal,
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitWriteResult,
    "Unexpected workspace git stash branch response.",
    response.headers,
    response.status,
  );
}

export async function postWorkspaceGitCreateTag(
  roomId: string,
  options: PostWorkspaceGitCreateTagOptions,
): Promise<WorkspaceGitWriteResult> {
  const baseUrl = workspaceBaseUrl(roomId);
  const name = requireNonEmptyParam(options.name, "Tag name is required.");
  const targetSha = options.targetSha?.trim();
  const remote = options.remote?.trim();
  const hasMessage = typeof options.message === "string" && options.message.trim().length > 0;
  if (options.annotated && !hasMessage) {
    throw new ApiClientError("Annotated tag message is required.", "contract_mismatch");
  }
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.post<unknown>(
    `${baseUrl}/git/tags`,
    {
      rootId,
      name,
      ...(targetSha ? { targetSha } : {}),
      ...(options.annotated !== undefined ? { annotated: options.annotated } : {}),
      ...(hasMessage ? { message: options.message } : {}),
      ...(options.push !== undefined ? { push: options.push } : {}),
      ...(remote ? { remote } : {}),
    },
    {
      signal: options.signal,
      timeout: HTTP_TIMEOUT_MS.runtime,
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitWriteResult,
    "Unexpected workspace git create tag response.",
    response.headers,
    response.status,
  );
}

export async function postWorkspaceGitDeleteTag(
  roomId: string,
  options: PostWorkspaceGitDeleteTagOptions,
): Promise<WorkspaceGitWriteResult> {
  const baseUrl = workspaceBaseUrl(roomId);
  const name = requireNonEmptyParam(options.name, "Tag name is required to delete.");
  const remote = options.remote?.trim();
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.post<unknown>(
    `${baseUrl}/git/tag/delete`,
    {
      rootId,
      name,
      ...(options.deleteRemote !== undefined ? { deleteRemote: options.deleteRemote } : {}),
      ...(remote ? { remote } : {}),
    },
    {
      signal: options.signal,
      timeout: HTTP_TIMEOUT_MS.runtime,
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitWriteResult,
    "Unexpected workspace git delete tag response.",
    response.headers,
    response.status,
  );
}

export async function postWorkspaceGitPushTag(
  roomId: string,
  options: PostWorkspaceGitPushTagOptions,
): Promise<WorkspaceGitWriteResult> {
  const baseUrl = workspaceBaseUrl(roomId);
  const name = requireNonEmptyParam(options.name, "Tag name is required to push.");
  const remote = options.remote?.trim();
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.post<unknown>(
    `${baseUrl}/git/tag/push`,
    {
      rootId,
      name,
      ...(remote ? { remote } : {}),
    },
    {
      signal: options.signal,
      timeout: HTTP_TIMEOUT_MS.runtime,
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitWriteResult,
    "Unexpected workspace git push tag response.",
    response.headers,
    response.status,
  );
}

export async function postWorkspaceGitRenameBranch(
  roomId: string,
  options: PostWorkspaceGitRenameBranchOptions,
): Promise<WorkspaceGitWriteResult> {
  const baseUrl = workspaceBaseUrl(roomId);
  const oldName = requireNonEmptyParam(options.oldName, "Old branch name is required.");
  const newName = requireNonEmptyParam(options.newName, "New branch name is required.");
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.post<unknown>(
    `${baseUrl}/git/branch/rename`,
    {
      rootId,
      oldName,
      newName,
    },
    {
      signal: options.signal,
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitWriteResult,
    "Unexpected workspace git rename branch response.",
    response.headers,
    response.status,
  );
}

export async function postWorkspaceGitPushBranch(
  roomId: string,
  options: PostWorkspaceGitPushBranchOptions,
): Promise<WorkspaceGitWriteResult> {
  const baseUrl = workspaceBaseUrl(roomId);
  const name = requireNonEmptyParam(options.name, "Branch name is required to push.");
  const remote = options.remote?.trim();
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.post<unknown>(
    `${baseUrl}/git/branch/push`,
    {
      rootId,
      name,
      ...(remote ? { remote } : {}),
      ...(options.setUpstream !== undefined ? { setUpstream: options.setUpstream } : {}),
      ...(options.forceWithLease !== undefined ? { forceWithLease: options.forceWithLease } : {}),
    },
    {
      signal: options.signal,
      timeout: HTTP_TIMEOUT_MS.runtime,
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitWriteResult,
    "Unexpected workspace git push branch response.",
    response.headers,
    response.status,
  );
}

export async function postWorkspaceGitDeleteRemoteBranch(
  roomId: string,
  options: PostWorkspaceGitDeleteRemoteBranchOptions,
): Promise<WorkspaceGitWriteResult> {
  const baseUrl = workspaceBaseUrl(roomId);
  const remote = requireNonEmptyParam(options.remote, "Remote name is required.");
  const branch = requireNonEmptyParam(options.branch, "Remote branch name is required.");
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.post<unknown>(
    `${baseUrl}/git/remote-branch/delete`,
    {
      rootId,
      remote,
      branch,
    },
    {
      signal: options.signal,
      timeout: HTTP_TIMEOUT_MS.runtime,
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitWriteResult,
    "Unexpected workspace git delete remote branch response.",
    response.headers,
    response.status,
  );
}

export async function postWorkspaceGitRevert(
  roomId: string,
  options: PostWorkspaceGitRevertOptions,
): Promise<WorkspaceGitWriteResult> {
  const baseUrl = workspaceBaseUrl(roomId);
  const sha = requireNonEmptyParam(options.sha, "Commit SHA is required to revert.");
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.post<unknown>(
    `${baseUrl}/git/revert`,
    {
      rootId,
      sha,
    },
    {
      signal: options.signal,
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitWriteResult,
    "Unexpected workspace git revert response.",
    response.headers,
    response.status,
  );
}

export async function postWorkspaceGitRebase(
  roomId: string,
  options: PostWorkspaceGitRebaseOptions,
): Promise<WorkspaceGitWriteResult> {
  const baseUrl = workspaceBaseUrl(roomId);
  const targetRef = requireNonEmptyParam(options.ref, "Target ref is required to rebase.");
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.post<unknown>(
    `${baseUrl}/git/rebase`,
    {
      rootId,
      ref: targetRef,
    },
    {
      signal: options.signal,
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitWriteResult,
    "Unexpected workspace git rebase response.",
    response.headers,
    response.status,
  );
}

export async function postWorkspaceGitReset(
  roomId: string,
  options: PostWorkspaceGitResetOptions,
): Promise<WorkspaceGitWriteResult> {
  const baseUrl = workspaceBaseUrl(roomId);
  const sha = requireNonEmptyParam(options.sha, "Commit SHA is required to reset.");
  if (!isWorkspaceGitResetMode(options.mode)) {
    throw new ApiClientError('Reset mode must be "soft", "mixed", or "hard".', "contract_mismatch");
  }
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.post<unknown>(
    `${baseUrl}/git/reset`,
    {
      rootId,
      sha,
      mode: options.mode,
    },
    {
      signal: options.signal,
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitWriteResult,
    "Unexpected workspace git reset response.",
    response.headers,
    response.status,
  );
}

export async function postWorkspaceGitContinue(
  roomId: string,
  options: PostWorkspaceGitContinueOptions = {},
): Promise<WorkspaceGitWriteResult> {
  const rootId = options.rootId?.trim() || "main";
  const response = await apiClient.post<unknown>(
    `${workspaceBaseUrl(roomId)}/git/continue`,
    {
      rootId,
    },
    {
      signal: options.signal,
    },
  );
  return ensureContract(
    response.data,
    isWorkspaceGitWriteResult,
    "Unexpected workspace git continue response.",
    response.headers,
    response.status,
  );
}
