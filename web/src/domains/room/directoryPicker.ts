import { computed, getCurrentScope, onScopeDispose, readonly, ref, watch } from "vue";
import type { Ref } from "vue";
import type { MessageDescriptor } from "@/i18n";

import { ApiClientError, describeApiError } from "@/services/api";
import {
  pickDesktopDirectory,
  useDesktopPathPickerCapabilities,
  useDesktopPathPickerField,
} from "@/services/desktopPathPicker";
import { fetchDirectories } from "@/services/filesystemApi";
import type {
  DirectoryEntry,
  DirectoryListing,
  FetchDirectoriesOptions,
} from "@/services/filesystemApi";
import { getRemoteSessionGeneration, onRemoteInstanceChange } from "@/services/remoteContext";
import type { Room } from "@/services/roomApi";

export const DIRECTORY_PICKER_MOBILE_QUERY = "(max-width: 720px)";

export type DirectoryBreadcrumb = {
  label: string;
  path: string;
};

export type DirectoryQuickChip = {
  label: string;
  path: string;
};

const MAX_PROJECT_NAME_LENGTH = 80;
const DEFAULT_QUICK_PARENT_LIMIT = 4;
const WINDOWS_DRIVE_PREFIX = /^([a-zA-Z]:)(?:\/(.*))?$/;
const WINDOWS_ROOT_ONLY = /^([a-zA-Z]:)\/*$/;

function normalizeSlashes(raw: string): string {
  const normalized = raw.trim().replaceAll("\\", "/");
  if (!normalized) {
    return "";
  }
  const driveMatch = WINDOWS_DRIVE_PREFIX.exec(normalized);
  if (driveMatch) {
    const drive = driveMatch[1];
    const rest = (driveMatch[2] ?? "").replace(/\/+/g, "/").replace(/^\/+|\/+$/g, "");
    return rest ? `${drive}/${rest}` : `${drive}/`;
  }
  if (normalized.startsWith("/")) {
    const collapsed = normalized.replace(/\/+/g, "/");
    return collapsed === "/" ? "/" : collapsed.replace(/\/+$/, "");
  }
  return normalized.replace(/\/+/g, "/").replace(/\/+$/, "");
}

export function parseDirectoryBreadcrumbs(currentPath: string): DirectoryBreadcrumb[] {
  const normalized = normalizeSlashes(currentPath);
  if (!normalized) {
    return [];
  }

  const driveMatch = WINDOWS_DRIVE_PREFIX.exec(normalized);
  if (driveMatch) {
    const drive = driveMatch[1];
    const crumbs: DirectoryBreadcrumb[] = [{ label: drive, path: `${drive}/` }];
    const segments = (driveMatch[2] ?? "").split("/").filter(Boolean);
    let accumulated = drive;
    for (const segment of segments) {
      accumulated = `${accumulated}/${segment}`;
      crumbs.push({ label: segment, path: accumulated });
    }
    return crumbs;
  }

  if (normalized.startsWith("/")) {
    const crumbs: DirectoryBreadcrumb[] = [{ label: "/", path: "/" }];
    const segments = normalized.slice(1).split("/").filter(Boolean);
    let accumulated = "";
    for (const segment of segments) {
      accumulated = `${accumulated}/${segment}`;
      crumbs.push({ label: segment, path: accumulated });
    }
    return crumbs;
  }

  const segments = normalized.split("/").filter(Boolean);
  const crumbs: DirectoryBreadcrumb[] = [];
  let accumulated = "";
  for (const segment of segments) {
    accumulated = accumulated ? `${accumulated}/${segment}` : segment;
    crumbs.push({ label: segment, path: accumulated });
  }
  return crumbs;
}

export function deriveProjectNameFromPath(path: string): string {
  const normalized = normalizeSlashes(path);
  if (!normalized || normalized === "/" || WINDOWS_ROOT_ONLY.test(normalized)) {
    return "";
  }
  const segments = normalized.split("/").filter(Boolean);
  const last = segments.at(-1)?.trim() ?? "";
  if (!last || /^[a-zA-Z]:$/.test(last)) {
    return "";
  }
  return last.slice(0, MAX_PROJECT_NAME_LENGTH);
}

export function normalizeDirectoryCompareKey(path: string): string {
  const normalized = normalizeSlashes(path);
  if (!normalized) {
    return "";
  }
  if (WINDOWS_DRIVE_PREFIX.test(normalized)) {
    return normalized.toLowerCase();
  }
  return normalized;
}

export function extractParentDirectoryPath(path: string): string | null {
  const normalized = normalizeSlashes(path);
  if (!normalized || normalized === "/" || WINDOWS_ROOT_ONLY.test(normalized)) {
    return null;
  }
  const driveMatch = WINDOWS_DRIVE_PREFIX.exec(normalized);
  if (driveMatch) {
    const drive = driveMatch[1];
    const rest = driveMatch[2] ?? "";
    const slashIndex = rest.lastIndexOf("/");
    return slashIndex === -1 ? `${drive}/` : `${drive}/${rest.slice(0, slashIndex)}`;
  }
  if (normalized.startsWith("/")) {
    const slashIndex = normalized.lastIndexOf("/");
    return slashIndex <= 0 ? "/" : normalized.slice(0, slashIndex);
  }
  const slashIndex = normalized.lastIndexOf("/");
  return slashIndex === -1 ? null : normalized.slice(0, slashIndex);
}

export function deriveQuickParentPaths(
  rooms: readonly Pick<Room, "workspacePath" | "rawWorkspacePath">[],
  excludePaths: readonly string[] = [],
  limit = DEFAULT_QUICK_PARENT_LIMIT,
): string[] {
  if (limit <= 0) {
    return [];
  }
  const excludedKeys = new Set(
    excludePaths.map(normalizeDirectoryCompareKey).filter((key) => key.length > 0),
  );
  const counts = new Map<string, { path: string; count: number; order: number }>();
  let order = 0;

  for (const room of rooms) {
    const source = room.workspacePath?.trim() || room.rawWorkspacePath?.trim() || "";
    if (!source) {
      continue;
    }
    const parent = extractParentDirectoryPath(source);
    if (!parent) {
      continue;
    }
    const key = normalizeDirectoryCompareKey(parent);
    if (!key || excludedKeys.has(key)) {
      continue;
    }
    const existing = counts.get(key);
    if (existing) {
      existing.count += 1;
    } else {
      counts.set(key, { path: parent, count: 1, order: order++ });
    }
  }

  return [...counts.values()]
    .sort((left, right) => right.count - left.count || left.order - right.order)
    .slice(0, limit)
    .map((item) => item.path);
}

export function formatDirectoryDisplayPath(path: string): string {
  const normalized = normalizeSlashes(path);
  if (!normalized) {
    return "";
  }
  if (WINDOWS_DRIVE_PREFIX.test(normalized)) {
    return normalized.replaceAll("/", "\\");
  }
  return normalized;
}

export function formatDirectoryChipLabel(path: string): string {
  const normalized = normalizeSlashes(path);
  if (!normalized) {
    return "";
  }
  const rootMatch = WINDOWS_ROOT_ONLY.exec(normalized);
  if (rootMatch) {
    return rootMatch[1];
  }
  if (normalized === "/") {
    return "/";
  }
  return deriveProjectNameFromPath(normalized) || normalized;
}

export function filterDirectoryEntries(
  entries: readonly DirectoryEntry[],
  query: string,
): DirectoryEntry[] {
  const normalizedQuery = query.trim().toLowerCase();
  if (!normalizedQuery) {
    return [...entries];
  }
  return entries.filter((entry) => entry.name.toLowerCase().includes(normalizedQuery));
}

export type UseDirectoryPickerOptions = {
  open: () => boolean;
  initialPath: () => string | undefined;
  quickPaths?: () => readonly string[] | undefined;
  occupiedPaths?: () => readonly string[] | undefined;
  onClose: () => void;
  onSelect: (path: string) => void;
  fetch?: (options: FetchDirectoriesOptions) => Promise<DirectoryListing>;
  limit?: number;
};

export function useDirectoryPicker(options: UseDirectoryPickerOptions) {
  const fetcher = options.fetch ?? fetchDirectories;
  const listing = ref<DirectoryListing | null>(null);
  const loading = ref(false);
  const error = ref<MessageDescriptor | null>(null);
  const searchQuery = ref("");
  const includeHidden = ref(false);

  let activeController: AbortController | null = null;
  let requestVersion = 0;
  let lastRequestedPath: string | undefined;

  function abortActiveRequest(): void {
    activeController?.abort();
    activeController = null;
  }

  async function loadDirectory(targetPath?: string): Promise<void> {
    const version = ++requestVersion;
    const generation = getRemoteSessionGeneration();
    abortActiveRequest();
    const controller = new AbortController();
    activeController = controller;
    lastRequestedPath = targetPath;
    loading.value = true;
    error.value = null;

    try {
      const result = await fetcher({
        path: targetPath,
        includeHidden: includeHidden.value,
        limit: options.limit,
        signal: controller.signal,
      });
      if (
        version !== requestVersion ||
        !options.open() ||
        generation !== getRemoteSessionGeneration()
      ) {
        return;
      }
      listing.value = result;
    } catch (caught) {
      if (
        version !== requestVersion ||
        controller.signal.aborted ||
        !options.open() ||
        generation !== getRemoteSessionGeneration()
      ) {
        return;
      }
      if (caught instanceof ApiClientError && caught.kind === "canceled") {
        return;
      }
      error.value = describeApiError(caught, "directoryPicker.loadFailed");
    } finally {
      if (version === requestVersion) {
        if (activeController === controller) {
          activeController = null;
        }
        loading.value = false;
      }
    }
  }

  function navigateTo(path: string): void {
    searchQuery.value = "";
    void loadDirectory(path);
  }

  function goUp(): void {
    const parent = listing.value?.parentPath;
    if (!parent || loading.value) {
      return;
    }
    navigateTo(parent);
  }

  function refresh(): void {
    if (loading.value) {
      return;
    }
    void loadDirectory(listing.value?.currentPath ?? lastRequestedPath);
  }

  function retry(): void {
    if (loading.value) {
      return;
    }
    void loadDirectory(lastRequestedPath ?? listing.value?.currentPath);
  }

  function setIncludeHidden(next: boolean): void {
    if (includeHidden.value === next) {
      return;
    }
    includeHidden.value = next;
    if (options.open()) {
      void loadDirectory(listing.value?.currentPath ?? lastRequestedPath);
    }
  }

  function confirmSelection(): void {
    const selectedPath = listing.value?.rawCurrentPath;
    if (!selectedPath || loading.value) {
      return;
    }
    options.onSelect(selectedPath);
  }

  function close(): void {
    requestVersion += 1;
    abortActiveRequest();
    loading.value = false;
    options.onClose();
  }

  const breadcrumbs = computed(() =>
    listing.value ? parseDirectoryBreadcrumbs(listing.value.currentPath) : [],
  );

  const filteredEntries = computed(() =>
    listing.value ? filterDirectoryEntries(listing.value.entries, searchQuery.value) : [],
  );

  const occupiedKeys = computed(() => {
    const keys = new Set<string>();
    for (const path of options.occupiedPaths?.() ?? []) {
      const key = normalizeDirectoryCompareKey(path);
      if (key) {
        keys.add(key);
      }
    }
    return keys;
  });

  function isOccupied(path: string): boolean {
    const key = normalizeDirectoryCompareKey(path);
    return key.length > 0 && occupiedKeys.value.has(key);
  }

  function isCurrentPath(path: string): boolean {
    if (!listing.value) {
      return false;
    }
    return (
      normalizeDirectoryCompareKey(listing.value.currentPath) === normalizeDirectoryCompareKey(path)
    );
  }

  const extraQuickPaths = computed<DirectoryQuickChip[]>(() => {
    const seen = new Set<string>();
    if (listing.value) {
      const homeKey = normalizeDirectoryCompareKey(listing.value.homePath);
      if (homeKey) {
        seen.add(homeKey);
      }
      for (const root of listing.value.roots) {
        const rootKey = normalizeDirectoryCompareKey(root.path);
        if (rootKey) {
          seen.add(rootKey);
        }
      }
    }

    const chips: DirectoryQuickChip[] = [];
    for (const rawPath of options.quickPaths?.() ?? []) {
      const normalized = normalizeSlashes(rawPath);
      const key = normalizeDirectoryCompareKey(normalized);
      if (!key || seen.has(key)) {
        continue;
      }
      seen.add(key);
      chips.push({ label: formatDirectoryChipLabel(normalized), path: normalized });
      if (chips.length >= DEFAULT_QUICK_PARENT_LIMIT) {
        break;
      }
    }
    return chips;
  });

  const currentDisplayPath = computed(() => listing.value?.rawCurrentPath ?? "");
  const canGoUp = computed(() => Boolean(listing.value?.parentPath) && !loading.value);
  const canConfirm = computed(() => Boolean(listing.value?.rawCurrentPath) && !loading.value);

  watch(
    options.open,
    (isOpen) => {
      if (isOpen) {
        listing.value = null;
        error.value = null;
        searchQuery.value = "";
        includeHidden.value = false;
        void loadDirectory(options.initialPath());
      } else {
        requestVersion += 1;
        abortActiveRequest();
        loading.value = false;
      }
    },
    { immediate: true },
  );

  const unsubscribeInstanceChange = onRemoteInstanceChange(() => {
    requestVersion += 1;
    abortActiveRequest();
    listing.value = null;
    error.value = null;
    loading.value = false;
    if (options.open()) {
      options.onClose();
    }
  });

  if (getCurrentScope()) {
    onScopeDispose(() => {
      unsubscribeInstanceChange();
      requestVersion += 1;
      abortActiveRequest();
    });
  }

  return {
    listing: readonly(listing),
    loading: readonly(loading),
    error: readonly(error),
    searchQuery,
    includeHidden: computed({
      get: () => includeHidden.value,
      set: (value: boolean) => setIncludeHidden(value),
    }),
    breadcrumbs,
    filteredEntries,
    extraQuickPaths,
    currentDisplayPath,
    canGoUp,
    canConfirm,
    isOccupied,
    isCurrentPath,
    navigateTo,
    goUp,
    refresh,
    retry,
    confirmSelection,
    close,
  };
}

export function useDirectoryPickerViewport() {
  const mediaQuery =
    typeof window !== "undefined" && typeof window.matchMedia === "function"
      ? window.matchMedia(DIRECTORY_PICKER_MOBILE_QUERY)
      : undefined;
  const mobile = ref(mediaQuery?.matches ?? false);

  function sync(): void {
    mobile.value = mediaQuery?.matches ?? false;
  }

  mediaQuery?.addEventListener?.("change", sync);
  if (getCurrentScope()) {
    onScopeDispose(() => {
      mediaQuery?.removeEventListener?.("change", sync);
    });
  }

  return {
    mobile: readonly(mobile),
    hostKind: computed<"sheet" | "dialog">(() => (mobile.value ? "sheet" : "dialog")),
    sync,
  };
}

export type UseRoomWorkspaceDirectoryPickerOptions = {
  rooms: () => readonly Room[];
  editingRoom: () => Room | undefined;
  mode: () => "room" | "member" | undefined;
  saving: () => boolean;
  name: Ref<string>;
  workspacePath: Ref<string>;
  errors: Ref<Record<string, MessageDescriptor>>;
  pickNative?: (initialPath?: string) => Promise<string | null>;
};

export function useRoomWorkspaceDirectoryPicker(options: UseRoomWorkspaceDirectoryPickerOptions) {
  const { canPickDirectory } = useDesktopPathPickerCapabilities();
  const directoryPickerOpen = ref(false);

  const quickParentPaths = computed(() => deriveQuickParentPaths(options.rooms(), [], 8));
  const occupiedPaths = computed(() => {
    const editingId = options.editingRoom()?.id;
    return options
      .rooms()
      .filter((room) => room.id !== editingId)
      .map((room) => room.workspacePath || room.rawWorkspacePath)
      .filter((path) => path.trim().length > 0);
  });

  function applySelectedDirectory(selected: string): void {
    options.workspacePath.value = selected;
    delete options.errors.value.workspacePath;
    if (!options.editingRoom() && !options.name.value.trim()) {
      const derived = deriveProjectNameFromPath(selected);
      if (derived) {
        options.name.value = derived;
        delete options.errors.value.name;
      }
    }
  }

  const nativePicker = useDesktopPathPickerField({
    available: canPickDirectory,
    disabled: options.saving,
    pick: options.pickNative ?? pickDesktopDirectory,
    getInitialPath: () => options.workspacePath.value,
    getContext: () => `${options.mode() ?? ""}:${options.editingRoom()?.id ?? ""}`,
    isStale: () => options.mode() !== "room",
    onSelected: applySelectedDirectory,
    onError: () => {
      options.errors.value.workspacePath = { key: "setup.browsePathFailed" };
    },
  });

  const pickingPath = nativePicker.picking;

  function browse(): void {
    if (options.saving() || pickingPath.value) {
      return;
    }
    if (canPickDirectory.value) {
      void nativePicker.browse();
      return;
    }
    directoryPickerOpen.value = true;
  }

  function selectEmbedded(selected: string): void {
    directoryPickerOpen.value = false;
    applySelectedDirectory(selected);
  }

  function closeEmbedded(): void {
    directoryPickerOpen.value = false;
  }

  function reset(): void {
    directoryPickerOpen.value = false;
  }

  return {
    canPickDirectory,
    directoryPickerOpen: readonly(directoryPickerOpen),
    pickingPath,
    quickParentPaths,
    occupiedPaths,
    browse,
    selectEmbedded,
    closeEmbedded,
    reset,
  };
}
