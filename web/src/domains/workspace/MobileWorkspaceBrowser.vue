<template>
  <section class="mwb-root" :aria-label="t('workspace.sidebar.title')">
    <header class="mwb-toolbar">
      <button
        v-if="hasMultipleRoots"
        type="button"
        class="mwb-root-trigger"
        data-testid="mobile-ws-root-trigger"
        :aria-label="t('workspace.mobile.rootPickerTitle')"
        :aria-expanded="rootSheetOpen"
        @click="rootSheetOpen = true"
      >
        <FolderGit2 class="mwb-root-icon" :size="15" aria-hidden="true" />
        <span class="mwb-root-copy">
          <span class="mwb-root-label">{{ activeRootDisplayLabel }}</span>
          <span v-if="activeRootBranch" class="mwb-root-branch">{{ activeRootBranch }}</span>
        </span>
        <ChevronDown class="mwb-root-chevron" :size="14" aria-hidden="true" />
      </button>
      <div v-else class="mwb-root-static" data-testid="mobile-ws-root-static">
        <FolderGit2 class="mwb-root-icon" :size="15" aria-hidden="true" />
        <span class="mwb-root-copy">
          <span class="mwb-root-label">{{ activeRootDisplayLabel }}</span>
          <span v-if="activeRootBranch" class="mwb-root-branch">{{ activeRootBranch }}</span>
        </span>
      </div>

      <div class="mwb-toolbar-actions">
        <button
          type="button"
          class="icon-button mwb-icon-btn"
          :class="{ 'is-active': searchExpanded && !isChangesMode }"
          :aria-pressed="searchExpanded && !isChangesMode"
          :title="searchToggleLabel"
          :aria-label="searchToggleLabel"
          data-testid="mobile-ws-search-toggle"
          @click="toggleSearch"
        >
          <Search :size="16" aria-hidden="true" />
        </button>

        <button
          type="button"
          class="icon-button mwb-icon-btn"
          :class="{ 'is-active': isChangesMode }"
          :aria-pressed="isChangesMode"
          :title="changesToggleLabel"
          :aria-label="changesToggleLabel"
          data-testid="mobile-ws-toggle-changes"
          @click="toggleChangesMode"
        >
          <FileDiff :size="16" aria-hidden="true" />
        </button>

        <button
          type="button"
          class="icon-button mwb-icon-btn"
          :disabled="isRefreshing"
          :title="t('workspace.sidebar.refresh')"
          :aria-label="t('workspace.sidebar.refresh')"
          data-testid="mobile-ws-refresh"
          @click="refreshCurrent"
        >
          <RefreshCw :class="{ 'mwb-spin': isRefreshing }" :size="16" aria-hidden="true" />
        </button>
      </div>
    </header>

    <div
      v-if="searchExpanded && !isChangesMode"
      class="mwb-search-bar"
      data-testid="mobile-ws-search-bar"
    >
      <div class="mwb-search-field">
        <Search class="mwb-search-icon" :size="14" aria-hidden="true" />
        <input
          ref="searchInputRef"
          v-model="localSearchQuery"
          type="search"
          class="mwb-search-input"
          :placeholder="t('workspace.sidebar.searchPlaceholder')"
          :aria-label="t('workspace.sidebar.searchPlaceholder')"
          data-testid="mobile-ws-search-input"
          @input="onSearchInput"
          @keydown.escape.prevent="closeSearch"
        />
        <button
          type="button"
          class="mwb-search-close"
          :aria-label="t('workspace.mobile.closeSearch')"
          data-testid="mobile-ws-search-close"
          @click="closeSearch"
        >
          <X :size="15" aria-hidden="true" />
        </button>
      </div>
    </div>

    <div
      v-if="!isChangesMode && !isShowingSearchResults && !isAllRootsSelected && activeRoot"
      class="mwb-breadcrumb"
      data-testid="mobile-ws-breadcrumb"
    >
      <button
        v-if="currentDirPath"
        type="button"
        class="mwb-breadcrumb-back"
        :aria-label="t('workspace.mobile.parentDir')"
        :title="t('workspace.mobile.parentDir')"
        data-testid="mobile-ws-parent-dir"
        @click="goParentDir"
      >
        <ArrowLeft :size="14" aria-hidden="true" />
      </button>
      <nav class="mwb-breadcrumb-trail" :aria-label="t('workspace.sidebar.rootDirectoryLabel')">
        <button
          type="button"
          class="mwb-breadcrumb-seg"
          :class="{ 'is-current': !currentDirPath }"
          data-testid="mobile-ws-crumb-root"
          @click="navigateDir('')"
        >
          {{ activeRoot.label }}
        </button>
        <template v-for="(segment, index) in pathSegments" :key="segment.path">
          <ChevronRight class="mwb-breadcrumb-sep" :size="12" aria-hidden="true" />
          <button
            type="button"
            class="mwb-breadcrumb-seg"
            :class="{ 'is-current': index === pathSegments.length - 1 }"
            @click="navigateDir(segment.path)"
          >
            {{ segment.label }}
          </button>
        </template>
      </nav>
    </div>

    <div
      ref="scrollRef"
      class="mwb-scroll"
      @touchstart="pullToRefresh.onTouchStart"
      @touchmove="pullToRefresh.onTouchMove"
      @touchend="pullToRefresh.onTouchEnd"
      @touchcancel="pullToRefresh.onTouchCancel"
    >
      <div
        v-if="pullToRefresh.phase.value !== 'idle'"
        class="mwb-pull-indicator"
        role="status"
        aria-live="polite"
        :data-phase="pullToRefresh.phase.value"
        :style="{ height: `${pullIndicatorHeight}px` }"
      >
        <LoaderCircle
          v-if="pullToRefresh.phase.value === 'refreshing'"
          class="mwb-pull-icon mwb-spin"
          :size="14"
          aria-hidden="true"
        />
        <ArrowDown
          v-else
          class="mwb-pull-icon"
          :class="{ 'is-ready': pullToRefresh.phase.value === 'ready' }"
          :size="14"
          aria-hidden="true"
        />
        <span>{{ pullRefreshLabel }}</span>
      </div>

      <template v-if="isChangesMode">
        <div
          v-if="workspace.changesLoading.value && workspace.rootChanges.value.length === 0"
          class="mwb-state"
        >
          <LoaderCircle class="mwb-spin" :size="16" aria-hidden="true" />
          <span>{{ t("workspace.sidebar.changesLoading") }}</span>
        </div>
        <div v-else-if="workspace.changesError.value" class="mwb-state is-error">
          <AlertCircle :size="16" aria-hidden="true" />
          <span>{{ t("workspace.sidebar.changesError") }}</span>
          <button type="button" class="mwb-retry-btn" @click="workspace.loadChanges()">
            {{ t("workspace.sidebar.retry") }}
          </button>
        </div>
        <div v-else-if="filteredChangesClean" class="mwb-empty-card">
          <CheckCircle2 class="mwb-empty-icon is-success" :size="18" aria-hidden="true" />
          <div class="mwb-empty-copy">
            <p class="mwb-empty-title">{{ t("workspace.sidebar.changesEmptyTitle") }}</p>
            <p class="mwb-empty-hint">{{ t("workspace.sidebar.changesEmptyHint") }}</p>
          </div>
        </div>
        <div v-else-if="filteredChangeGroups.length === 0" class="mwb-state">
          <span>{{ t("workspace.sidebar.changesEmptyTitle") }}</span>
        </div>
        <ul v-else class="mwb-change-groups" data-testid="mobile-ws-changes-list">
          <li v-for="group in filteredChangeGroups" :key="group.rootId" class="mwb-change-group">
            <div class="mwb-change-group-header">
              <span class="mwb-change-group-title">
                <span class="mwb-change-group-name">{{ group.rootLabel }}</span>
                <span v-if="group.branch" class="mwb-change-group-branch">
                  <GitBranch :size="11" aria-hidden="true" />
                  <span>{{ group.branch }}</span>
                </span>
              </span>
              <span class="mwb-change-group-meta">
                <span class="mwb-kind-badge" :data-kind="group.kind">
                  {{
                    group.kind === "main"
                      ? t("workspace.sidebar.rootMainBadge")
                      : t("workspace.sidebar.rootWorktreeBadge")
                  }}
                </span>
                <span
                  v-if="groupStats(group).insertions > 0 || groupStats(group).deletions > 0"
                  class="mwb-stats"
                >
                  <span v-if="groupStats(group).insertions > 0" class="mwb-stat-add">
                    +{{ groupStats(group).insertions }}
                  </span>
                  <span v-if="groupStats(group).deletions > 0" class="mwb-stat-del">
                    -{{ groupStats(group).deletions }}
                  </span>
                </span>
              </span>
            </div>

            <div v-if="!group.isGitRepo" class="mwb-non-git-card">
              <GitBranch :size="16" aria-hidden="true" />
              <p class="mwb-empty-title">{{ t("workspace.sidebar.nonGitRepoTitle") }}</p>
              <p class="mwb-empty-hint">{{ t("workspace.sidebar.nonGitRepoHint") }}</p>
            </div>
            <div v-else-if="group.files.length === 0" class="mwb-group-clean">
              <CheckCircle2 :size="14" aria-hidden="true" />
              <span>{{ t("workspace.sidebar.changesEmptyTitle") }}</span>
            </div>
            <ul v-else class="mwb-row-list">
              <li v-for="file in group.files" :key="`${group.rootId}:${file.path}`">
                <button
                  type="button"
                  class="mwb-row is-change"
                  data-testid="mobile-ws-change-row"
                  @click="emit('open-diff', { rootId: group.rootId, path: file.path })"
                >
                  <span class="mwb-status-badge" :data-tone="statusTone(file.status)">
                    {{ formatStatusLetter(file.status) }}
                  </span>
                  <span class="mwb-row-copy">
                    <span class="mwb-row-name">{{ fileBaseName(file.path) }}</span>
                    <span class="mwb-row-sub">
                      {{ fileParentDir(file.path) || t("workspace.sidebar.rootDirectoryLabel") }}
                    </span>
                  </span>
                  <span class="mwb-stats">
                    <span
                      v-if="typeof file.insertions === 'number' && file.insertions > 0"
                      class="mwb-stat-add"
                    >
                      +{{ file.insertions }}
                    </span>
                    <span
                      v-if="typeof file.deletions === 'number' && file.deletions > 0"
                      class="mwb-stat-del"
                    >
                      -{{ file.deletions }}
                    </span>
                  </span>
                  <ChevronRight class="mwb-row-arrow" :size="14" aria-hidden="true" />
                </button>
              </li>
              <li v-if="group.truncated" class="mwb-truncated-hint">
                {{ t("workspace.sidebar.changesTruncated") }}
              </li>
            </ul>
          </li>
        </ul>
      </template>

      <template v-else-if="isShowingSearchResults">
        <div v-if="workspace.searchLoading.value" class="mwb-state">
          <LoaderCircle class="mwb-spin" :size="16" aria-hidden="true" />
          <span>{{ t("workspace.sidebar.searchLoading") }}</span>
        </div>
        <div v-else-if="workspace.searchError.value" class="mwb-state is-error">
          <AlertCircle :size="16" aria-hidden="true" />
          <span>{{ t("workspace.sidebar.searchError") }}</span>
          <button type="button" class="mwb-retry-btn" @click="triggerSearch(localSearchQuery)">
            {{ t("workspace.sidebar.retry") }}
          </button>
        </div>
        <div v-else-if="workspace.searchMatches.value.length === 0" class="mwb-state">
          <span>{{ t("workspace.sidebar.searchEmpty") }}</span>
        </div>
        <div v-else class="mwb-search-results" data-testid="mobile-ws-search-results">
          <div class="mwb-search-meta">
            {{
              t("workspace.mobile.searchMatchesCount", {
                count: workspace.searchMatches.value.length,
              })
            }}
          </div>
          <ul class="mwb-row-list">
            <li
              v-for="match in workspace.searchMatches.value"
              :key="`${match.rootId}:${match.path}`"
            >
              <button
                type="button"
                class="mwb-row"
                data-testid="mobile-ws-search-row"
                @click="emit('open-file', { rootId: match.rootId, path: match.path })"
              >
                <FileCode2
                  v-if="isCodeFile(match.name)"
                  class="mwb-row-icon"
                  :size="16"
                  aria-hidden="true"
                />
                <FileText v-else class="mwb-row-icon" :size="16" aria-hidden="true" />
                <span class="mwb-row-copy">
                  <span class="mwb-row-name">{{ match.name }}</span>
                  <span class="mwb-row-sub">
                    {{ match.directory || t("workspace.sidebar.rootDirectoryLabel") }}
                  </span>
                </span>
                <span v-if="hasMultipleRoots" class="mwb-root-pill">
                  {{
                    workspace.getRootBadgeLabel(match.rootId, t("workspace.sidebar.rootMainBadge"))
                  }}
                </span>
              </button>
            </li>
            <li v-if="workspace.searchTruncated.value" class="mwb-truncated-hint">
              {{
                t("workspace.sidebar.searchTruncated", {
                  count: workspace.searchMatches.value.length,
                })
              }}
            </li>
          </ul>
        </div>
      </template>

      <template v-else>
        <div
          v-if="workspace.rootsLoading.value && workspace.roots.value.length === 0"
          class="mwb-state"
        >
          <LoaderCircle class="mwb-spin" :size="16" aria-hidden="true" />
          <span>{{ t("workspace.sidebar.rootsLoading") }}</span>
        </div>
        <div v-else-if="workspace.rootsError.value" class="mwb-state is-error">
          <AlertCircle :size="16" aria-hidden="true" />
          <span>{{ t("workspace.sidebar.rootsError") }}</span>
          <button type="button" class="mwb-retry-btn" @click="workspace.loadRoots(true)">
            {{ t("workspace.sidebar.retry") }}
          </button>
        </div>
        <div v-else-if="workspace.roots.value.length === 0" class="mwb-state">
          <span>{{ t("workspace.sidebar.rootsEmpty") }}</span>
        </div>

        <ul v-else-if="isAllRootsSelected" class="mwb-row-list" data-testid="mobile-ws-root-list">
          <li v-for="root in workspace.roots.value" :key="root.rootId">
            <button
              type="button"
              class="mwb-row is-dir"
              data-testid="mobile-ws-root-list-row"
              @click="selectRoot(root.rootId)"
            >
              <Folder class="mwb-row-icon is-folder" :size="17" aria-hidden="true" />
              <span class="mwb-row-copy">
                <span class="mwb-row-name">{{ root.label }}</span>
                <span v-if="root.branch" class="mwb-row-sub mwb-row-branch">
                  <GitBranch :size="11" aria-hidden="true" />
                  <span>{{ root.branch }}</span>
                </span>
              </span>
              <span class="mwb-kind-badge" :data-kind="root.kind">
                {{
                  root.kind === "main"
                    ? t("workspace.sidebar.rootMainBadge")
                    : t("workspace.sidebar.rootWorktreeBadge")
                }}
              </span>
              <ChevronRight class="mwb-row-arrow" :size="15" aria-hidden="true" />
            </button>
          </li>
        </ul>

        <div v-else-if="currentDirNode?.loading && !currentDirNode.loaded" class="mwb-state">
          <LoaderCircle class="mwb-spin" :size="16" aria-hidden="true" />
          <span>{{ t("workspace.sidebar.treeLoading") }}</span>
        </div>
        <div v-else-if="currentDirNode?.error" class="mwb-state is-error">
          <AlertCircle :size="16" aria-hidden="true" />
          <span>{{ t("workspace.sidebar.treeError") }}</span>
          <button
            type="button"
            class="mwb-retry-btn"
            @click="workspace.loadDir(effectiveRootId, currentDirPath, true)"
          >
            {{ t("workspace.sidebar.retry") }}
          </button>
        </div>
        <div
          v-else-if="currentDirNode?.loaded && currentDirNode.entries.length === 0"
          class="mwb-state"
        >
          <span>{{ t("workspace.sidebar.treeEmpty") }}</span>
        </div>
        <ul v-else-if="currentDirNode" class="mwb-row-list" data-testid="mobile-ws-tree-list">
          <li v-for="entry in currentDirNode.entries" :key="`${effectiveRootId}:${entry.path}`">
            <button
              v-if="entry.kind === 'dir'"
              type="button"
              class="mwb-row is-dir"
              :class="{ 'is-ignored': entry.ignored }"
              data-testid="mobile-ws-dir-row"
              @click="navigateDir(entry.path)"
            >
              <Folder class="mwb-row-icon is-folder" :size="17" aria-hidden="true" />
              <span class="mwb-row-copy">
                <span class="mwb-row-name">{{ entry.name }}</span>
              </span>
              <ChevronRight class="mwb-row-arrow" :size="15" aria-hidden="true" />
            </button>
            <button
              v-else
              type="button"
              class="mwb-row is-file"
              :class="{ 'is-ignored': entry.ignored }"
              data-testid="mobile-ws-file-row"
              @click="emit('open-file', { rootId: effectiveRootId, path: entry.path })"
            >
              <FileCode2
                v-if="isCodeFile(entry.name)"
                class="mwb-row-icon"
                :size="16"
                aria-hidden="true"
              />
              <FileText v-else class="mwb-row-icon" :size="16" aria-hidden="true" />
              <span class="mwb-row-copy">
                <span class="mwb-row-name">{{ entry.name }}</span>
              </span>
              <span class="mwb-file-meta">
                <span
                  v-if="entryStatus(entry.path)"
                  class="mwb-status-badge"
                  :data-tone="statusTone(entryStatus(entry.path)!)"
                >
                  {{ entryStatus(entry.path) }}
                </span>
                <span class="mwb-file-size">{{ formatFileSize(entry.size) }}</span>
              </span>
            </button>
          </li>
          <li v-if="currentDirNode.truncated" class="mwb-truncated-hint">
            {{ t("workspace.sidebar.treeTruncated") }}
          </li>
        </ul>
      </template>
    </div>

    <AppSheet
      v-if="hasMultipleRoots"
      :open="active && rootSheetOpen"
      :title="t('workspace.mobile.rootPickerTitle')"
      content-class="mwb-root-sheet"
      @update:open="rootSheetOpen = $event"
      @close="rootSheetOpen = false"
    >
      <div class="mwb-sheet-list" role="list">
        <button
          type="button"
          class="mwb-sheet-item"
          :class="{ 'is-selected': isAllRootsSelected }"
          role="listitem"
          data-testid="mobile-ws-sheet-all-roots"
          @click="selectRoot(ALL_ROOTS_ID)"
        >
          <span class="mwb-sheet-item-copy">
            <span class="mwb-sheet-item-title">
              {{ t("workspace.mobile.allRoots", { count: workspace.roots.value.length }) }}
            </span>
            <span class="mwb-sheet-item-sub">{{ t("workspace.mobile.allRootsHint") }}</span>
          </span>
          <Check v-if="isAllRootsSelected" class="mwb-sheet-check" :size="16" aria-hidden="true" />
        </button>

        <button
          v-for="root in workspace.roots.value"
          :key="root.rootId"
          type="button"
          class="mwb-sheet-item"
          :class="{ 'is-selected': effectiveRootId === root.rootId }"
          role="listitem"
          data-testid="mobile-ws-sheet-root-item"
          @click="selectRoot(root.rootId)"
        >
          <span class="mwb-sheet-item-copy">
            <span class="mwb-sheet-item-head">
              <span class="mwb-sheet-item-title">{{ root.label }}</span>
              <span class="mwb-kind-badge" :data-kind="root.kind">
                {{
                  root.kind === "main"
                    ? t("workspace.sidebar.rootMainBadge")
                    : t("workspace.sidebar.rootWorktreeBadge")
                }}
              </span>
            </span>
            <span v-if="root.branch || rootChangeCount(root.rootId) > 0" class="mwb-sheet-item-sub">
              <span v-if="root.branch" class="mwb-sheet-branch">
                <GitBranch :size="11" aria-hidden="true" />
                <span>{{ root.branch }}</span>
              </span>
              <span v-if="rootChangeCount(root.rootId) > 0" class="mwb-sheet-changes">
                {{
                  t("workspace.sidebar.rootChangesCount", {
                    count: rootChangeCount(root.rootId),
                  })
                }}
              </span>
            </span>
          </span>
          <Check
            v-if="effectiveRootId === root.rootId"
            class="mwb-sheet-check"
            :size="16"
            aria-hidden="true"
          />
        </button>
      </div>
    </AppSheet>
  </section>
