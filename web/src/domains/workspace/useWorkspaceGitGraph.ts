import { computed, getCurrentScope, onScopeDispose, ref, shallowRef, toValue, watch } from "vue";
import type { MaybeRefOrGetter } from "vue";

import {
  WORKSPACE_GIT_COMPARE_WORKING,
  fetchWorkspaceGitCommitDetail,
  fetchWorkspaceGitCompare,
  fetchWorkspaceGitLog,
  fetchWorkspaceGitRefs,
  fetchWorkspaceGitRemotes,
  fetchWorkspaceGitStashDetail,
  fetchWorkspaceGitStashes,
  postWorkspaceGitFetch,
  postWorkspaceGitPull,
  postWorkspaceGitPush,
} from "@/services/workspaceFilesApi";
import type {
  PostWorkspaceGitFetchOptions,
  PostWorkspaceGitPullOptions,
  PostWorkspaceGitPushOptions,
  WorkspaceBusyAgent,
  WorkspaceGitCommit,
  WorkspaceGitCommitDetailResponse,
  WorkspaceGitCompareResponse,
  WorkspaceGitInProgressOp,
  WorkspaceGitLogOrder,
  WorkspaceGitRef,
  WorkspaceGitRemote,
  WorkspaceGitStash,
  WorkspaceGitStashDetailResponse,
  WorkspaceGitWriteResult,
  WorkspaceRoot,
} from "@/services/workspaceFilesApi";
import {
  appendGitGraphLayout,
  createGitGraphLayoutState,
  type GitGraphLayoutState,
  type GitGraphRowLayout,
} from "./gitGraphLayout";
import { isWorkspaceRequestCanceledError } from "./resolveWorkspaceFileLink";
import { normalizeRelativePath } from "./workspacePaths";

export const DEFAULT_GIT_GRAPH_PAGE_SIZE = 100;
export const DEFAULT_GIT_GRAPH_SEARCH_DEBOUNCE_MS = 220;
const MAX_GIT_GRAPH_PAGE_SIZE = 500;
const MAX_DETAIL_CACHE_ENTRIES = 100;

export type UseWorkspaceGitGraphOptions = {
  roomId: MaybeRefOrGetter<string>;
  roots: MaybeRefOrGetter<readonly WorkspaceRoot[]>;
  activeChannelId?: MaybeRefOrGetter<string | null | undefined>;
  pageSize?: number;
  searchDebounceMs?: number;
  autoLoad?: boolean;
};

export type LoadWorkspaceGitLogOptions = {
  append?: boolean;
};

export type GitGraphCompareTarget = {
  baseSha: string;
  headSha: string | null;
  headIsWorking: boolean;
};

export type StartCompareOptions = {
  headIsWorking?: boolean;
  force?: boolean;
};

function clampPageSize(raw: number | undefined): number {
  if (raw === undefined || !Number.isFinite(raw)) {
    return DEFAULT_GIT_GRAPH_PAGE_SIZE;
  }
  return Math.max(1, Math.min(MAX_GIT_GRAPH_PAGE_SIZE, Math.trunc(raw)));
}

function normalizeParentIndex(raw: number | undefined): number {
  if (raw === undefined || !Number.isInteger(raw) || raw < 0) {
    return 0;
  }
  return raw;
}

function normalizeBranchSelection(branches: readonly string[]): string[] {
  const seen = new Set<string>();
  const result: string[] = [];
  for (const raw of branches) {
    const trimmed = raw.trim();
    if (!trimmed || seen.has(trimmed)) {
      continue;
    }
    seen.add(trimmed);
    result.push(trimmed);
  }
  return result;
}

function areStringArraysEqual(a: readonly string[], b: readonly string[]): boolean {
  if (a.length !== b.length) {
    return false;
  }
  for (let index = 0; index < a.length; index += 1) {
    if (a[index] !== b[index]) {
      return false;
    }
  }
  return true;
}

function normalizePathFilterValue(raw: string | null | undefined): string {
  const trimmed = raw?.trim() ?? "";
  if (!trimmed) {
    return "";
  }
  return normalizeRelativePath(trimmed).replace(/\/+$/, "");
}

function isSameCompareTarget(
  a: GitGraphCompareTarget | null,
  b: GitGraphCompareTarget | null,
): boolean {
  if (a === b) {
    return true;
  }
  if (!a || !b) {
    return false;
  }
  return a.baseSha === b.baseSha && a.headSha === b.headSha && a.headIsWorking === b.headIsWorking;
}

function resolveDefaultRootId(
  roots: readonly WorkspaceRoot[],
  activeChannelId: string | null,
): string | null {
  if (roots.length === 0) {
    return null;
  }
  const channelRoot = activeChannelId
    ? roots.find((root) => root.channelId === activeChannelId)
    : undefined;
  const mainRoot = roots.find((root) => root.kind === "main");
  const firstGitRoot = roots.find((root) => root.isGitRepo);

  if (channelRoot?.isGitRepo) {
    return channelRoot.rootId;
  }
  if (mainRoot?.isGitRepo) {
    return mainRoot.rootId;
  }
  if (firstGitRoot) {
    return firstGitRoot.rootId;
  }
  return channelRoot?.rootId ?? mainRoot?.rootId ?? roots[0]!.rootId;
}

function makeDetailCacheKey(
  roomId: string,
  rootId: string,
  sha: string,
  parentIndex: number,
): string {
  return `${roomId}\0${rootId}\0${sha}\0${parentIndex}`;
}

