import {
  computed,
  getCurrentScope,
  onScopeDispose,
  reactive,
  ref,
  shallowRef,
  toValue,
  watch,
} from "vue";
import type { MaybeRefOrGetter } from "vue";

import {
  WORKSPACE_GIT_COMPARE_WORKING,
  fetchWorkspaceFile,
  fetchWorkspaceGitChanges,
  fetchWorkspaceGitCommitDiff,
  fetchWorkspaceGitCommitFile,
  fetchWorkspaceGitCompareDiff,
  fetchWorkspaceGitDiff,
  fetchWorkspaceGitStashDiff,
  fetchWorkspaceRoots,
  fetchWorkspaceTree,
  searchWorkspaceFiles,
} from "@/services/workspaceFilesApi";
import type {
  WorkspaceFileResponse,
  WorkspaceGitCommitDiffResponse,
  WorkspaceGitCommitFileResponse,
  WorkspaceGitCompareDiffResponse,
  WorkspaceGitDiffResponse,
  WorkspaceGitStashDiffResponse,
  WorkspaceRoot,
  WorkspaceRootChanges,
  WorkspaceSearchMatch,
  WorkspaceTreeEntry,
} from "@/services/workspaceFilesApi";
import {
  GIT_GRAPH_TAB_KEY,
  fileBaseName,
  formatStatusLetter,
  isPreviewablePath,
  makeCommitCompareDiffTabKey,
  makeCommitDiffTabKey,
  makeCommitFileTabKey,
  makeDirKey,
  makeStashDiffTabKey,
  makeTabKey,
  normalizeRelativePath,
  shortRootBadge,
} from "./workspacePaths";
import type { WorkspaceTabViewKind } from "./workspacePaths";

export type WorkspaceSidebarMode = "files" | "changes";

export type WorkspaceTabTarget = {
  line?: number;
  column?: number;
};

export type WorkspaceTab = {
  key: string;
  rootId: string;
  path: string;
  viewKind: WorkspaceTabViewKind;
  name: string;
  target?: WorkspaceTabTarget;
  commitSha?: string;
  commitShortSha?: string;
  commitParentIndex?: number;
  oldPath?: string | null;
  compareBaseSha?: string;
  compareBaseShortSha?: string;
  compareHeadSha?: string | null;
  compareHeadShortSha?: string;
  compareHeadIsWorking?: boolean;
  stashIndex?: number;
  stashSelector?: string;
  loading: boolean;
  error: unknown;
  fileData: WorkspaceFileResponse | null;
  diffData: WorkspaceGitDiffResponse | null;
  commitDiffData: WorkspaceGitCommitDiffResponse | null;
  commitFileData?: WorkspaceGitCommitFileResponse | null;
  compareDiffData?: WorkspaceGitCompareDiffResponse | null;
  stashDiffData?: WorkspaceGitStashDiffResponse | null;
  requestSeq: number;
};

export type WorkspaceOpenCommitDiffOptions = {
  oldPath?: string | null;
  shortSha?: string;
  parentIndex?: number;
};

export type WorkspaceOpenCommitFileOptions = {
  shortSha?: string;
};

export type WorkspaceOpenCommitCompareDiffOptions = {
  oldPath?: string | null;
  baseShortSha?: string;
  headShortSha?: string;
  headIsWorking?: boolean;
};

export type WorkspaceOpenStashDiffOptions = {
  oldPath?: string | null;
  selector?: string;
};

export type WorkspaceGitGraphNavigationRequest = {
  seq: number;
  rootId: string;
  path: string;
};

export type WorkspaceTreeNodeState = {
  entries: WorkspaceTreeEntry[];
  loading: boolean;
  error: unknown;
  truncated: boolean;
  loaded: boolean;
};

export type WorkspaceOpenFileOptions = {
  line?: number;
  column?: number;
  viewKind?: "preview" | "source";
  initialFileData?: WorkspaceFileResponse;
};

export type WorkspaceExternalOpenPayload = {
  rootId: string;
  channelId: string | null;
  path: string;
  line?: number;
  column?: number;
};

export type UseWorkspaceMultiRootOptions = {
  roomId: MaybeRefOrGetter<string>;
  activeChannelId?: MaybeRefOrGetter<string | null | undefined>;
  searchDebounceMs?: number;
  autoLoad?: boolean;
  autoLoadChanges?: boolean;
};