</template>

<script setup lang="ts">
  import {
    AlertCircle,
    ArrowDown,
    ArrowLeft,
    Check,
    CheckCircle2,
    ChevronDown,
    ChevronRight,
    FileCode2,
    FileDiff,
    FileText,
    Folder,
    FolderGit2,
    GitBranch,
    LoaderCircle,
    RefreshCw,
    Search,
    X,
  } from "@lucide/vue";
  import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";

  import AppSheet from "@/components/AppSheet.vue";
  import { usePullToRefresh } from "@/composables/usePullToRefresh";
  import { useBackHandler } from "@/services/mobileBack";
  import type { WorkspaceRootChanges } from "@/services/workspaceFilesApi";
  import type { WorkspaceMultiRootStore } from "./useWorkspaceMultiRoot";
  import { useWorkspaceText } from "./workspaceI18n";
  import {
    fileBaseName,
    fileExtension,
    fileParentDir,
    formatFileSize,
    formatStatusLetter,
    normalizeRelativePath,
    statusTone,
    summarizeRootChanges,
  } from "./workspacePaths";

  const ALL_ROOTS_ID = "__all__";
  const SEARCH_DEBOUNCE_MS = 180;

  const CODE_EXTENSIONS = new Set([
    ".ts",
    ".tsx",
    ".mts",
    ".cts",
    ".js",
    ".jsx",
    ".mjs",
    ".cjs",
    ".vue",
    ".py",
    ".go",
    ".rs",
    ".java",
    ".kt",
    ".c",
    ".h",
    ".cpp",
    ".cc",
    ".cs",
    ".sql",
    ".sh",
    ".ps1",
    ".json",
    ".yaml",
    ".yml",
    ".toml",
    ".css",
    ".scss",
    ".html",
  ]);

  const props = withDefaults(
    defineProps<{
      workspace: WorkspaceMultiRootStore;
      activeChannelId?: string | null;
      active?: boolean;
    }>(),
    {
      activeChannelId: null,
      active: true,
    },
  );

  const emit = defineEmits<{
    (e: "open-file", payload: { rootId: string; path: string }): void;
    (e: "open-diff", payload: { rootId: string; path: string }): void;
  }>();

  const t = useWorkspaceText();

  const scrollRef = ref<HTMLElement | null>(null);
  const searchInputRef = ref<HTMLInputElement | null>(null);

  const manualRootId = ref<string | null>(null);
  const currentDirPath = ref("");
  const rootSheetOpen = ref(false);
  const searchExpanded = ref(false);
  const localSearchQuery = ref("");
  let searchTimer: ReturnType<typeof setTimeout> | null = null;

  const hasMultipleRoots = computed(() => props.workspace.roots.value.length > 1);
  const isChangesMode = computed(() => props.workspace.sidebarMode.value === "changes");

  const effectiveRootId = computed(() => {
    const roots = props.workspace.roots.value;
    if (roots.length === 0) {
      return "";
    }
    if (manualRootId.value === ALL_ROOTS_ID && roots.length > 1) {
      return ALL_ROOTS_ID;
    }
    if (manualRootId.value && roots.some((r) => r.rootId === manualRootId.value)) {
      return manualRootId.value;
    }
    if (props.activeChannelId) {
      const channelRoot = roots.find((r) => r.channelId === props.activeChannelId);
      if (channelRoot) {
        return channelRoot.rootId;
      }
    }
    const mainRoot = roots.find((r) => r.kind === "main");
    return (mainRoot ?? roots[0]).rootId;
  });

  const isAllRootsSelected = computed(() => effectiveRootId.value === ALL_ROOTS_ID);

  const activeRoot = computed(() =>
    isAllRootsSelected.value || !effectiveRootId.value
      ? null
      : (props.workspace.rootById.value.get(effectiveRootId.value) ?? null),
  );

  const activeRootDisplayLabel = computed(() => {
    if (isAllRootsSelected.value) {
      return t("workspace.mobile.allRoots", { count: props.workspace.roots.value.length });
    }
    return activeRoot.value?.label || t("workspace.sidebar.title");
  });

  const activeRootBranch = computed(() => activeRoot.value?.branch ?? "");

  const isShowingSearchResults = computed(
    () => !isChangesMode.value && searchExpanded.value && localSearchQuery.value.trim().length > 0,
  );

  const searchToggleLabel = computed(() =>
    searchExpanded.value && !isChangesMode.value
      ? t("workspace.mobile.closeSearch")
      : t("workspace.mobile.openSearch"),
  );

  const changesToggleLabel = computed(() =>
    isChangesMode.value ? t("workspace.sidebar.toggleFiles") : t("workspace.sidebar.toggleChanges"),
  );

  const isRefreshing = computed(
    () =>
      props.workspace.rootsLoading.value ||
      props.workspace.changesLoading.value ||
      Boolean(currentDirNode.value?.loading),
  );

  const currentDirNode = computed(() => {
    if (isAllRootsSelected.value || !effectiveRootId.value) {
      return undefined;
    }
    return props.workspace.getTreeState(effectiveRootId.value, currentDirPath.value);
  });

  const pathSegments = computed(() => {
    const normalized = normalizeRelativePath(currentDirPath.value);
    if (!normalized) {
      return [];
    }
    const parts = normalized.split("/").filter(Boolean);
    const segments: { label: string; path: string }[] = [];
    for (let i = 0; i < parts.length; i += 1) {
      segments.push({
        label: parts[i]!,
        path: parts.slice(0, i + 1).join("/"),
      });
    }
    return segments;
  });

  const filteredChangeGroups = computed(() => {
    const groups = props.workspace.rootChanges.value;
    if (isAllRootsSelected.value || !effectiveRootId.value || !hasMultipleRoots.value) {
      return groups;
    }
    return groups.filter((group) => group.rootId === effectiveRootId.value);
  });

  const filteredChangesClean = computed(() => {
    const groups = filteredChangeGroups.value;
    if (groups.length === 0) {
      return false;
    }
    return groups.every((group) => group.isGitRepo && group.files.length === 0);
  });

  const pullToRefresh = usePullToRefresh({
    enabled: () => props.active,
    refreshing: () => isRefreshing.value,
    canPull: () => (scrollRef.value?.scrollTop ?? 0) <= 1,
    onRefresh: async () => {
      await refreshCurrent();
    },
  });

  const pullIndicatorHeight = computed(() =>
    pullToRefresh.phase.value === "refreshing"
      ? 32
      : Math.max(28, Math.round(pullToRefresh.pullDistance.value)),
  );

  const pullRefreshLabel = computed(() => {
    if (pullToRefresh.phase.value === "refreshing") {
      return t("pullRefresh.refreshing");
    }
    if (pullToRefresh.phase.value === "ready") {
      return t("pullRefresh.release");
    }
    return t("pullRefresh.pull");
  });

  function isCodeFile(name: string): boolean {
    return CODE_EXTENSIONS.has(fileExtension(name));
  }

  function entryStatus(path: string): string | null {
    if (isAllRootsSelected.value || !effectiveRootId.value) {
      return null;
    }
    return props.workspace.getFileStatus(effectiveRootId.value, path);
  }

  function groupStats(group: WorkspaceRootChanges) {
    return summarizeRootChanges(group);
  }

  function rootChangeCount(rootId: string): number {
    return props.workspace.changesByRootId.value.get(rootId)?.files.length ?? 0;
  }

  function clearSearchTimer(): void {
    if (searchTimer) {
      clearTimeout(searchTimer);
      searchTimer = null;
    }
  }

  function searchScopeRootId(): string | undefined {
    return isAllRootsSelected.value || !effectiveRootId.value ? undefined : effectiveRootId.value;
  }

  function triggerSearch(query: string): void {
    clearSearchTimer();
    const trimmed = query.trim();
    void props.workspace.runSearch(trimmed, trimmed ? searchScopeRootId() : undefined);
  }

  function onSearchInput(): void {
    clearSearchTimer();
    const trimmed = localSearchQuery.value.trim();
    if (!trimmed) {
      void props.workspace.runSearch("");
      return;
    }
    searchTimer = setTimeout(() => {
      searchTimer = null;
      void props.workspace.runSearch(trimmed, searchScopeRootId());
    }, SEARCH_DEBOUNCE_MS);
  }

  function closeSearch(): void {
    clearSearchTimer();
    searchExpanded.value = false;
    localSearchQuery.value = "";
    props.workspace.clearSearch();
  }

  async function openSearch(): Promise<void> {
    if (isChangesMode.value) {
      props.workspace.setSidebarMode("files");
    }
    searchExpanded.value = true;
    await nextTick();
    searchInputRef.value?.focus();
  }

  function toggleSearch(): void {
    if (searchExpanded.value && !isChangesMode.value) {
      closeSearch();
      return;
    }
    void openSearch();
  }

  function toggleChangesMode(): void {
    if (isChangesMode.value) {
      props.workspace.setSidebarMode("files");
      ensureCurrentDirLoaded();
      return;
    }
    closeSearch();
    props.workspace.setSidebarMode("changes");
  }

  function ensureCurrentDirLoaded(force = false): void {
    if (
      !props.active ||
      !props.workspace.roomId.value ||
      isChangesMode.value ||
      isAllRootsSelected.value ||
      !effectiveRootId.value
    ) {
      return;
    }
    void props.workspace.loadDir(effectiveRootId.value, currentDirPath.value, force);
  }

  function scrollToTop(): void {
    if (scrollRef.value) {
      scrollRef.value.scrollTop = 0;
    }
  }

  function navigateDir(rawPath: string): void {
    const nextPath = normalizeRelativePath(rawPath);
    currentDirPath.value = nextPath;
    scrollToTop();
    if (!isAllRootsSelected.value && effectiveRootId.value && props.workspace.roomId.value) {
      void props.workspace.loadDir(effectiveRootId.value, nextPath, false);
    }
  }

  function goParentDir(): void {
    if (!currentDirPath.value) {
      return;
    }
    navigateDir(fileParentDir(currentDirPath.value));
  }

  function selectRoot(rootId: string): void {
    rootSheetOpen.value = false;
    manualRootId.value = rootId;
    currentDirPath.value = "";
    scrollToTop();
    if (searchExpanded.value && localSearchQuery.value.trim()) {
      void props.workspace.runSearch(
        localSearchQuery.value.trim(),
        rootId === ALL_ROOTS_ID ? undefined : rootId,
      );
      return;
    }
    if (!isChangesMode.value && rootId !== ALL_ROOTS_ID && props.workspace.roomId.value) {
      void props.workspace.loadDir(rootId, "", false);
    }
  }

  async function refreshCurrent(): Promise<void> {
    if (!props.workspace.roomId.value) {
      return;
    }
    const tasks: Promise<void>[] = [props.workspace.refreshAll()];
    if (isShowingSearchResults.value) {
      tasks.push(props.workspace.runSearch(localSearchQuery.value.trim(), searchScopeRootId()));
    }
    if (
      !isChangesMode.value &&
      !isAllRootsSelected.value &&
      effectiveRootId.value &&
      (currentDirPath.value !== "" || !props.workspace.expandedRootIds.has(effectiveRootId.value))
    ) {
      tasks.push(props.workspace.loadDir(effectiveRootId.value, currentDirPath.value, true));
    }
    await Promise.all(tasks);
  }

  useBackHandler(
    () =>
      props.active &&
      (rootSheetOpen.value ||
        searchExpanded.value ||
        (!isChangesMode.value && currentDirPath.value !== "")),
    () => {
      if (rootSheetOpen.value) {
        rootSheetOpen.value = false;
        return;
      }
      if (searchExpanded.value) {
        closeSearch();
        return;
      }
      if (!isChangesMode.value && currentDirPath.value !== "") {
        goParentDir();
      }
    },
  );

  watch(
    () => props.workspace.roomId.value,
    () => {
      clearSearchTimer();
      manualRootId.value = null;
      currentDirPath.value = "";
      rootSheetOpen.value = false;
      searchExpanded.value = false;
      localSearchQuery.value = "";
    },
  );

  watch(
    () => props.active,
    (active) => {
      if (!active) {
        rootSheetOpen.value = false;
      }
    },
  );

  watch(
    () => [effectiveRootId.value, props.active, isChangesMode.value] as const,
    ([nextRoot], [prevRoot]) => {
      if (prevRoot && nextRoot !== prevRoot) {
        currentDirPath.value = "";
      }
      ensureCurrentDirLoaded(false);
    },
  );

  onMounted(() => {
    if (isChangesMode.value) {
      if (
        props.workspace.roomId.value &&
        props.workspace.rootChanges.value.length === 0 &&
        !props.workspace.changesLoading.value
      ) {
        void props.workspace.loadChanges();
      }
    } else {
      ensureCurrentDirLoaded(false);
    }
  });

  onBeforeUnmount(() => {
    clearSearchTimer();
  });

  defineExpose({
    openSearch,
    closeSearch,
    navigateDir,
    goParentDir,
    selectRoot,
    toggleChangesMode,
    refreshCurrent,
  });