export function useWorkspaceGitGraph(options: UseWorkspaceGitGraphOptions) {
  const pageSize = clampPageSize(options.pageSize);
  const searchDebounceMs = options.searchDebounceMs ?? DEFAULT_GIT_GRAPH_SEARCH_DEBOUNCE_MS;

  const activeRoomId = computed(() => toValue(options.roomId).trim());
  const activeRoots = computed<readonly WorkspaceRoot[]>(() => toValue(options.roots));
  const activeChannelId = computed(() => toValue(options.activeChannelId)?.trim() || null);

  const rootById = computed(() => {
    const map = new Map<string, WorkspaceRoot>();
    for (const root of activeRoots.value) {
      map.set(root.rootId, root);
    }
    return map;
  });

  const selectedRootId = ref<string | null>(
    resolveDefaultRootId(activeRoots.value, activeChannelId.value),
  );
  const selectedRoot = computed<WorkspaceRoot | null>(() => {
    if (!selectedRootId.value) {
      return null;
    }
    return rootById.value.get(selectedRootId.value) ?? null;
  });
  const isSelectedRootGitRepo = computed(() => Boolean(selectedRoot.value?.isGitRepo));

  const refs = ref<WorkspaceGitRef[]>([]);
  const headBranch = ref<string | null>(null);
  const headSha = ref<string | null>(null);
  const isDetached = ref(false);
  const upstream = ref<string | null>(null);
  const ahead = ref(0);
  const behind = ref(0);
  const inProgressOp = ref<WorkspaceGitInProgressOp | null>(null);
  const busyAgents = ref<WorkspaceBusyAgent[]>([]);
  const syncOperation = ref<"fetch" | "pull" | "push" | null>(null);
  const isSyncing = computed(() => syncOperation.value !== null);
  const refsLoading = ref(false);
  const refsError = ref<unknown>(null);

  const selectedBranches = ref<string[]>([]);
  const selectedBranch = computed<string | null>(() =>
    selectedBranches.value.length === 1 ? selectedBranches.value[0]! : null,
  );
  const includeRemotes = ref(true);
  const commitOrder = ref<WorkspaceGitLogOrder>("topo");
  const firstParent = ref(false);
  const searchQuery = ref("");
  const activeSearchQuery = ref("");
  const authorQuery = ref("");
  const activeAuthorQuery = ref("");
  const pathFilter = ref("");
  const activePathFilter = ref("");

  const hasActiveFilters = computed(
    () =>
      selectedBranches.value.length > 0 ||
      activeSearchQuery.value.length > 0 ||
      activeAuthorQuery.value.length > 0 ||
      activePathFilter.value.length > 0 ||
      commitOrder.value !== "topo" ||
      firstParent.value,
  );

  const commits = shallowRef<WorkspaceGitCommit[]>([]);
  const layoutRows = shallowRef<GitGraphRowLayout[]>([]);
  const maxLanes = ref(0);
  const hasMore = ref(false);
  const nextSkip = ref(0);
  const logLoading = ref(false);
  const logLoadingMore = ref(false);
  const logError = ref<unknown>(null);

  const selectedCommitSha = ref<string | null>(null);
  const selectedParentIndex = ref(0);
  const commitDetail = shallowRef<WorkspaceGitCommitDetailResponse | null>(null);
  const commitDetailLoading = ref(false);
  const commitDetailError = ref<unknown>(null);

  const compareTarget = ref<GitGraphCompareTarget | null>(null);
  const compareAnchorSha = ref<string | null>(null);
  const compareDetail = shallowRef<WorkspaceGitCompareResponse | null>(null);
  const compareLoading = ref(false);
  const compareError = ref<unknown>(null);
  const isComparing = computed(() => compareTarget.value !== null);

  const uncommittedSelected = ref(false);

  const remotes = ref<WorkspaceGitRemote[]>([]);
  const remotesLoading = ref(false);
  const remotesError = ref<unknown>(null);

  const stashes = ref<WorkspaceGitStash[]>([]);
  const stashesLoading = ref(false);
  const stashesError = ref<unknown>(null);
  const showStashes = ref(true);

  const selectedStashIndex = ref<number | null>(null);
  const stashDetail = shallowRef<WorkspaceGitStashDetailResponse | null>(null);
  const stashDetailLoading = ref(false);
  const stashDetailError = ref<unknown>(null);

  const selectedStash = computed<WorkspaceGitStash | null>(() => {
    if (selectedStashIndex.value === null) {
      return null;
    }
    return stashes.value.find((item) => item.index === selectedStashIndex.value) ?? null;
  });

  const localBranches = computed(() => refs.value.filter((item) => item.kind === "local"));
  const remoteBranches = computed(() => refs.value.filter((item) => item.kind === "remote"));
  const tags = computed(() => refs.value.filter((item) => item.kind === "tag"));

  const layoutBySha = computed(() => {
    const map = new Map<string, GitGraphRowLayout>();
    for (const row of layoutRows.value) {
      map.set(row.sha, row);
    }
    return map;
  });

  const selectedCommit = computed<WorkspaceGitCommit | null>(() => {
    if (!selectedCommitSha.value) {
      return null;
    }
    return commits.value.find((commit) => commit.sha === selectedCommitSha.value) ?? null;
  });

  let layoutState: GitGraphLayoutState = createGitGraphLayoutState();
  let loadedCommitShas = new Set<string>();
  const detailCache = new Map<string, WorkspaceGitCommitDetailResponse>();

  let manualRootSelection = false;
  let lastLoadedContextKey: string | null = null;
  let disposed = false;

  let refsRequestSeq = 0;
  let logRequestSeq = 0;
  let detailRequestSeq = 0;
  let compareRequestSeq = 0;
  let remotesRequestSeq = 0;
  let stashesRequestSeq = 0;
  let stashDetailRequestSeq = 0;

  let refsController: AbortController | null = null;
  let logController: AbortController | null = null;
  let detailController: AbortController | null = null;
  let compareController: AbortController | null = null;
  let remotesController: AbortController | null = null;
  let stashesController: AbortController | null = null;
  let stashDetailController: AbortController | null = null;
  let syncController: AbortController | null = null;
  let searchTimer: ReturnType<typeof setTimeout> | null = null;
  let authorTimer: ReturnType<typeof setTimeout> | null = null;

  function clearSearchTimer(): void {
    if (searchTimer !== null) {
      clearTimeout(searchTimer);
      searchTimer = null;
    }
  }

  function clearAuthorTimer(): void {
    if (authorTimer !== null) {
      clearTimeout(authorTimer);
      authorTimer = null;
    }
  }

  function flushPendingFilterInputs(): void {
    clearSearchTimer();
    clearAuthorTimer();
    activeSearchQuery.value = searchQuery.value.trim();
    activeAuthorQuery.value = authorQuery.value.trim();
  }

  function abortRefs(): void {
    refsController?.abort();
    refsController = null;
  }

  function abortLog(): void {
    logController?.abort();
    logController = null;
  }

  function abortDetail(): void {
    detailController?.abort();
    detailController = null;
  }

  function abortCompare(): void {
    compareController?.abort();
    compareController = null;
  }

  function abortRemotes(): void {
    remotesController?.abort();
    remotesController = null;
  }

  function abortStashes(): void {
    stashesController?.abort();
    stashesController = null;
  }

  function abortStashDetail(): void {
    stashDetailController?.abort();
    stashDetailController = null;
  }

  function abortSync(): void {
    syncController?.abort();
    syncController = null;
    syncOperation.value = null;
  }

  function abortAll(): void {
    clearSearchTimer();
    clearAuthorTimer();
    abortRefs();
    abortLog();
    abortDetail();
    abortCompare();
    abortRemotes();
    abortStashes();
    abortStashDetail();
    abortSync();
  }

  function clearDetailState(): void {
    abortDetail();
    detailRequestSeq += 1;
    selectedCommitSha.value = null;
    selectedParentIndex.value = 0;
    commitDetail.value = null;
    commitDetailLoading.value = false;
    commitDetailError.value = null;
  }

  function clearCompareActiveState(): void {
    abortCompare();
    compareRequestSeq += 1;
    compareTarget.value = null;
    compareDetail.value = null;
    compareLoading.value = false;
    compareError.value = null;
  }

  function clearCompare(): void {
    clearCompareActiveState();
    compareAnchorSha.value = null;
  }

  function clearRemotesData(): void {
    abortRemotes();
    remotesRequestSeq += 1;
    remotes.value = [];
    remotesLoading.value = false;
    remotesError.value = null;
  }

  function clearStashesData(): void {
    abortStashes();
    stashesRequestSeq += 1;
    stashes.value = [];
    stashesLoading.value = false;
    stashesError.value = null;
  }

  function clearStashDetailState(): void {
    abortStashDetail();
    stashDetailRequestSeq += 1;
    selectedStashIndex.value = null;
    stashDetail.value = null;
    stashDetailLoading.value = false;
    stashDetailError.value = null;
  }

  function clearDetailCache(): void {
    detailCache.clear();
  }

  function setCachedDetail(
    roomId: string,
    rootId: string,
    sha: string,
    parentIndex: number,
    detail: WorkspaceGitCommitDetailResponse,
  ): void {
    const key = makeDetailCacheKey(roomId, rootId, sha, parentIndex);
    if (detailCache.has(key)) {
      detailCache.delete(key);
    } else if (detailCache.size >= MAX_DETAIL_CACHE_ENTRIES) {
      const oldestKey = detailCache.keys().next().value;
      if (oldestKey !== undefined) {
        detailCache.delete(oldestKey);
      }
    }
    detailCache.set(key, detail);
  }

  function clearRefsData(): void {
    abortRefs();
    refsRequestSeq += 1;
    refs.value = [];
    headBranch.value = null;
    headSha.value = null;
    isDetached.value = false;
    upstream.value = null;
    ahead.value = 0;
    behind.value = 0;
    inProgressOp.value = null;
    busyAgents.value = [];
    refsLoading.value = false;
    refsError.value = null;
  }

  function clearLogData(): void {
    abortLog();
    logRequestSeq += 1;
    layoutState = createGitGraphLayoutState();
    loadedCommitShas = new Set<string>();
    commits.value = [];
    layoutRows.value = [];
    maxLanes.value = 0;
    hasMore.value = false;
    nextSkip.value = 0;
    logLoading.value = false;
    logLoadingMore.value = false;
    logError.value = null;
  }

  function resetState(): void {
    clearSearchTimer();
    clearAuthorTimer();
    abortSync();
    clearRefsData();
    clearLogData();
    clearDetailState();
    clearCompare();
    clearRemotesData();
    clearStashesData();
    clearStashDetailState();
    clearDetailCache();
    uncommittedSelected.value = false;
    showStashes.value = true;
    selectedBranches.value = [];
    commitOrder.value = "topo";
    firstParent.value = false;
    searchQuery.value = "";
    activeSearchQuery.value = "";
    authorQuery.value = "";
    activeAuthorQuery.value = "";
    pathFilter.value = "";
    activePathFilter.value = "";
    lastLoadedContextKey = null;
  }

  function currentContextKey(roomId: string, root: WorkspaceRoot | null): string | null {
    if (!roomId || !root) {
      return null;
    }
    return `${roomId}\0${root.rootId}\0${root.isGitRepo ? "1" : "0"}\0${root.path}`;
  }

  async function loadRefs(): Promise<void> {
    const roomId = activeRoomId.value;
    const rootId = selectedRootId.value;
    if (disposed || !roomId || !rootId || !isSelectedRootGitRepo.value) {
      clearRefsData();
      return;
    }

    abortRefs();
    lastLoadedContextKey = currentContextKey(roomId, selectedRoot.value);
    const controller = new AbortController();
    refsController = controller;
    const seq = ++refsRequestSeq;
    refsLoading.value = true;
    refsError.value = null;

    try {
      const response = await fetchWorkspaceGitRefs(roomId, {
        rootId,
        signal: controller.signal,
      });
      if (
        disposed ||
        seq !== refsRequestSeq ||
        controller.signal.aborted ||
        activeRoomId.value !== roomId ||
        selectedRootId.value !== rootId
      ) {
        return;
      }
      refs.value = response.refs;
      headBranch.value = response.headBranch;
      headSha.value = response.headSha;
      isDetached.value = response.isDetached;
      upstream.value = response.upstream ?? null;
      ahead.value = response.ahead ?? 0;
      behind.value = response.behind ?? 0;
      inProgressOp.value = response.inProgressOp ?? null;
      busyAgents.value = response.busyAgents ?? [];
    } catch (error) {
      if (
        disposed ||
        seq !== refsRequestSeq ||
        controller.signal.aborted ||
        isWorkspaceRequestCanceledError(error)
      ) {
        return;
      }
      refsError.value = error;
    } finally {
      if (seq === refsRequestSeq) {
        refsLoading.value = false;
        if (refsController === controller) {
          refsController = null;
        }
      }
    }
  }

  async function loadLog(loadOptions: LoadWorkspaceGitLogOptions = {}): Promise<void> {
    const append = Boolean(loadOptions.append);
    const roomId = activeRoomId.value;
    const rootId = selectedRootId.value;
    if (disposed || !roomId || !rootId || !isSelectedRootGitRepo.value) {
      if (!append) {
        clearLogData();
      }
      return;
    }

    if (append && (!hasMore.value || logLoading.value || logLoadingMore.value)) {
      return;
    }

    if (!append) {
      abortLog();
      logLoadingMore.value = false;
    }

    lastLoadedContextKey = currentContextKey(roomId, selectedRoot.value);
    const controller = new AbortController();
    logController = controller;
    const seq = ++logRequestSeq;
    const requestedSkip = append ? nextSkip.value : 0;
    const requestedBranches = [...selectedBranches.value];
    const requestedIncludeRemotes = includeRemotes.value;
    const requestedOrder = commitOrder.value;
    const requestedFirstParent = firstParent.value;
    const requestedQuery = activeSearchQuery.value;
    const requestedAuthor = activeAuthorQuery.value;
    const requestedPath = activePathFilter.value;

    if (append) {
      logLoadingMore.value = true;
    } else {
      logLoading.value = true;
    }
    logError.value = null;

    try {
      const response = await fetchWorkspaceGitLog(roomId, {
        rootId,
        ...(requestedBranches.length === 1
          ? { branch: requestedBranches[0] }
          : requestedBranches.length > 1
            ? { branches: requestedBranches }
            : {}),
        includeRemotes: requestedIncludeRemotes,
        order: requestedOrder,
        firstParent: requestedFirstParent,
        ...(requestedQuery ? { query: requestedQuery } : {}),
        ...(requestedAuthor ? { author: requestedAuthor } : {}),
        ...(requestedPath ? { path: requestedPath } : {}),
        limit: pageSize,
        skip: requestedSkip,
        signal: controller.signal,
      });
      if (
        disposed ||
        seq !== logRequestSeq ||
        controller.signal.aborted ||
        activeRoomId.value !== roomId ||
        selectedRootId.value !== rootId
      ) {
        return;
      }

      headBranch.value = response.headBranch;
      headSha.value = response.headSha;
      isDetached.value = response.isDetached;
      hasMore.value = response.hasMore;
      nextSkip.value = response.nextSkip;

      if (append) {
        const freshCommits: WorkspaceGitCommit[] = [];
        for (const commit of response.commits) {
          if (!loadedCommitShas.has(commit.sha)) {
            loadedCommitShas.add(commit.sha);
            freshCommits.push(commit);
          }
        }
        if (freshCommits.length > 0) {
          const appended = appendGitGraphLayout(layoutState, freshCommits);
          commits.value = [...commits.value, ...freshCommits];
          layoutRows.value = [...layoutRows.value, ...appended.rows];
          maxLanes.value = appended.maxLanes;
        }
      } else {
        const freshLayoutState = createGitGraphLayoutState();
        const freshSeen = new Set<string>();
        const uniqueCommits: WorkspaceGitCommit[] = [];
        for (const commit of response.commits) {
          if (!freshSeen.has(commit.sha)) {
            freshSeen.add(commit.sha);
            uniqueCommits.push(commit);
          }
        }
        const computedLayout = appendGitGraphLayout(freshLayoutState, uniqueCommits);
        layoutState = freshLayoutState;
        loadedCommitShas = freshSeen;
        commits.value = uniqueCommits;
        layoutRows.value = computedLayout.rows;
        maxLanes.value = computedLayout.maxLanes;
      }
    } catch (error) {
      if (
        disposed ||
        seq !== logRequestSeq ||
        controller.signal.aborted ||
        isWorkspaceRequestCanceledError(error)
      ) {
        return;
      }
      logError.value = error;
    } finally {
      if (seq === logRequestSeq) {
        if (append) {
          logLoadingMore.value = false;
        } else {
          logLoading.value = false;
        }
        if (logController === controller) {
          logController = null;
        }
      }
    }
  }

  async function loadMore(): Promise<void> {
    await loadLog({ append: true });
  }

  async function loadCommitDetail(
    sha: string,
    force = false,
    parentIndex = selectedParentIndex.value,
  ): Promise<void> {
    const trimmedSha = sha.trim();
    const normalizedParentIndex = normalizeParentIndex(parentIndex);
    const roomId = activeRoomId.value;
    const rootId = selectedRootId.value;
    if (disposed || !trimmedSha || !roomId || !rootId || !isSelectedRootGitRepo.value) {
      return;
    }

    abortDetail();
    const seq = ++detailRequestSeq;
    const cacheKey = makeDetailCacheKey(roomId, rootId, trimmedSha, normalizedParentIndex);

    if (!force) {
      const cached = detailCache.get(cacheKey);
      if (cached) {
        commitDetail.value = cached;
        commitDetailLoading.value = false;
        commitDetailError.value = null;
        return;
      }
    }

    const controller = new AbortController();
    detailController = controller;
    commitDetail.value = null;
    commitDetailLoading.value = true;
    commitDetailError.value = null;

    try {
      const detail = await fetchWorkspaceGitCommitDetail(roomId, {
        rootId,
        sha: trimmedSha,
        ...(normalizedParentIndex > 0 ? { parentIndex: normalizedParentIndex } : {}),
        signal: controller.signal,
      });
      if (
        disposed ||
        seq !== detailRequestSeq ||
        controller.signal.aborted ||
        activeRoomId.value !== roomId ||
        selectedRootId.value !== rootId ||
        selectedCommitSha.value !== trimmedSha ||
        selectedParentIndex.value !== normalizedParentIndex
      ) {
        return;
      }
      setCachedDetail(roomId, rootId, trimmedSha, normalizedParentIndex, detail);
      commitDetail.value = detail;
    } catch (error) {
      if (
        disposed ||
        seq !== detailRequestSeq ||
        controller.signal.aborted ||
        isWorkspaceRequestCanceledError(error)
      ) {
        return;
      }
      commitDetailError.value = error;
    } finally {
      if (seq === detailRequestSeq) {
        commitDetailLoading.value = false;
        if (detailController === controller) {
          detailController = null;
        }
      }
    }
  }

  async function loadRemotes(): Promise<void> {
    const roomId = activeRoomId.value;
    const rootId = selectedRootId.value;
    if (disposed || !roomId || !rootId || !isSelectedRootGitRepo.value) {
      clearRemotesData();
      return;
    }

    abortRemotes();
    const controller = new AbortController();
    remotesController = controller;
    const seq = ++remotesRequestSeq;
    remotesLoading.value = true;
    remotesError.value = null;

    try {
      const response = await fetchWorkspaceGitRemotes(roomId, {
        rootId,
        signal: controller.signal,
      });
      if (
        disposed ||
        seq !== remotesRequestSeq ||
        controller.signal.aborted ||
        activeRoomId.value !== roomId ||
        selectedRootId.value !== rootId
      ) {
        return;
      }
      remotes.value = Array.isArray(response?.remotes) ? response.remotes : [];
    } catch (error) {
      if (
        disposed ||
        seq !== remotesRequestSeq ||
        controller.signal.aborted ||
        isWorkspaceRequestCanceledError(error)
      ) {
        return;
      }
      remotesError.value = error;
    } finally {
      if (seq === remotesRequestSeq) {
        remotesLoading.value = false;
        if (remotesController === controller) {
          remotesController = null;
        }
      }
    }
  }

  async function loadStashes(): Promise<void> {
    const roomId = activeRoomId.value;
    const rootId = selectedRootId.value;
    if (disposed || !roomId || !rootId || !isSelectedRootGitRepo.value) {
      clearStashesData();
      clearStashDetailState();
      return;
    }

    abortStashes();
    const controller = new AbortController();
    stashesController = controller;
    const seq = ++stashesRequestSeq;
    stashesLoading.value = true;
    stashesError.value = null;

    try {
      const response = await fetchWorkspaceGitStashes(roomId, {
        rootId,
        signal: controller.signal,
      });
      if (
        disposed ||
        seq !== stashesRequestSeq ||
        controller.signal.aborted ||
        activeRoomId.value !== roomId ||
        selectedRootId.value !== rootId
      ) {
        return;
      }
      const nextStashes = Array.isArray(response?.stashes) ? response.stashes : [];
      stashes.value = nextStashes;
      if (
        selectedStashIndex.value !== null &&
        !nextStashes.some((item) => item.index === selectedStashIndex.value)
      ) {
        clearStashDetailState();
      }
    } catch (error) {
      if (
        disposed ||
        seq !== stashesRequestSeq ||
        controller.signal.aborted ||
        isWorkspaceRequestCanceledError(error)
      ) {
        return;
      }
      stashesError.value = error;
    } finally {
      if (seq === stashesRequestSeq) {
        stashesLoading.value = false;
        if (stashesController === controller) {
          stashesController = null;
        }
      }
    }
  }

  async function loadStashDetail(index: number, force = false): Promise<void> {
    const roomId = activeRoomId.value;
    const rootId = selectedRootId.value;
    if (
      disposed ||
      !Number.isInteger(index) ||
      index < 0 ||
      !roomId ||
      !rootId ||
      !isSelectedRootGitRepo.value
    ) {
      return;
    }

    if (
      !force &&
      stashDetail.value &&
      stashDetail.value.rootId === rootId &&
      stashDetail.value.index === index &&
      !stashDetailError.value
    ) {
      return;
    }

    abortStashDetail();
    const controller = new AbortController();
    stashDetailController = controller;
    const seq = ++stashDetailRequestSeq;
    stashDetail.value = null;
    stashDetailLoading.value = true;
    stashDetailError.value = null;

    try {
      const detail = await fetchWorkspaceGitStashDetail(roomId, {
        rootId,
        index,
        signal: controller.signal,
      });
      if (
        disposed ||
        seq !== stashDetailRequestSeq ||
        controller.signal.aborted ||
        activeRoomId.value !== roomId ||
        selectedRootId.value !== rootId ||
        selectedStashIndex.value !== index
      ) {
        return;
      }
      stashDetail.value = detail;
    } catch (error) {
      if (
        disposed ||
        seq !== stashDetailRequestSeq ||
        controller.signal.aborted ||
        isWorkspaceRequestCanceledError(error)
      ) {
        return;
      }
      stashDetailError.value = error;
    } finally {
      if (seq === stashDetailRequestSeq) {
        stashDetailLoading.value = false;
        if (stashDetailController === controller) {
          stashDetailController = null;
        }
      }
    }
  }

  async function selectStash(index: number | null): Promise<void> {
    if (index === null || !Number.isInteger(index) || index < 0) {
      clearStashDetailState();
      return;
    }
    clearDetailState();
    clearCompareActiveState();
    uncommittedSelected.value = false;
    selectedStashIndex.value = index;
    await loadStashDetail(index, false);
  }

  function setShowStashes(value: boolean): void {
    showStashes.value = value;
    if (!value && selectedStashIndex.value !== null) {
      clearStashDetailState();
    }
  }

  async function selectCommit(sha: string | null, parentIndex = 0): Promise<void> {
    const trimmed = sha?.trim() || null;
    if (!trimmed) {
      clearDetailState();
      return;
    }
    clearCompareActiveState();
    clearStashDetailState();
    uncommittedSelected.value = false;
    const normalizedParentIndex = normalizeParentIndex(parentIndex);
    selectedCommitSha.value = trimmed;
    selectedParentIndex.value = normalizedParentIndex;
    await loadCommitDetail(trimmed, false, normalizedParentIndex);
  }

  async function selectCommitParentIndex(index: number): Promise<void> {
    const sha = selectedCommitSha.value;
    if (!sha || !Number.isInteger(index) || index < 0) {
      return;
    }
    const knownParents =
      commitDetail.value?.sha === sha ? commitDetail.value.parents : selectedCommit.value?.parents;
    if (knownParents) {
      if (knownParents.length === 0 && index > 0) {
        return;
      }
      if (knownParents.length > 0 && index >= knownParents.length) {
        return;
      }
    }
    if (
      selectedParentIndex.value === index &&
      commitDetail.value?.sha === sha &&
      (commitDetail.value.parentIndex ?? 0) === index &&
      !commitDetailError.value
    ) {
      return;
    }
    selectedParentIndex.value = index;
    await loadCommitDetail(sha, false, index);
  }

  async function loadCompare(target: GitGraphCompareTarget): Promise<void> {
    const roomId = activeRoomId.value;
    const rootId = selectedRootId.value;
    if (disposed || !roomId || !rootId || !isSelectedRootGitRepo.value) {
      clearCompareActiveState();
      return;
    }

    abortCompare();
    const controller = new AbortController();
    compareController = controller;
    const seq = ++compareRequestSeq;
    compareDetail.value = null;
    compareLoading.value = true;
    compareError.value = null;

    try {
      const response = await fetchWorkspaceGitCompare(roomId, {
        rootId,
        base: target.baseSha,
        head: target.headIsWorking ? WORKSPACE_GIT_COMPARE_WORKING : target.headSha!,
        signal: controller.signal,
      });
      if (
        disposed ||
        seq !== compareRequestSeq ||
        controller.signal.aborted ||
        activeRoomId.value !== roomId ||
        selectedRootId.value !== rootId ||
        !isSameCompareTarget(compareTarget.value, target)
      ) {
        return;
      }
      compareDetail.value = response;
    } catch (error) {
      if (
        disposed ||
        seq !== compareRequestSeq ||
        controller.signal.aborted ||
        isWorkspaceRequestCanceledError(error)
      ) {
        return;
      }
      compareError.value = error;
    } finally {
      if (seq === compareRequestSeq) {
        compareLoading.value = false;
        if (compareController === controller) {
          compareController = null;
        }
      }
    }
  }

  async function startCompare(
    baseSha: string,
    headSha: string | null,
    compareOptions: StartCompareOptions = {},
  ): Promise<void> {
    const base = baseSha.trim();
    const headIsWorking =
      Boolean(compareOptions.headIsWorking) ||
      headSha === null ||
      headSha.trim().toUpperCase() === WORKSPACE_GIT_COMPARE_WORKING;
    const head = headIsWorking ? null : headSha.trim();
    if (!base || (!headIsWorking && (!head || head === base))) {
      return;
    }

    const nextTarget: GitGraphCompareTarget = {
      baseSha: base,
      headSha: head,
      headIsWorking,
    };

    clearDetailState();
    clearStashDetailState();
    uncommittedSelected.value = false;
    compareAnchorSha.value = null;

    if (
      !compareOptions.force &&
      isSameCompareTarget(compareTarget.value, nextTarget) &&
      compareDetail.value !== null &&
      !compareError.value
    ) {
      return;
    }

    compareTarget.value = nextTarget;
    await loadCompare(nextTarget);
  }

  async function compareWithWorking(baseSha: string, force = false): Promise<void> {
    await startCompare(baseSha, null, { headIsWorking: true, force });
  }

  async function toggleCompareCommit(sha: string): Promise<void> {
    const trimmed = sha.trim();
    if (!trimmed) {
      return;
    }

    if (uncommittedSelected.value) {
      await compareWithWorking(trimmed);
      return;
    }

    const currentTarget = compareTarget.value;
    if (currentTarget) {
      if (trimmed === currentTarget.baseSha) {
        const remaining = currentTarget.headIsWorking ? null : currentTarget.headSha;
        clearCompareActiveState();
        compareAnchorSha.value = remaining;
        return;
      }
      if (!currentTarget.headIsWorking && trimmed === currentTarget.headSha) {
        clearCompareActiveState();
        compareAnchorSha.value = currentTarget.baseSha;
        return;
      }
      await startCompare(currentTarget.baseSha, trimmed, { headIsWorking: false });
      return;
    }

    const anchor = compareAnchorSha.value;
    if (anchor) {
      if (anchor === trimmed) {
        compareAnchorSha.value = null;
        return;
      }
      await startCompare(anchor, trimmed, { headIsWorking: false });
      return;
    }

    const selected = selectedCommitSha.value;
    if (selected && selected !== trimmed) {
      await startCompare(selected, trimmed, { headIsWorking: false });
      return;
    }

    compareAnchorSha.value = trimmed;
  }

  async function swapCompareDirection(): Promise<void> {
    const current = compareTarget.value;
    if (!current || current.headIsWorking || !current.headSha) {
      return;
    }
    await startCompare(current.headSha, current.baseSha, { headIsWorking: false });
  }

  function setCompareAnchor(sha: string | null): void {
    compareAnchorSha.value = sha?.trim() || null;
  }

  function selectUncommitted(selected = true): void {
    if (!selected) {
      uncommittedSelected.value = false;
      return;
    }
    clearDetailState();
    clearCompareActiveState();
    clearStashDetailState();
    uncommittedSelected.value = true;
  }

  async function loadCurrentRootData(): Promise<void> {
    lastLoadedContextKey = currentContextKey(activeRoomId.value, selectedRoot.value);
    if (!activeRoomId.value || !selectedRootId.value || !isSelectedRootGitRepo.value) {
      clearDetailState();
      clearCompare();
      clearRemotesData();
      clearStashesData();
      clearStashDetailState();
      uncommittedSelected.value = false;
      clearRefsData();
      clearLogData();
      return;
    }
    await Promise.all([loadRefs(), loadLog({ append: false }), loadRemotes(), loadStashes()]);
  }

  async function refresh(): Promise<void> {
    flushPendingFilterInputs();
    clearDetailCache();
    const pendingSha = selectedCommitSha.value;
    const pendingParentIndex = selectedParentIndex.value;
    const pendingCompare = compareTarget.value ? { ...compareTarget.value } : null;
    const hadSelectedStash = selectedStashIndex.value !== null;
    const tasks: Promise<void>[] = [loadCurrentRootData()];
    if (activeRoomId.value && selectedRootId.value && isSelectedRootGitRepo.value) {
      if (pendingSha) {
        tasks.push(loadCommitDetail(pendingSha, true, pendingParentIndex));
      } else if (pendingCompare) {
        tasks.push(loadCompare(pendingCompare));
      }
    }
    await Promise.all(tasks);
    if (
      !disposed &&
      hadSelectedStash &&
      selectedStashIndex.value !== null &&
      activeRoomId.value &&
      selectedRootId.value &&
      isSelectedRootGitRepo.value
    ) {
      await loadStashDetail(selectedStashIndex.value, true);
    }
  }

  function applyWriteResultStatus(result: WorkspaceGitWriteResult): void {
    if (disposed || result.rootId !== selectedRootId.value) {
      return;
    }
    headBranch.value = result.headBranch;
    headSha.value = result.headSha;
    upstream.value = result.upstream;
    ahead.value = result.ahead;
    behind.value = result.behind;
    inProgressOp.value = result.inProgressOp;
  }

  async function runRemoteSync(
    op: "fetch" | "pull" | "push",
    executor: (
      roomId: string,
      rootId: string,
      signal: AbortSignal,
    ) => Promise<WorkspaceGitWriteResult>,
  ): Promise<WorkspaceGitWriteResult> {
    const roomId = activeRoomId.value;
    const rootId = selectedRootId.value;
    if (disposed || !roomId || !rootId || !isSelectedRootGitRepo.value) {
      throw new Error("No Git repository selected.");
    }
    if (syncOperation.value !== null) {
      throw new Error("Another Git sync operation is already in progress.");
    }

    const controller = new AbortController();
    syncController = controller;
    syncOperation.value = op;

    try {
      const result = await executor(roomId, rootId, controller.signal);
      if (
        !disposed &&
        !controller.signal.aborted &&
        activeRoomId.value === roomId &&
        selectedRootId.value === rootId
      ) {
        applyWriteResultStatus(result);
      }
      return result;
    } finally {
      if (syncController === controller) {
        syncController = null;
        syncOperation.value = null;
      }
    }
  }

  async function fetchRemote(
    fetchOptions: Omit<PostWorkspaceGitFetchOptions, "rootId" | "signal"> = {},
  ): Promise<WorkspaceGitWriteResult> {
    return runRemoteSync("fetch", (roomId, rootId, signal) =>
      postWorkspaceGitFetch(roomId, { ...fetchOptions, rootId, signal }),
    );
  }

  async function pullRemote(
    pullOptions: Omit<PostWorkspaceGitPullOptions, "rootId" | "signal"> = {},
  ): Promise<WorkspaceGitWriteResult> {
    return runRemoteSync("pull", (roomId, rootId, signal) =>
      postWorkspaceGitPull(roomId, { ...pullOptions, rootId, signal }),
    );
  }

  async function pushRemote(
    pushOptions: Omit<PostWorkspaceGitPushOptions, "rootId" | "signal"> = {},
  ): Promise<WorkspaceGitWriteResult> {
    return runRemoteSync("push", (roomId, rootId, signal) =>
      postWorkspaceGitPush(roomId, { ...pushOptions, rootId, signal }),
    );
  }

  async function selectRoot(rootId: string): Promise<void> {
    const trimmed = rootId.trim();
    if (!trimmed || !rootById.value.has(trimmed)) {
      return;
    }
    if (selectedRootId.value === trimmed) {
      return;
    }
    manualRootSelection = true;
    abortSync();
    flushPendingFilterInputs();
    selectedRootId.value = trimmed;
    selectedBranches.value = [];
    pathFilter.value = "";
    activePathFilter.value = "";
    uncommittedSelected.value = false;
    clearDetailState();
    clearCompare();
    clearRemotesData();
    clearStashesData();
    clearStashDetailState();
    clearRefsData();
    clearLogData();
    await loadCurrentRootData();
  }

  async function setBranches(branches: readonly string[]): Promise<void> {
    const normalized = normalizeBranchSelection(branches);
    if (areStringArraysEqual(selectedBranches.value, normalized)) {
      return;
    }
    selectedBranches.value = normalized;
    clearDetailState();
    await loadLog({ append: false });
  }

  async function setBranch(branch: string | null): Promise<void> {
    const normalized = branch?.trim() || null;
    await setBranches(normalized ? [normalized] : []);
  }

  async function toggleBranch(branch: string): Promise<void> {
    const trimmed = branch.trim();
    if (!trimmed) {
      return;
    }
    const exists = selectedBranches.value.includes(trimmed);
    const next = exists
      ? selectedBranches.value.filter((item) => item !== trimmed)
      : [...selectedBranches.value, trimmed];
    await setBranches(next);
  }

  async function clearBranches(): Promise<void> {
    await setBranches([]);
  }

  async function setIncludeRemotes(value: boolean): Promise<void> {
    if (includeRemotes.value === value) {
      return;
    }
    includeRemotes.value = value;
    await loadLog({ append: false });
  }

  async function setCommitOrder(order: WorkspaceGitLogOrder): Promise<void> {
    if (commitOrder.value === order) {
      return;
    }
    commitOrder.value = order;
    await loadLog({ append: false });
  }

  async function setFirstParent(value: boolean): Promise<void> {
    if (firstParent.value === value) {
      return;
    }
    firstParent.value = value;
    await loadLog({ append: false });
  }

  async function toggleFirstParent(): Promise<void> {
    await setFirstParent(!firstParent.value);
  }

  function applyDebouncedSearch(query: string): void {
    activeSearchQuery.value = query;
    void loadLog({ append: false });
  }

  function setSearchQuery(query: string): void {
    searchQuery.value = query;
    clearSearchTimer();
    const trimmed = query.trim();
    if (trimmed === activeSearchQuery.value) {
      return;
    }
    if (!trimmed || searchDebounceMs <= 0) {
      applyDebouncedSearch(trimmed);
      return;
    }
    searchTimer = setTimeout(() => {
      searchTimer = null;
      applyDebouncedSearch(trimmed);
    }, searchDebounceMs);
  }

  function clearSearch(): void {
    setSearchQuery("");
  }

  function applyDebouncedAuthor(query: string): void {
    activeAuthorQuery.value = query;
    void loadLog({ append: false });
  }

  function setAuthorQuery(query: string): void {
    authorQuery.value = query;
    clearAuthorTimer();
    const trimmed = query.trim();
    if (trimmed === activeAuthorQuery.value) {
      return;
    }
    if (!trimmed || searchDebounceMs <= 0) {
      applyDebouncedAuthor(trimmed);
      return;
    }
    authorTimer = setTimeout(() => {
      authorTimer = null;
      applyDebouncedAuthor(trimmed);
    }, searchDebounceMs);
  }

  function clearAuthorQuery(): void {
    setAuthorQuery("");
  }

  async function setPathFilter(path: string | null): Promise<void> {
    const normalized = normalizePathFilterValue(path);
    if (pathFilter.value === normalized && activePathFilter.value === normalized) {
      return;
    }
    pathFilter.value = normalized;
    activePathFilter.value = normalized;
    await loadLog({ append: false });
  }

  async function clearPathFilter(): Promise<void> {
    await setPathFilter(null);
  }

  async function clearAllFilters(): Promise<void> {
    clearSearchTimer();
    clearAuthorTimer();
    searchQuery.value = "";
    activeSearchQuery.value = "";
    authorQuery.value = "";
    activeAuthorQuery.value = "";
    pathFilter.value = "";
    activePathFilter.value = "";
    selectedBranches.value = [];
    firstParent.value = false;
    await loadLog({ append: false });
  }

  async function applyFileHistoryFilter(rootId: string, path: string): Promise<void> {
    const trimmedRootId = rootId.trim();
    const normalizedPath = normalizePathFilterValue(path);
    if (
      trimmedRootId &&
      rootById.value.has(trimmedRootId) &&
      selectedRootId.value !== trimmedRootId
    ) {
      manualRootSelection = true;
      abortSync();
      flushPendingFilterInputs();
      selectedRootId.value = trimmedRootId;
      selectedBranches.value = [];
      pathFilter.value = normalizedPath;
      activePathFilter.value = normalizedPath;
      uncommittedSelected.value = false;
      clearDetailState();
      clearCompare();
      clearRemotesData();
      clearStashesData();
      clearStashDetailState();
      clearRefsData();
      clearLogData();
      await loadCurrentRootData();
      return;
    }
    await setPathFilter(normalizedPath);
  }

  watch(activeRoomId, (nextRoomId, prevRoomId) => {
    if (nextRoomId === prevRoomId) {
      return;
    }
    resetState();
    manualRootSelection = false;
    selectedRootId.value = resolveDefaultRootId(activeRoots.value, activeChannelId.value);
    if (options.autoLoad !== false && nextRoomId && selectedRootId.value) {
      void loadCurrentRootData();
    }
  });

  watch(activeRoots, (nextRoots) => {
    const currentId = selectedRootId.value;
    const nextRoot =
      currentId !== null ? nextRoots.find((root) => root.rootId === currentId) : null;
    if (!nextRoot) {
      manualRootSelection = false;
      abortSync();
      flushPendingFilterInputs();
      const fallbackId = resolveDefaultRootId(nextRoots, activeChannelId.value);
      selectedRootId.value = fallbackId;
      selectedBranches.value = [];
      pathFilter.value = "";
      activePathFilter.value = "";
      uncommittedSelected.value = false;
      clearDetailState();
      clearCompare();
      clearRemotesData();
      clearStashesData();
      clearStashDetailState();
      clearRefsData();
      clearLogData();
      lastLoadedContextKey = null;
      if (options.autoLoad !== false && activeRoomId.value && fallbackId) {
        void loadCurrentRootData();
      }
      return;
    }
    const key = currentContextKey(activeRoomId.value, nextRoot);
    if (!key || key === lastLoadedContextKey) {
      return;
    }
    if (!isSelectedRootGitRepo.value) {
      abortSync();
      clearDetailState();
      clearCompare();
      clearRemotesData();
      clearStashesData();
      clearStashDetailState();
      uncommittedSelected.value = false;
      clearDetailCache();
      clearRefsData();
      clearLogData();
      lastLoadedContextKey = key;
      return;
    }
    abortSync();
    flushPendingFilterInputs();
    clearDetailState();
    clearCompare();
    clearRemotesData();
    clearStashesData();
    clearStashDetailState();
    uncommittedSelected.value = false;
    clearDetailCache();
    clearRefsData();
    clearLogData();
    if (options.autoLoad !== false) {
      void loadCurrentRootData();
    } else {
      lastLoadedContextKey = null;
    }
  });

  watch(activeChannelId, (nextChannelId, prevChannelId) => {
    if (nextChannelId === prevChannelId || manualRootSelection) {
      return;
    }
    const preferredId = resolveDefaultRootId(activeRoots.value, nextChannelId);
    if (preferredId === selectedRootId.value) {
      return;
    }
    abortSync();
    flushPendingFilterInputs();
    selectedRootId.value = preferredId;
    selectedBranches.value = [];
    pathFilter.value = "";
    activePathFilter.value = "";
    uncommittedSelected.value = false;
    clearDetailState();
    clearCompare();
    clearRemotesData();
    clearStashesData();
    clearStashDetailState();
    clearRefsData();
    clearLogData();
    if (options.autoLoad !== false && activeRoomId.value && preferredId) {
      void loadCurrentRootData();
    }
  });

  if (options.autoLoad !== false && activeRoomId.value && selectedRootId.value) {
    void loadCurrentRootData();
  }

  if (getCurrentScope()) {
    onScopeDispose(() => {
      disposed = true;
      abortAll();
    });
  }

  return {
    roomId: activeRoomId,
    roots: activeRoots,
    selectedRootId,
    selectedRoot,
    isSelectedRootGitRepo,
    refs,
    headBranch,
    headSha,
    isDetached,
    upstream,
    ahead,
    behind,
    inProgressOp,
    busyAgents,
    syncOperation,
    isSyncing,
    refsLoading,
    refsError,
    localBranches,
    remoteBranches,
    tags,
    selectedBranch,
    selectedBranches,
    includeRemotes,
    commitOrder,
    firstParent,
    searchQuery,
    activeSearchQuery,
    authorQuery,
    activeAuthorQuery,
    pathFilter,
    activePathFilter,
    hasActiveFilters,
    commits,
    layoutRows,
    layoutBySha,
    maxLanes,
    hasMore,
    nextSkip,
    logLoading,
    logLoadingMore,
    logError,
    selectedCommitSha,
    selectedParentIndex,
    selectedCommit,
    commitDetail,
    commitDetailLoading,
    commitDetailError,
    compareTarget,
    compareAnchorSha,
    compareDetail,
    compareLoading,
    compareError,
    isComparing,
    uncommittedSelected,
    remotes,
    remotesLoading,
    remotesError,
    stashes,
    stashesLoading,
    stashesError,
    showStashes,
    selectedStashIndex,
    selectedStash,
    stashDetail,
    stashDetailLoading,
    stashDetailError,
    selectRoot,
    loadRefs,
    loadLog,
    loadRemotes,
    loadStashes,
    loadStashDetail,
    selectStash,
    setShowStashes,
    loadMore,
    refresh,
    setBranch,
    setBranches,
    toggleBranch,
    clearBranches,
    setIncludeRemotes,
    setCommitOrder,
    setFirstParent,
    toggleFirstParent,
    setSearchQuery,
    clearSearch,
    setAuthorQuery,
    clearAuthorQuery,
    setPathFilter,
    clearPathFilter,
    clearAllFilters,
    applyFileHistoryFilter,
    selectCommit,
    selectCommitParentIndex,
    loadCommitDetail,
    startCompare,
    compareWithWorking,
    toggleCompareCommit,
    swapCompareDirection,
    setCompareAnchor,
    clearCompare,
    selectUncommitted,
    applyWriteResultStatus,
    fetchRemote,
    pullRemote,
    pushRemote,
    clearDetailCache,
    resetState,
  };
}

export type WorkspaceGitGraphStore = ReturnType<typeof useWorkspaceGitGraph>;