export function useWorkspaceMultiRoot(options: UseWorkspaceMultiRootOptions) {
  const sidebarMode = ref<WorkspaceSidebarMode>("files");

  const roots = ref<WorkspaceRoot[]>([]);
  const rootsLoading = ref(false);
  const rootsError = ref<unknown>(null);

  const expandedRootIds = reactive(new Set<string>());
  const expandedDirKeys = reactive(new Set<string>());
  const treeCache = reactive(new Map<string, WorkspaceTreeNodeState>());

  const searchQuery = ref("");
  const searchMatches = ref<WorkspaceSearchMatch[]>([]);
  const searchLoading = ref(false);
  const searchError = ref<unknown>(null);
  const searchTruncated = ref(false);

  const rootChanges = ref<WorkspaceRootChanges[]>([]);
  const totalChangeCount = ref(0);
  const changesLoading = ref(false);
  const changesError = ref<unknown>(null);
  const expandedChangeRootIds = reactive(new Set<string>());

  const tabs = ref<WorkspaceTab[]>([]);
  const activeTabKey = ref<string | null>(null);
  const gitGraphRevision = ref(0);
  const gitGraphNavigationRequest = ref<WorkspaceGitGraphNavigationRequest | null>(null);
  let gitGraphNavigationSeq = 0;

  function notifyGitGraphChanged(): void {
    gitGraphRevision.value += 1;
  }

  function clearGitGraphNavigationRequest(seq?: number): void {
    if (seq === undefined || gitGraphNavigationRequest.value?.seq === seq) {
      gitGraphNavigationRequest.value = null;
    }
  }

  const activeRoomId = computed(() => toValue(options.roomId).trim());
  const activeChannelId = computed(() => toValue(options.activeChannelId) ?? null);

  let rootsRequestSeq = 0;
  let changesRequestSeq = 0;
  let searchRequestSeq = 0;
  let searchTimer: ReturnType<typeof setTimeout> | null = null;
  const activeAbortControllers = shallowRef(new Set<AbortController>());
  const tabAbortControllers = new Map<string, AbortController>();
  let rootsController: AbortController | null = null;
  let changesController: AbortController | null = null;
  let searchController: AbortController | null = null;
  let disposed = false;

  function trackController(controller: AbortController): AbortController {
    activeAbortControllers.value.add(controller);
    return controller;
  }

  function releaseController(controller: AbortController | null): void {
    if (!controller) {
      return;
    }
    activeAbortControllers.value.delete(controller);
  }

  function abortAll(): void {
    if (searchTimer) {
      clearTimeout(searchTimer);
      searchTimer = null;
    }
    for (const controller of activeAbortControllers.value) {
      controller.abort();
    }
    activeAbortControllers.value.clear();
    tabAbortControllers.clear();
    rootsController = null;
    changesController = null;
    searchController = null;
  }

  const rootById = computed(() => {
    const map = new Map<string, WorkspaceRoot>();
    for (const root of roots.value) {
      map.set(root.rootId, root);
    }
    return map;
  });

  const changesByRootId = computed(() => {
    const map = new Map<string, WorkspaceRootChanges>();
    for (const item of rootChanges.value) {
      map.set(item.rootId, item);
    }
    return map;
  });

  const fileStatusByRootAndPath = computed(() => {
    const outer = new Map<string, Map<string, string>>();
    for (const item of rootChanges.value) {
      const inner = new Map<string, string>();
      for (const file of item.files) {
        inner.set(normalizeRelativePath(file.path), formatStatusLetter(file.status));
      }
      outer.set(item.rootId, inner);
    }
    return outer;
  });

  const activeTab = computed<WorkspaceTab | null>(() => {
    if (!activeTabKey.value) {
      return null;
    }
    return tabs.value.find((tab) => tab.key === activeTabKey.value) ?? null;
  });

  const disambiguatedTabKeys = computed(() => {
    const byName = new Map<string, Set<string>>();
    for (const tab of tabs.value) {
      if (tab.viewKind === "git-graph") {
        continue;
      }
      const set = byName.get(tab.name) ?? new Set<string>();
      set.add(tab.rootId);
      byName.set(tab.name, set);
    }
    const keys = new Set<string>();
    for (const tab of tabs.value) {
      if (tab.viewKind === "git-graph") {
        continue;
      }
      if ((byName.get(tab.name)?.size ?? 0) > 1) {
        keys.add(tab.key);
      }
    }
    return keys;
  });

  function needsRootDisambiguation(tab: WorkspaceTab): boolean {
    return disambiguatedTabKeys.value.has(tab.key);
  }

  function getRootBadgeLabel(rootId: string, mainLabel = "Main"): string {
    const root = rootById.value.get(rootId);
    if (!root) {
      const changeGroup = changesByRootId.value.get(rootId);
      if (changeGroup) {
        return shortRootBadge(
          {
            kind: changeGroup.kind,
            label: changeGroup.rootLabel,
            channelName: changeGroup.channelName,
          },
          mainLabel,
        );
      }
      return rootId === "main" ? mainLabel : rootId;
    }
    return shortRootBadge(root, mainLabel);
  }

  function getFileStatus(rootId: string, path: string): string | null {
    return fileStatusByRootAndPath.value.get(rootId)?.get(normalizeRelativePath(path)) ?? null;
  }

  function getTreeState(rootId: string, path = ""): WorkspaceTreeNodeState | undefined {
    return treeCache.get(makeDirKey(rootId, path));
  }

  function resetState(): void {
    abortAll();
    roots.value = [];
    rootsLoading.value = false;
    rootsError.value = null;
    expandedRootIds.clear();
    expandedDirKeys.clear();
    treeCache.clear();
    searchQuery.value = "";
    searchMatches.value = [];
    searchLoading.value = false;
    searchError.value = null;
    searchTruncated.value = false;
    rootChanges.value = [];
    totalChangeCount.value = 0;
    changesLoading.value = false;
    changesError.value = null;
    expandedChangeRootIds.clear();
    tabs.value = [];
    activeTabKey.value = null;
    gitGraphNavigationRequest.value = null;
  }

  function ensureDefaultExpandedRoots(): void {
    if (roots.value.length === 0) {
      return;
    }
    const mainRoot = roots.value.find((r) => r.kind === "main") ?? roots.value[0];
    if (mainRoot && !expandedRootIds.has(mainRoot.rootId)) {
      expandedRootIds.add(mainRoot.rootId);
    }
    if (activeChannelId.value) {
      const channelRoot = roots.value.find((r) => r.channelId === activeChannelId.value);
      if (channelRoot) {
        expandedRootIds.add(channelRoot.rootId);
      }
    }
  }

  async function loadDir(rootId: string, path = "", force = false): Promise<void> {
    const roomId = activeRoomId.value;
    if (!roomId) {
      return;
    }
    const normalizedPath = normalizeRelativePath(path);
    const key = makeDirKey(rootId, normalizedPath);
    const existing = treeCache.get(key);
    if (!force && existing && (existing.loaded || existing.loading)) {
      return;
    }
    const node: WorkspaceTreeNodeState = existing ?? {
      entries: [],
      loading: false,
      error: null,
      truncated: false,
      loaded: false,
    };
    node.loading = true;
    node.error = null;
    treeCache.set(key, node);

    const controller = trackController(new AbortController());
    try {
      const result = await fetchWorkspaceTree(roomId, {
        rootId,
        path: normalizedPath,
        signal: controller.signal,
      });
      if (disposed || activeRoomId.value !== roomId || controller.signal.aborted) {
        return;
      }
      const current = treeCache.get(key);
      if (current) {
        current.entries = result.entries;
        current.truncated = result.truncated;
        current.loaded = true;
        current.error = null;
      }
    } catch (error) {
      if (disposed || controller.signal.aborted || activeRoomId.value !== roomId) {
        return;
      }
      const current = treeCache.get(key);
      if (current) {
        current.error = error;
      }
    } finally {
      releaseController(controller);
      const current = treeCache.get(key);
      if (current && !controller.signal.aborted) {
        current.loading = false;
      }
    }
  }

  async function loadRoots(force = false): Promise<void> {
    const roomId = activeRoomId.value;
    if (!roomId) {
      return;
    }
    if (!force && rootsLoading.value) {
      return;
    }
    rootsController?.abort();
    releaseController(rootsController);

    const controller = trackController(new AbortController());
    rootsController = controller;
    const seq = ++rootsRequestSeq;
    rootsLoading.value = true;
    rootsError.value = null;

    try {
      const response = await fetchWorkspaceRoots(roomId, { signal: controller.signal });
      if (disposed || seq !== rootsRequestSeq || activeRoomId.value !== roomId) {
        return;
      }
      roots.value = response.roots;
      ensureDefaultExpandedRoots();
      const loadTasks: Promise<void>[] = [];
      for (const rootId of expandedRootIds) {
        if (response.roots.some((r) => r.rootId === rootId)) {
          loadTasks.push(loadDir(rootId, "", force));
        }
      }
      await Promise.all(loadTasks);
    } catch (error) {
      if (disposed || seq !== rootsRequestSeq || controller.signal.aborted) {
        return;
      }
      rootsError.value = error;
    } finally {
      if (seq === rootsRequestSeq) {
        rootsLoading.value = false;
        releaseController(controller);
        if (rootsController === controller) {
          rootsController = null;
        }
      }
    }
  }

  async function loadChanges(): Promise<void> {
    const roomId = activeRoomId.value;
    if (!roomId) {
      return;
    }
    changesController?.abort();
    releaseController(changesController);

    const controller = trackController(new AbortController());
    changesController = controller;
    const seq = ++changesRequestSeq;
    changesLoading.value = true;
    changesError.value = null;

    try {
      const response = await fetchWorkspaceGitChanges(roomId, { signal: controller.signal });
      if (disposed || seq !== changesRequestSeq || activeRoomId.value !== roomId) {
        return;
      }
      rootChanges.value = response.roots;
      totalChangeCount.value = response.totalCount;
      for (const item of response.roots) {
        if (!expandedChangeRootIds.has(item.rootId) && (item.files.length > 0 || !item.isGitRepo)) {
          expandedChangeRootIds.add(item.rootId);
        }
      }
      if (expandedChangeRootIds.size === 0 && response.roots.length > 0) {
        const preferred =
          (activeChannelId.value
            ? response.roots.find((item) => item.channelId === activeChannelId.value)
            : undefined) ??
          response.roots.find((item) => item.kind === "main") ??
          response.roots[0];
        if (preferred) {
          expandedChangeRootIds.add(preferred.rootId);
        }
      }
    } catch (error) {
      if (disposed || seq !== changesRequestSeq || controller.signal.aborted) {
        return;
      }
      changesError.value = error;
    } finally {
      if (seq === changesRequestSeq) {
        changesLoading.value = false;
        releaseController(controller);
        if (changesController === controller) {
          changesController = null;
        }
      }
    }
  }

  function shouldAutoLoadChanges(): boolean {
    return options.autoLoadChanges !== false || sidebarMode.value === "changes";
  }

  async function refreshAll(): Promise<void> {
    const tasks: Promise<void>[] = [loadRoots(true)];
    if (shouldAutoLoadChanges() || rootChanges.value.length > 0) {
      tasks.push(loadChanges());
    }
    await Promise.all(tasks);
    const expandedDirs = Array.from(expandedDirKeys);
    await Promise.all(
      expandedDirs.map((dirKey) => {
        const sep = dirKey.indexOf("\0");
        if (sep < 0) {
          return Promise.resolve();
        }
        return loadDir(dirKey.slice(0, sep), dirKey.slice(sep + 1), true);
      }),
    );
  }

  function setSidebarMode(mode: WorkspaceSidebarMode): void {
    sidebarMode.value = mode;
    if (mode === "changes" && rootChanges.value.length === 0 && !changesLoading.value) {
      void loadChanges();
    }
  }

  function toggleSidebarMode(): void {
    setSidebarMode(sidebarMode.value === "files" ? "changes" : "files");
  }

  function toggleRoot(rootId: string): void {
    if (expandedRootIds.has(rootId)) {
      expandedRootIds.delete(rootId);
      return;
    }
    expandedRootIds.add(rootId);
    void loadDir(rootId, "", false);
  }

  function toggleDir(rootId: string, path: string): void {
    const key = makeDirKey(rootId, path);
    if (expandedDirKeys.has(key)) {
      expandedDirKeys.delete(key);
      return;
    }
    expandedDirKeys.add(key);
    void loadDir(rootId, path, false);
  }

  function toggleChangeRoot(rootId: string): void {
    if (expandedChangeRootIds.has(rootId)) {
      expandedChangeRootIds.delete(rootId);
      return;
    }
    expandedChangeRootIds.add(rootId);
  }

  async function runSearch(query: string, rootId?: string): Promise<void> {
    const roomId = activeRoomId.value;
    const trimmed = query.trim();
    searchController?.abort();
    releaseController(searchController);

    if (!roomId || !trimmed) {
      searchRequestSeq += 1;
      searchMatches.value = [];
      searchTruncated.value = false;
      searchError.value = null;
      searchLoading.value = false;
      return;
    }

    const controller = trackController(new AbortController());
    searchController = controller;
    const seq = ++searchRequestSeq;
    searchLoading.value = true;
    searchError.value = null;

    try {
      const response = await searchWorkspaceFiles(roomId, {
        query: trimmed,
        rootId,
        signal: controller.signal,
      });
      if (disposed || seq !== searchRequestSeq || activeRoomId.value !== roomId) {
        return;
      }
      searchMatches.value = response.matches;
      searchTruncated.value = response.truncated;
    } catch (error) {
      if (disposed || seq !== searchRequestSeq || controller.signal.aborted) {
        return;
      }
      searchError.value = error;
    } finally {
      if (seq === searchRequestSeq) {
        searchLoading.value = false;
        releaseController(controller);
        if (searchController === controller) {
          searchController = null;
        }
      }
    }
  }

  function setSearchQuery(value: string): void {
    searchQuery.value = value;
    if (searchTimer) {
      clearTimeout(searchTimer);
      searchTimer = null;
    }
    const trimmed = value.trim();
    if (!trimmed) {
      void runSearch("");
      return;
    }
    const delay = options.searchDebounceMs ?? 180;
    if (delay <= 0) {
      void runSearch(trimmed);
      return;
    }
    searchTimer = setTimeout(() => {
      searchTimer = null;
      void runSearch(trimmed);
    }, delay);
  }

  function clearSearch(): void {
    setSearchQuery("");
  }

  function applySearchResults(
    query: string,
    matches: WorkspaceSearchMatch[],
    truncated = false,
  ): void {
    if (searchTimer) {
      clearTimeout(searchTimer);
      searchTimer = null;
    }
    searchController?.abort();
    releaseController(searchController);
    searchController = null;
    searchRequestSeq += 1;
    sidebarMode.value = "files";
    searchQuery.value = query;
    searchMatches.value = [...matches];
    searchTruncated.value = truncated;
    searchError.value = null;
    searchLoading.value = false;
  }

  async function loadTabContent(tab: WorkspaceTab, force = false): Promise<void> {
    const roomId = activeRoomId.value;
    if (!roomId || tab.viewKind === "git-graph") {
      return;
    }
    const alreadyLoaded =
      tab.viewKind === "diff"
        ? tab.diffData !== null
        : tab.viewKind === "commit-diff"
          ? tab.commitDiffData !== null
          : tab.viewKind === "commit-file"
            ? (tab.commitFileData ?? null) !== null
            : tab.viewKind === "commit-compare-diff"
              ? (tab.compareDiffData ?? null) !== null
              : tab.viewKind === "stash-diff"
                ? (tab.stashDiffData ?? null) !== null
                : tab.fileData !== null;
    if (!force && alreadyLoaded) {
      return;
    }
    const previousController = tabAbortControllers.get(tab.key);
    if (previousController) {
      previousController.abort();
      releaseController(previousController);
    }

    const controller = trackController(new AbortController());
    tabAbortControllers.set(tab.key, controller);
    const seq = ++tab.requestSeq;
    tab.loading = true;
    tab.error = null;

    try {
      if (tab.viewKind === "commit-diff") {
        if (!tab.commitSha) {
          return;
        }
        const parentIndex =
          tab.commitParentIndex !== undefined &&
          Number.isInteger(tab.commitParentIndex) &&
          tab.commitParentIndex > 0
            ? tab.commitParentIndex
            : undefined;
        const data = await fetchWorkspaceGitCommitDiff(roomId, {
          rootId: tab.rootId,
          sha: tab.commitSha,
          path: tab.path,
          oldPath: tab.oldPath,
          ...(parentIndex !== undefined ? { parentIndex } : {}),
          signal: controller.signal,
        });
        if (disposed || seq !== tab.requestSeq || activeRoomId.value !== roomId) {
          return;
        }
        tab.commitDiffData = data;
      } else if (tab.viewKind === "commit-file") {
        if (!tab.commitSha) {
          return;
        }
        const data = await fetchWorkspaceGitCommitFile(roomId, {
          rootId: tab.rootId,
          sha: tab.commitSha,
          path: tab.path,
          signal: controller.signal,
        });
        if (disposed || seq !== tab.requestSeq || activeRoomId.value !== roomId) {
          return;
        }
        tab.commitFileData = data;
      } else if (tab.viewKind === "commit-compare-diff") {
        if (!tab.compareBaseSha) {
          return;
        }
        const headParam = tab.compareHeadIsWorking
          ? WORKSPACE_GIT_COMPARE_WORKING
          : tab.compareHeadSha;
        if (!headParam) {
          return;
        }
        const data = await fetchWorkspaceGitCompareDiff(roomId, {
          rootId: tab.rootId,
          base: tab.compareBaseSha,
          head: headParam,
          path: tab.path,
          oldPath: tab.oldPath,
          signal: controller.signal,
        });
        if (disposed || seq !== tab.requestSeq || activeRoomId.value !== roomId) {
          return;
        }
        tab.compareDiffData = data;
      } else if (tab.viewKind === "stash-diff") {
        if (
          tab.stashIndex === undefined ||
          !Number.isInteger(tab.stashIndex) ||
          tab.stashIndex < 0
        ) {
          return;
        }
        const data = await fetchWorkspaceGitStashDiff(roomId, {
          rootId: tab.rootId,
          index: tab.stashIndex,
          path: tab.path,
          oldPath: tab.oldPath,
          signal: controller.signal,
        });
        if (disposed || seq !== tab.requestSeq || activeRoomId.value !== roomId) {
          return;
        }
        tab.stashDiffData = data;
      } else if (tab.viewKind === "diff") {
        const data = await fetchWorkspaceGitDiff(roomId, {
          rootId: tab.rootId,
          path: tab.path,
          signal: controller.signal,
        });
        if (disposed || seq !== tab.requestSeq || activeRoomId.value !== roomId) {
          return;
        }
        tab.diffData = data;
      } else {
        const data = await fetchWorkspaceFile(roomId, {
          rootId: tab.rootId,
          path: tab.path,
          signal: controller.signal,
        });
        if (disposed || seq !== tab.requestSeq || activeRoomId.value !== roomId) {
          return;
        }
        tab.fileData = data;
      }
    } catch (error) {
      if (disposed || seq !== tab.requestSeq || controller.signal.aborted) {
        return;
      }
      tab.error = error;
    } finally {
      if (seq === tab.requestSeq) {
        tab.loading = false;
        releaseController(controller);
        if (tabAbortControllers.get(tab.key) === controller) {
          tabAbortControllers.delete(tab.key);
        }
      }
    }
  }

  function ensureAndActivateTab(
    rootId: string,
    rawPath: string,
    viewKind: WorkspaceTabViewKind,
    target?: WorkspaceTabTarget,
    initialFileData?: WorkspaceFileResponse,
  ): WorkspaceTab {
    const path = normalizeRelativePath(rawPath);
    const key = makeTabKey(rootId, path, viewKind);
    let tab = tabs.value.find((item) => item.key === key);
    if (!tab) {
      tab = reactive({
        key,
        rootId,
        path,
        viewKind,
        name: fileBaseName(path),
        target,
        loading: false,
        error: null,
        fileData: null,
        diffData: null,
        commitDiffData: null,
        commitFileData: null,
        compareDiffData: null,
        requestSeq: 0,
      }) as WorkspaceTab;
      tabs.value.push(tab);
    } else if (target) {
      tab.target = { ...target };
    }
    activeTabKey.value = key;
    if (initialFileData && (viewKind === "preview" || viewKind === "source")) {
      const previousController = tabAbortControllers.get(tab.key);
      if (previousController) {
        previousController.abort();
        releaseController(previousController);
        tabAbortControllers.delete(tab.key);
      }
      tab.requestSeq += 1;
      tab.loading = false;
      tab.error = null;
      tab.fileData = initialFileData;
      return tab;
    }
    void loadTabContent(tab, false);
    return tab;
  }

  function openFile(
    rootId: string,
    rawPath: string,
    openOptions: WorkspaceOpenFileOptions = {},
  ): WorkspaceTab {
    const viewKind: WorkspaceTabViewKind =
      openOptions.viewKind ??
      (openOptions.line !== undefined
        ? "source"
        : isPreviewablePath(rawPath)
          ? "preview"
          : "source");
    const target: WorkspaceTabTarget | undefined =
      openOptions.line !== undefined || openOptions.column !== undefined
        ? { line: openOptions.line, column: openOptions.column }
        : undefined;
    return ensureAndActivateTab(rootId, rawPath, viewKind, target, openOptions.initialFileData);
  }

  function openMarkdownSource(tab: Pick<WorkspaceTab, "rootId" | "path">): WorkspaceTab {
    return ensureAndActivateTab(tab.rootId, tab.path, "source");
  }

  function openMarkdownPreview(tab: Pick<WorkspaceTab, "rootId" | "path">): WorkspaceTab {
    return ensureAndActivateTab(tab.rootId, tab.path, "preview");
  }

  function openDiff(rootId: string, rawPath: string): WorkspaceTab {
    return ensureAndActivateTab(rootId, rawPath, "diff");
  }

  function openCommitDiff(
    rootId: string,
    commitSha: string,
    rawPath: string,
    openOptions: WorkspaceOpenCommitDiffOptions = {},
  ): WorkspaceTab {
    const sha = commitSha.trim();
    const path = normalizeRelativePath(rawPath);
    const shortSha = openOptions.shortSha?.trim() || sha.slice(0, 8);
    const oldPath = openOptions.oldPath ? normalizeRelativePath(openOptions.oldPath) : null;
    const parentIndex =
      openOptions.parentIndex !== undefined &&
      Number.isInteger(openOptions.parentIndex) &&
      openOptions.parentIndex > 0
        ? openOptions.parentIndex
        : 0;
    const key = makeCommitDiffTabKey(rootId, sha, path, parentIndex);
    let tab = tabs.value.find((item) => item.key === key);
    if (!tab) {
      tab = reactive({
        key,
        rootId,
        path,
        viewKind: "commit-diff",
        name: fileBaseName(path),
        commitSha: sha,
        commitShortSha: shortSha,
        commitParentIndex: parentIndex,
        oldPath,
        loading: false,
        error: null,
        fileData: null,
        diffData: null,
        commitDiffData: null,
        commitFileData: null,
        compareDiffData: null,
        requestSeq: 0,
      }) as WorkspaceTab;
      tabs.value.push(tab);
    } else {
      if (openOptions.shortSha?.trim()) {
        tab.commitShortSha = shortSha;
      }
      if (openOptions.oldPath !== undefined) {
        tab.oldPath = oldPath;
      }
      tab.commitParentIndex = parentIndex;
    }
    activeTabKey.value = key;
    void loadTabContent(tab, false);
    return tab;
  }

  function openCommitFile(
    rootId: string,
    commitSha: string,
    rawPath: string,
    openOptions: WorkspaceOpenCommitFileOptions = {},
  ): WorkspaceTab {
    const sha = commitSha.trim();
    const path = normalizeRelativePath(rawPath);
    const shortSha = openOptions.shortSha?.trim() || sha.slice(0, 8);
    const key = makeCommitFileTabKey(rootId, sha, path);
    let tab = tabs.value.find((item) => item.key === key);
    if (!tab) {
      tab = reactive({
        key,
        rootId,
        path,
        viewKind: "commit-file",
        name: fileBaseName(path),
        commitSha: sha,
        commitShortSha: shortSha,
        loading: false,
        error: null,
        fileData: null,
        diffData: null,
        commitDiffData: null,
        commitFileData: null,
        compareDiffData: null,
        requestSeq: 0,
      }) as WorkspaceTab;
      tabs.value.push(tab);
    } else if (openOptions.shortSha?.trim()) {
      tab.commitShortSha = shortSha;
    }
    activeTabKey.value = key;
    void loadTabContent(tab, false);
    return tab;
  }

  function openCommitCompareDiff(
    rootId: string,
    baseSha: string,
    headSha: string | null,
    rawPath: string,
    openOptions: WorkspaceOpenCommitCompareDiffOptions = {},
  ): WorkspaceTab {
    const base = baseSha.trim();
    const headIsWorking =
      Boolean(openOptions.headIsWorking) ||
      headSha === null ||
      headSha.trim().toUpperCase() === WORKSPACE_GIT_COMPARE_WORKING;
    const head = headIsWorking ? null : headSha.trim();
    const headKey = headIsWorking ? WORKSPACE_GIT_COMPARE_WORKING : head!;
    const path = normalizeRelativePath(rawPath);
    const baseShortSha = openOptions.baseShortSha?.trim() || base.slice(0, 8);
    const headShortSha = headIsWorking
      ? WORKSPACE_GIT_COMPARE_WORKING
      : openOptions.headShortSha?.trim() || head!.slice(0, 8);
    const oldPath = openOptions.oldPath ? normalizeRelativePath(openOptions.oldPath) : null;
    const key = makeCommitCompareDiffTabKey(rootId, base, headKey, path);
    let tab = tabs.value.find((item) => item.key === key);
    if (!tab) {
      tab = reactive({
        key,
        rootId,
        path,
        viewKind: "commit-compare-diff",
        name: fileBaseName(path),
        oldPath,
        compareBaseSha: base,
        compareBaseShortSha: baseShortSha,
        compareHeadSha: head,
        compareHeadShortSha: headShortSha,
        compareHeadIsWorking: headIsWorking,
        loading: false,
        error: null,
        fileData: null,
        diffData: null,
        commitDiffData: null,
        commitFileData: null,
        compareDiffData: null,
        requestSeq: 0,
      }) as WorkspaceTab;
      tabs.value.push(tab);
    } else {
      if (openOptions.baseShortSha?.trim()) {
        tab.compareBaseShortSha = baseShortSha;
      }
      if (!headIsWorking && openOptions.headShortSha?.trim()) {
        tab.compareHeadShortSha = headShortSha;
      }
      if (openOptions.oldPath !== undefined) {
        tab.oldPath = oldPath;
      }
    }
    activeTabKey.value = key;
    void loadTabContent(tab, false);
    return tab;
  }

  function openStashDiff(
    rootId: string,
    stashIndex: number,
    rawPath: string,
    openOptions: WorkspaceOpenStashDiffOptions = {},
  ): WorkspaceTab {
    const safeIndex = Number.isInteger(stashIndex) && stashIndex >= 0 ? stashIndex : 0;
    const path = normalizeRelativePath(rawPath);
    const selector = openOptions.selector?.trim() || `stash@{${safeIndex}}`;
    const oldPath = openOptions.oldPath ? normalizeRelativePath(openOptions.oldPath) : null;
    const key = makeStashDiffTabKey(rootId, safeIndex, path);
    let tab = tabs.value.find((item) => item.key === key);
    if (!tab) {
      tab = reactive({
        key,
        rootId,
        path,
        viewKind: "stash-diff",
        name: fileBaseName(path),
        oldPath,
        stashIndex: safeIndex,
        stashSelector: selector,
        loading: false,
        error: null,
        fileData: null,
        diffData: null,
        commitDiffData: null,
        commitFileData: null,
        compareDiffData: null,
        stashDiffData: null,
        requestSeq: 0,
      }) as WorkspaceTab;
      tabs.value.push(tab);
    } else {
      if (openOptions.selector?.trim()) {
        tab.stashSelector = selector;
      }
      if (openOptions.oldPath !== undefined) {
        tab.oldPath = oldPath;
      }
    }
    activeTabKey.value = key;
    void loadTabContent(tab, false);
    return tab;
  }

  function openGitGraph(): WorkspaceTab {
    let tab = tabs.value.find((item) => item.viewKind === "git-graph");
    if (!tab) {
      tab = reactive({
        key: GIT_GRAPH_TAB_KEY,
        rootId: "",
        path: "",
        viewKind: "git-graph",
        name: "Git Graph",
        loading: false,
        error: null,
        fileData: null,
        diffData: null,
        commitDiffData: null,
        commitFileData: null,
        compareDiffData: null,
        requestSeq: 0,
      }) as WorkspaceTab;
      tabs.value.push(tab);
    }
    activeTabKey.value = tab.key;
    if (activeRoomId.value && rootChanges.value.length === 0 && !changesLoading.value) {
      void loadChanges();
    }
    return tab;
  }

  function openGitGraphForPath(rootId: string, rawPath: string): WorkspaceTab {
    const tab = openGitGraph();
    const normalizedRootId = rootId.trim() || "main";
    const normalizedPath = normalizeRelativePath(rawPath.trim()).replace(/\/+$/, "");
    gitGraphNavigationSeq += 1;
    gitGraphNavigationRequest.value = {
      seq: gitGraphNavigationSeq,
      rootId: normalizedRootId,
      path: normalizedPath,
    };
    return tab;
  }

  function selectTab(tabKey: string): void {
    if (tabs.value.some((tab) => tab.key === tabKey)) {
      activeTabKey.value = tabKey;
    }
  }

  function abortTabRequest(tabKey: string): void {
    const controller = tabAbortControllers.get(tabKey);
    if (controller) {
      controller.abort();
      releaseController(controller);
      tabAbortControllers.delete(tabKey);
    }
  }

  function closeTab(tabKey: string): void {
    const index = tabs.value.findIndex((tab) => tab.key === tabKey);
    if (index < 0) {
      return;
    }
    abortTabRequest(tabKey);
    tabs.value.splice(index, 1);
    if (activeTabKey.value === tabKey) {
      const next = tabs.value[index] ?? tabs.value[index - 1] ?? null;
      activeTabKey.value = next ? next.key : null;
    }
  }

  function closeOtherTabs(tabKey: string): void {
    const target = tabs.value.find((tab) => tab.key === tabKey);
    if (!target) {
      return;
    }
    for (const tab of tabs.value) {
      if (tab.key !== tabKey) {
        abortTabRequest(tab.key);
      }
    }
    tabs.value = [target];
    activeTabKey.value = target.key;
  }

  function closeTabsToRight(tabKey: string): void {
    const index = tabs.value.findIndex((tab) => tab.key === tabKey);
    if (index < 0 || index >= tabs.value.length - 1) {
      return;
    }
    const removed = tabs.value.slice(index + 1);
    const removedKeys = new Set(removed.map((tab) => tab.key));
    for (const tab of removed) {
      abortTabRequest(tab.key);
    }
    tabs.value = tabs.value.slice(0, index + 1);
    if (activeTabKey.value && removedKeys.has(activeTabKey.value)) {
      activeTabKey.value = tabKey;
    }
  }

  function closeAllTabs(): void {
    for (const tab of tabs.value) {
      abortTabRequest(tab.key);
    }
    tabs.value = [];
    activeTabKey.value = null;
    gitGraphNavigationRequest.value = null;
  }

  function collapseRootSubdirs(rootId: string): void {
    const prefix = `${rootId}\0`;
    for (const key of Array.from(expandedDirKeys)) {
      if (key.startsWith(prefix)) {
        expandedDirKeys.delete(key);
      }
    }
  }

  async function refreshDir(rootId: string, path = ""): Promise<void> {
    await loadDir(rootId, path, true);
  }

  async function refreshTab(tabKey: string): Promise<void> {
    const tab = tabs.value.find((item) => item.key === tabKey);
    if (!tab) {
      return;
    }
    await loadTabContent(tab, true);
  }

  function buildExternalOpenPayload(
    tab: Pick<WorkspaceTab, "rootId" | "path" | "target">,
  ): WorkspaceExternalOpenPayload {
    const root = rootById.value.get(tab.rootId);
    return {
      rootId: tab.rootId,
      channelId: root?.channelId ?? null,
      path: tab.path,
      ...(tab.target?.line !== undefined ? { line: tab.target.line } : {}),
      ...(tab.target?.column !== undefined ? { column: tab.target.column } : {}),
    };
  }

  watch(activeRoomId, (nextRoomId, prevRoomId) => {
    if (nextRoomId === prevRoomId) {
      return;
    }
    resetState();
    if (nextRoomId && options.autoLoad !== false) {
      void loadRoots(true);
      if (shouldAutoLoadChanges()) {
        void loadChanges();
      }
    }
  });

  watch(activeChannelId, () => {
    if (!activeRoomId.value) {
      return;
    }
    ensureDefaultExpandedRoots();
    const channelId = activeChannelId.value;
    if (!channelId) {
      return;
    }
    const channelRoot = roots.value.find((r) => r.channelId === channelId);
    if (channelRoot && expandedRootIds.has(channelRoot.rootId)) {
      void loadDir(channelRoot.rootId, "", false);
    }
  });

  watch(sidebarMode, (mode) => {
    if (
      mode === "changes" &&
      activeRoomId.value &&
      rootChanges.value.length === 0 &&
      !changesLoading.value
    ) {
      void loadChanges();
    }
  });

  if (options.autoLoad !== false && activeRoomId.value) {
    void loadRoots(true);
    if (shouldAutoLoadChanges()) {
      void loadChanges();
    }
  }

  if (getCurrentScope()) {
    onScopeDispose(() => {
      disposed = true;
      abortAll();
    });
  }

  return {
    roomId: activeRoomId,
    activeChannelId,
    sidebarMode,
    roots,
    rootsLoading,
    rootsError,
    expandedRootIds,
    expandedDirKeys,
    treeCache,
    searchQuery,
    searchMatches,
    searchLoading,
    searchError,
    searchTruncated,
    rootChanges,
    totalChangeCount,
    changesLoading,
    changesError,
    expandedChangeRootIds,
    tabs,
    activeTabKey,
    activeTab,
    gitGraphRevision,
    notifyGitGraphChanged,
    gitGraphNavigationRequest,
    clearGitGraphNavigationRequest,
    rootById,
    changesByRootId,
    needsRootDisambiguation,
    getRootBadgeLabel,
    getFileStatus,
    getTreeState,
    loadRoots,
    loadDir,
    loadChanges,
    refreshAll,
    setSidebarMode,
    toggleSidebarMode,
    toggleRoot,
    toggleDir,
    toggleChangeRoot,
    runSearch,
    setSearchQuery,
    clearSearch,
    applySearchResults,
    openFile,
    openMarkdownSource,
    openMarkdownPreview,
    openDiff,
    openCommitDiff,
    openCommitFile,
    openCommitCompareDiff,
    openStashDiff,
    openGitGraph,
    openGitGraphForPath,
    selectTab,
    closeTab,
    closeOtherTabs,
    closeTabsToRight,
    closeAllTabs,
    collapseRootSubdirs,
    refreshDir,
    refreshTab,
    buildExternalOpenPayload,
    resetState,
  };
}

export type WorkspaceMultiRootStore = ReturnType<typeof useWorkspaceMultiRoot>;