</script>

<style scoped>
  .mwb-root {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    height: 100%;
    background: hsl(var(--card));
    color: hsl(var(--foreground));
  }

  .mwb-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-shrink: 0;
    height: 48px;
    padding: 0 10px 0 12px;
    border-bottom: 1px solid hsl(var(--border));
    background: hsl(var(--card));
  }

  .mwb-root-trigger,
  .mwb-root-static {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    flex: 1 1 auto;
    min-width: 0;
    min-height: 36px;
    padding: 4px 8px;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: hsl(var(--foreground));
    text-align: left;
  }

  .mwb-root-trigger:hover,
  .mwb-root-trigger[aria-expanded="true"] {
    background: hsl(var(--muted));
  }

  .mwb-root-trigger:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -2px;
  }

  .mwb-root-icon {
    flex-shrink: 0;
    color: hsl(var(--primary));
  }

  .mwb-root-copy {
    display: inline-flex;
    align-items: baseline;
    gap: 6px;
    min-width: 0;
    overflow: hidden;
  }

  .mwb-root-label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-body);
    line-height: 1.25;
    font-weight: 600;
  }

  .mwb-root-branch {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: 1.2;
    font-weight: 400;
  }

  .mwb-root-chevron {
    flex-shrink: 0;
    color: hsl(var(--muted-foreground));
  }

  .mwb-toolbar-actions {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .mwb-icon-btn {
    width: 32px;
    height: 32px;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: transparent;
    color: hsl(var(--muted-foreground));
    transition:
      background-color 120ms ease,
      color 120ms ease,
      border-color 120ms ease;
  }

  .mwb-icon-btn:hover:not(:disabled) {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .mwb-icon-btn.is-active {
    border-color: hsl(var(--primary) / 0.3);
    background: hsl(var(--primary) / 0.14);
    color: hsl(var(--primary));
  }

  .mwb-search-bar {
    flex-shrink: 0;
    padding: 8px 12px;
    border-bottom: 1px solid hsl(var(--border));
    background: hsl(var(--background) / 0.55);
  }

  .mwb-search-field {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 38px;
    padding: 0 6px 0 10px;
    border: 1px solid hsl(var(--primary) / 0.5);
    border-radius: var(--radius-sm);
    background: hsl(var(--card));
  }

  .mwb-search-icon {
    flex-shrink: 0;
    color: hsl(var(--muted-foreground));
  }

  .mwb-search-input {
    flex: 1 1 auto;
    min-width: 0;
    border: 0;
    background: transparent;
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: 1.3;
    outline: none;
  }

  .mwb-search-input::placeholder {
    color: hsl(var(--muted-foreground));
  }

  .mwb-search-input::-webkit-search-cancel-button {
    appearance: none;
  }

  .mwb-search-close {
    display: grid;
    place-items: center;
    flex-shrink: 0;
    width: 28px;
    height: 28px;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--muted-foreground));
  }

  .mwb-search-close:hover {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .mwb-breadcrumb {
    display: flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
    min-height: 36px;
    padding: 0 12px;
    border-bottom: 1px solid hsl(var(--border) / 0.7);
    background: hsl(var(--muted) / 0.3);
  }

  .mwb-breadcrumb-back {
    display: grid;
    place-items: center;
    flex-shrink: 0;
    width: 26px;
    height: 26px;
    margin-left: -4px;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--foreground));
  }

  .mwb-breadcrumb-back:hover {
    background: hsl(var(--muted));
  }

  .mwb-breadcrumb-trail {
    display: flex;
    align-items: center;
    gap: 2px;
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: none;
    white-space: nowrap;
  }

  .mwb-breadcrumb-trail::-webkit-scrollbar {
    display: none;
  }

  .mwb-breadcrumb-sep {
    flex-shrink: 0;
    color: hsl(var(--muted-foreground));
  }

  .mwb-breadcrumb-seg {
    flex-shrink: 0;
    padding: 3px 5px;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: 1.25;
  }

  .mwb-breadcrumb-seg.is-current {
    color: hsl(var(--foreground));
    font-weight: 600;
  }

  .mwb-scroll {
    flex: 1 1 0;
    min-width: 0;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    -webkit-overflow-scrolling: touch;
    padding-bottom: max(16px, env(safe-area-inset-bottom));
  }

  .mwb-pull-indicator {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    overflow: hidden;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    user-select: none;
  }

  .mwb-pull-icon {
    transition: transform 150ms ease;
  }

  .mwb-pull-icon.is-ready {
    transform: rotate(180deg);
  }

  .mwb-row-list {
    display: flex;
    flex-direction: column;
    margin: 0;
    padding: 4px 0;
    list-style: none;
  }

  .mwb-row {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    min-height: 46px;
    padding: 8px 14px;
    border: 0;
    border-bottom: 1px solid hsl(var(--border) / 0.45);
    background: transparent;
    color: hsl(var(--foreground));
    text-align: left;
  }

  .mwb-row:active {
    background: hsl(var(--muted) / 0.7);
  }

  .mwb-row.is-ignored {
    color: hsl(var(--muted-foreground));
  }

  .mwb-row-icon {
    flex-shrink: 0;
    color: hsl(var(--muted-foreground));
  }

  .mwb-row-icon.is-folder {
    color: hsl(var(--primary));
  }

  .mwb-row-copy {
    display: flex;
    flex-direction: column;
    flex: 1 1 auto;
    min-width: 0;
    gap: 1px;
  }

  .mwb-row-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-body);
    line-height: 1.35;
    font-weight: 500;
  }

  .mwb-row-sub {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: 1.3;
  }

  .mwb-row-branch {
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }

  .mwb-row-arrow {
    flex-shrink: 0;
    color: hsl(var(--muted-foreground));
  }

  .mwb-file-meta {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }

  .mwb-file-size {
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    font-variant-numeric: tabular-nums;
  }

  .mwb-status-badge {
    flex-shrink: 0;
    min-width: 16px;
    text-align: center;
    font-size: var(--font-size-micro);
    line-height: 1.2;
    font-weight: 700;
  }

  .mwb-status-badge[data-tone="modified"] {
    color: hsl(var(--warning));
  }

  .mwb-status-badge[data-tone="added"],
  .mwb-status-badge[data-tone="untracked"] {
    color: hsl(var(--success));
  }

  .mwb-status-badge[data-tone="deleted"] {
    color: hsl(var(--destructive));
  }

  .mwb-status-badge[data-tone="renamed"] {
    color: hsl(var(--primary));
  }

  .mwb-root-pill,
  .mwb-kind-badge {
    flex-shrink: 0;
    padding: 1px 6px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--muted) / 0.7);
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: 1.4;
    font-weight: 500;
  }

  .mwb-kind-badge[data-kind="worktree"] {
    border-color: hsl(var(--primary) / 0.25);
    background: hsl(var(--primary) / 0.08);
    color: hsl(var(--primary));
  }

  .mwb-search-meta {
    padding: 8px 14px 4px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    font-weight: 500;
  }

  .mwb-change-groups {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin: 0;
    padding: 8px 0 12px;
    list-style: none;
  }

  .mwb-change-group {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .mwb-change-group-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 14px;
    background: hsl(var(--muted) / 0.35);
    border-top: 1px solid hsl(var(--border) / 0.55);
    border-bottom: 1px solid hsl(var(--border) / 0.55);
  }

  .mwb-change-group-title {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    overflow: hidden;
  }

  .mwb-change-group-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-caption);
    font-weight: 600;
  }

  .mwb-change-group-branch {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
  }

  .mwb-change-group-meta {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }

  .mwb-stats {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
    font-size: var(--font-size-micro);
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }

  .mwb-stat-add {
    color: hsl(var(--success));
  }

  .mwb-stat-del {
    color: hsl(var(--destructive));
  }

  .mwb-state {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 36px 20px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    text-align: center;
  }

  .mwb-state.is-error {
    color: hsl(var(--destructive));
  }

  .mwb-retry-btn {
    padding: 6px 14px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
  }

  .mwb-empty-card {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    margin: 14px;
    padding: 14px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--muted) / 0.35);
  }

  .mwb-empty-icon.is-success {
    flex-shrink: 0;
    color: hsl(var(--success));
    margin-top: 1px;
  }

  .mwb-empty-copy {
    min-width: 0;
  }

  .mwb-empty-title {
    margin: 0;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    font-weight: 600;
  }

  .mwb-empty-hint {
    margin: 3px 0 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: 1.45;
  }

  .mwb-non-git-card {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    margin: 10px 14px;
    padding: 14px 12px;
    border: 1px dashed hsl(var(--border));
    border-radius: var(--radius-sm);
    color: hsl(var(--muted-foreground));
    text-align: center;
  }

  .mwb-group-clean {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 10px 14px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
  }

  .mwb-truncated-hint {
    padding: 8px 14px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
  }

  .mwb-sheet-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding-bottom: 4px;
  }

  .mwb-sheet-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    width: 100%;
    min-height: 52px;
    padding: 10px 12px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--background) / 0.45);
    color: hsl(var(--foreground));
    text-align: left;
  }

  .mwb-sheet-item.is-selected {
    border-color: hsl(var(--primary) / 0.45);
    background: var(--selection-background);
  }

  .mwb-sheet-item-copy {
    display: flex;
    flex-direction: column;
    gap: 3px;
    flex: 1 1 auto;
    min-width: 0;
  }

  .mwb-sheet-item-head {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .mwb-sheet-item-title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-body);
    font-weight: 500;
  }

  .mwb-sheet-item.is-selected .mwb-sheet-item-title {
    color: hsl(var(--primary));
  }

  .mwb-sheet-item-sub {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
  }

  .mwb-sheet-branch {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .mwb-sheet-changes {
    flex-shrink: 0;
    font-variant-numeric: tabular-nums;
  }

  .mwb-sheet-check {
    flex-shrink: 0;
    color: hsl(var(--primary));
  }

  .mwb-spin {
    animation: mwb-spin 800ms linear infinite;
  }

  @keyframes mwb-spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
