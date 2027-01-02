<template>
  <div
    class="ws-gg-cf"
    :class="{ 'is-mobile': mobile, 'is-inline': isInlineVariant }"
    data-testid="ws-gg-changed-files"
  >
    <div v-if="!isInlineVariant" class="ws-gg-cf-header">
      <span class="ws-gg-cf-count">
        {{ t("workspace.gitGraph.filesChanged", { count: displayedTotalCount }) }}
      </span>

      <span v-if="effectiveStats" class="ws-gg-cf-stats">
        <span v-if="effectiveStats.insertions > 0" class="ws-gg-stat-add">
          +{{ effectiveStats.insertions }}
        </span>
        <span v-if="effectiveStats.deletions > 0" class="ws-gg-stat-del">
          -{{ effectiveStats.deletions }}
        </span>
      </span>

      <div class="ws-gg-cf-controls">
        <button
          v-if="activeViewMode === 'tree' && treeResult.dirCount > 0"
          type="button"
          class="ws-gg-cf-icon-btn"
          :title="
            allDirsExpanded
              ? t('workspace.gitGraph.filesCollapseAll')
              : t('workspace.gitGraph.filesExpandAll')
          "
          :aria-label="
            allDirsExpanded
              ? t('workspace.gitGraph.filesCollapseAll')
              : t('workspace.gitGraph.filesExpandAll')
          "
          data-testid="ws-gg-files-expand-toggle"
          @click="toggleExpandAllDirs"
        >
          <ChevronsDownUp v-if="allDirsExpanded" :size="12" aria-hidden="true" />
          <ChevronsUpDown v-else :size="12" aria-hidden="true" />
        </button>

        <button
          type="button"
          class="ws-gg-cf-icon-btn"
          :class="{ 'is-active': activeViewMode === 'tree' }"
          :title="
            activeViewMode === 'tree'
              ? t('workspace.gitGraph.filesViewList')
              : t('workspace.gitGraph.filesViewTree')
          "
          :aria-label="
            activeViewMode === 'tree'
              ? t('workspace.gitGraph.filesViewList')
              : t('workspace.gitGraph.filesViewTree')
          "
          :aria-pressed="activeViewMode === 'tree'"
          data-testid="ws-gg-files-view-toggle"
          @click="toggleViewMode"
        >
          <FolderTree v-if="activeViewMode === 'tree'" :size="12" aria-hidden="true" />
          <List v-else :size="12" aria-hidden="true" />
        </button>
      </div>
    </div>

    <div v-if="shouldShowFilterRow" class="ws-gg-cf-filter-row">
      <Search class="ws-gg-cf-filter-icon" :size="11" aria-hidden="true" />
      <input
        v-model="filterQuery"
        type="text"
        class="ws-gg-cf-filter-input"
        :placeholder="t('workspace.gitGraph.filesFilterPlaceholder')"
        :aria-label="t('workspace.gitGraph.filesFilterPlaceholder')"
        data-testid="ws-gg-files-filter"
      />
      <button
        v-if="filterQuery"
        type="button"
        class="ws-gg-cf-filter-clear"
        :aria-label="t('workspace.gitGraph.clearSearch')"
        @click="filterQuery = ''"
      >
        <X :size="11" aria-hidden="true" />
      </button>
    </div>

    <div v-if="truncated" class="ws-gg-cf-truncated" data-testid="ws-gg-detail-truncated">
      <AlertCircle :size="12" aria-hidden="true" />
      <span>
        {{
          t("workspace.gitGraph.filesTruncated", {
            shown: files.length,
            total: displayedTotalCount,
          })
        }}
      </span>
    </div>

    <p v-if="files.length === 0" class="ws-gg-cf-empty" data-testid="ws-gg-files-empty">
      {{ emptyText || t("workspace.gitGraph.noChangedFiles") }}
    </p>

    <p
      v-else-if="treeResult.matchedCount === 0"
      class="ws-gg-cf-empty"
      data-testid="ws-gg-files-filter-empty"
    >
      {{ t("workspace.gitGraph.filesFilterEmpty", { query: filterQuery.trim() }) }}
    </p>

    <ul v-else-if="activeViewMode === 'tree'" class="ws-gg-cf-list" role="tree">
      <li v-for="item in flatTreeItems" :key="item.key">
        <button
          v-if="item.kind === 'dir'"
          type="button"
          class="ws-gg-cf-dir-row"
          :style="{ paddingLeft: `${item.depth * 14 + (isInlineVariant ? 8 : 10)}px` }"
          role="treeitem"
          :aria-expanded="item.expanded"
          :title="item.path"
          :data-dir-path="item.path"
          data-testid="ws-gg-file-tree-dir"
          @click="toggleDir(item.path)"
        >
          <ChevronRight
            v-if="!isInlineVariant"
            class="ws-gg-cf-chevron"
            :class="{ 'is-open': item.expanded }"
            :size="12"
            aria-hidden="true"
          />
          <FolderOpen
            v-if="item.expanded"
            class="ws-gg-cf-dir-icon"
            :size="13"
            aria-hidden="true"
          />
          <Folder v-else class="ws-gg-cf-dir-icon" :size="13" aria-hidden="true" />
          <span class="ws-gg-cf-dir-name">
            {{ isInlineVariant ? formatInlineDirName(item.name) : item.name }}
          </span>
          <span v-if="!isInlineVariant" class="ws-gg-cf-dir-count">{{ item.fileCount }}</span>
        </button>

        <button
          v-else
          type="button"
          class="ws-gg-cf-file-row"
          :style="{ paddingLeft: `${item.depth * 14 + (isInlineVariant ? 10 : 12)}px` }"
          role="treeitem"
          :title="formatFileTitle(item.file)"
          :data-file-path="item.file.path"
          data-testid="ws-gg-detail-file"
          @click="emit('select-file', item.file)"
          @contextmenu="onFileContextMenu($event, item.file)"
          @keydown="onFileKeydown($event, item.file)"
        >
          <template v-if="isInlineVariant">
            <FileText class="ws-gg-inline-file-icon" :size="13" aria-hidden="true" />
            <span class="ws-gg-inline-file-copy">
              <span class="ws-gg-inline-file-name" :class="inlineFileStatusClass(item.file)">
                {{ item.file.oldPath ? formatRenameLabel(item.file) : item.name }}
              </span>
              <span v-if="hasInlineLineStats(item.file)" class="ws-gg-inline-file-stats">
                (<span class="ws-gg-stat-add">+{{ item.file.insertions ?? 0 }}</span>
                <span class="ws-gg-inline-stats-sep">|</span>
                <span class="ws-gg-stat-del">-{{ item.file.deletions ?? 0 }}</span
                >)
              </span>
              <span v-else-if="item.file.isBinary" class="ws-gg-inline-file-stats">
                ({{ t("workspace.gitGraph.binaryFile") }})
              </span>
            </span>
            <span v-if="isConflictedFile(item.file)" class="ws-gg-file-stage-pill is-conflict">
              {{ t("workspace.changes.conflictBadge") }}
            </span>
            <span v-else-if="isStagedFile(item.file)" class="ws-gg-file-stage-pill is-staged">
              {{ t("workspace.changes.sectionStaged") }}
            </span>
          </template>

          <template v-else>
            <span class="ws-gg-file-status" :class="`is-${statusTone(item.file.status)}`">
              {{ formatStatusLetter(item.file.status) }}
            </span>

            <span class="ws-gg-file-path-wrap">
              <span class="ws-gg-file-name">
                {{ item.file.oldPath ? formatRenameLabel(item.file) : item.name }}
              </span>
            </span>

            <span v-if="isConflictedFile(item.file)" class="ws-gg-file-stage-pill is-conflict">
              {{ t("workspace.changes.conflictBadge") }}
            </span>
            <span v-else-if="isStagedFile(item.file)" class="ws-gg-file-stage-pill is-staged">
              {{ t("workspace.changes.sectionStaged") }}
            </span>

            <span class="ws-gg-file-stats">
              <span v-if="item.file.isBinary" class="ws-gg-file-binary">
                {{ t("workspace.gitGraph.binaryFile") }}
              </span>
              <template v-else>
                <span
                  v-if="item.file.insertions !== null && item.file.insertions > 0"
                  class="ws-gg-stat-add"
                >
                  +{{ item.file.insertions }}
                </span>
                <span
                  v-if="item.file.deletions !== null && item.file.deletions > 0"
                  class="ws-gg-stat-del"
                >
                  -{{ item.file.deletions }}
                </span>
              </template>
            </span>
          </template>
        </button>
      </li>
    </ul>

    <ul v-else class="ws-gg-cf-list">
      <li v-for="file in treeResult.filteredFiles" :key="`${file.oldPath ?? ''}\0${file.path}`">
        <button
          type="button"
          class="ws-gg-cf-file-row"
          :title="formatFileTitle(file)"
          :data-file-path="file.path"
          data-testid="ws-gg-detail-file"
          @click="emit('select-file', file)"
          @contextmenu="onFileContextMenu($event, file)"
          @keydown="onFileKeydown($event, file)"
        >
          <template v-if="isInlineVariant">
            <FileText class="ws-gg-inline-file-icon" :size="13" aria-hidden="true" />
            <span class="ws-gg-inline-file-copy">
              <span class="ws-gg-inline-file-name" :class="inlineFileStatusClass(file)">
                {{ file.oldPath ? formatRenameLabel(file) : fileBaseName(file.path) }}
              </span>
              <span v-if="!file.oldPath && fileParentDir(file.path)" class="ws-gg-file-dir">
                {{ fileParentDir(file.path) }}
              </span>
              <span v-if="hasInlineLineStats(file)" class="ws-gg-inline-file-stats">
                (<span class="ws-gg-stat-add">+{{ file.insertions ?? 0 }}</span>
                <span class="ws-gg-inline-stats-sep">|</span>
                <span class="ws-gg-stat-del">-{{ file.deletions ?? 0 }}</span
                >)
              </span>
              <span v-else-if="file.isBinary" class="ws-gg-inline-file-stats">
                ({{ t("workspace.gitGraph.binaryFile") }})
              </span>
            </span>
            <span v-if="isConflictedFile(file)" class="ws-gg-file-stage-pill is-conflict">
              {{ t("workspace.changes.conflictBadge") }}
            </span>
            <span v-else-if="isStagedFile(file)" class="ws-gg-file-stage-pill is-staged">
              {{ t("workspace.changes.sectionStaged") }}
            </span>
          </template>

          <template v-else>
            <span class="ws-gg-file-status" :class="`is-${statusTone(file.status)}`">
              {{ formatStatusLetter(file.status) }}
            </span>

            <span class="ws-gg-file-path-wrap">
              <template v-if="file.oldPath">
                <span class="ws-gg-file-name">{{ formatRenameLabel(file) }}</span>
              </template>
              <template v-else>
                <span class="ws-gg-file-name">{{ fileBaseName(file.path) }}</span>
                <span v-if="fileParentDir(file.path)" class="ws-gg-file-dir">
                  {{ fileParentDir(file.path) }}
                </span>
              </template>
            </span>

            <span v-if="isConflictedFile(file)" class="ws-gg-file-stage-pill is-conflict">
              {{ t("workspace.changes.conflictBadge") }}
            </span>
            <span v-else-if="isStagedFile(file)" class="ws-gg-file-stage-pill is-staged">
              {{ t("workspace.changes.sectionStaged") }}
            </span>

            <span class="ws-gg-file-stats">
              <span v-if="file.isBinary" class="ws-gg-file-binary">
                {{ t("workspace.gitGraph.binaryFile") }}
              </span>
              <template v-else>
                <span v-if="file.insertions !== null && file.insertions > 0" class="ws-gg-stat-add">
                  +{{ file.insertions }}
                </span>
                <span v-if="file.deletions !== null && file.deletions > 0" class="ws-gg-stat-del">
                  -{{ file.deletions }}
                </span>
              </template>
            </span>
          </template>
        </button>
      </li>
    </ul>
  </div>
</template>

<script setup lang="ts">
  import {
    AlertCircle,
    ChevronRight,
    ChevronsDownUp,
    ChevronsUpDown,
    FileText,
    Folder,
    FolderOpen,
    FolderTree,
    List,
    Search,
    X,
  } from "@lucide/vue";
  import { computed, ref, watch } from "vue";

  import {
    openContextMenuFromEvent,
    openContextMenuFromKeyboard,
    type ContextMenuItem,
  } from "@/services/contextMenu";
  import {
    buildGitChangedFileTree,
    flattenGitChangedFileTree,
    type GitChangedFileLike,
  } from "./gitFileTree";
  import { copyWorkspaceText, isDeletedChangeStatus } from "./workspaceContextMenu";
  import { useWorkspaceText } from "./workspaceI18n";
  import {
    fileBaseName,
    fileParentDir,
    formatStatusLetter,
    normalizeRelativePath,
    statusTone,
  } from "./workspacePaths";

  const FILES_VIEW_MODE_STORAGE_KEY = "conflua.gitGraph.filesViewMode";

  function readStoredViewMode(fallback: "tree" | "list"): "tree" | "list" {
    if (typeof window === "undefined") {
      return fallback;
    }
    try {
      const raw = window.localStorage?.getItem(FILES_VIEW_MODE_STORAGE_KEY);
      if (raw === "tree" || raw === "list") {
        return raw;
      }
    } catch {
      // Ignore storage failures in restricted contexts.
    }
    return fallback;
  }

  function writeStoredViewMode(mode: "tree" | "list"): void {
    if (typeof window === "undefined") {
      return;
    }
    try {
      window.localStorage?.setItem(FILES_VIEW_MODE_STORAGE_KEY, mode);
    } catch {
      // Ignore storage failures in restricted contexts.
    }
  }

  const props = withDefaults(
    defineProps<{
      files: readonly GitChangedFileLike[];
      totalFiles?: number;
      truncated?: boolean;
      stats?: { insertions: number; deletions: number } | null;
      emptyText?: string;
      mode?: "commit" | "compare" | "uncommitted" | "stash";
      variant?: "panel" | "inline";
      viewMode?: "tree" | "list";
      showFilter?: boolean;
      showContextMenu?: boolean;
      canViewSnapshot?: boolean;
      canViewFileHistory?: boolean;
      defaultViewMode?: "tree" | "list";
      mobile?: boolean;
    }>(),
    {
      totalFiles: undefined,
      truncated: false,
      stats: null,
      emptyText: "",
      mode: "commit",
      variant: "panel",
      viewMode: undefined,
      showFilter: undefined,
      showContextMenu: true,
      canViewSnapshot: true,
      canViewFileHistory: true,
      defaultViewMode: "tree",
      mobile: false,
    },
  );

  const emit = defineEmits<{
    (e: "select-file", file: GitChangedFileLike): void;
    (e: "view-snapshot", file: GitChangedFileLike): void;
    (e: "view-working-file", file: GitChangedFileLike): void;
    (e: "view-file-history", file: GitChangedFileLike): void;
    (e: "update:view-mode", mode: "tree" | "list"): void;
  }>();

  const t = useWorkspaceText();
  const internalViewMode = ref<"tree" | "list">(readStoredViewMode(props.defaultViewMode));
  const filterQuery = ref("");
  const expandedDirPaths = ref<Set<string>>(new Set());

  const isInlineVariant = computed(() => props.variant === "inline");

  const activeViewMode = computed<"tree" | "list">(() => props.viewMode ?? internalViewMode.value);

  const shouldShowFilterRow = computed(() => {
    if (props.files.length === 0) {
      return false;
    }
    if (props.showFilter !== undefined) {
      return props.showFilter || filterQuery.value.trim().length > 0;
    }
    return !isInlineVariant.value || filterQuery.value.trim().length > 0;
  });

  const treeResult = computed(() => buildGitChangedFileTree(props.files, filterQuery.value));

  const displayedTotalCount = computed(() => props.totalFiles ?? props.files.length);

  const effectiveStats = computed(() => {
    if (filterQuery.value.trim()) {
      return treeResult.value.stats;
    }
    if (props.stats) {
      return props.stats;
    }
    return treeResult.value.stats;
  });

  const flatTreeItems = computed(() =>
    flattenGitChangedFileTree(treeResult.value.nodes, expandedDirPaths.value),
  );

  const allDirsExpanded = computed(() => {
    const dirs = treeResult.value.defaultExpandedPaths;
    if (dirs.length === 0) {
      return false;
    }
    return dirs.every((dir) => expandedDirPaths.value.has(dir));
  });

  watch(
    () => [props.files, filterQuery.value] as const,
    () => {
      expandedDirPaths.value = new Set(treeResult.value.defaultExpandedPaths);
    },
    { immediate: true },
  );

  function setViewMode(next: "tree" | "list"): void {
    internalViewMode.value = next;
    writeStoredViewMode(next);
    emit("update:view-mode", next);
  }

  function toggleViewMode(): void {
    const next = activeViewMode.value === "tree" ? "list" : "tree";
    setViewMode(next);
  }

  function formatInlineDirName(name: string): string {
    return name.replace(/\//g, " / ");
  }

  function hasInlineLineStats(file: GitChangedFileLike): boolean {
    if (file.isBinary) {
      return false;
    }
    return file.insertions !== null || file.deletions !== null;
  }

  function inlineFileStatusClass(file: GitChangedFileLike): string {
    if (isConflictedFile(file)) {
      return "is-conflicted";
    }
    const letter = formatStatusLetter(file.status);
    if (letter === "A" || letter === "U" || file.status === "?") {
      return "is-added";
    }
    if (letter === "D") {
      return "is-deleted";
    }
    if (letter === "R" || letter === "C") {
      return "is-renamed";
    }
    return "is-modified";
  }

  function toggleDir(dirPath: string): void {
    const next = new Set(expandedDirPaths.value);
    if (next.has(dirPath)) {
      next.delete(dirPath);
    } else {
      next.add(dirPath);
    }
    expandedDirPaths.value = next;
  }

  function toggleExpandAllDirs(): void {
    if (allDirsExpanded.value) {
      expandedDirPaths.value = new Set();
    } else {
      expandedDirPaths.value = new Set(treeResult.value.defaultExpandedPaths);
    }
  }

  function formatRenameLabel(file: GitChangedFileLike): string {
    return t("workspace.gitGraph.commitDiffRenameLabel", {
      oldPath: file.oldPath ?? "",
      path: file.path,
    });
  }

  function formatFileTitle(file: GitChangedFileLike): string {
    if (file.oldPath) {
      return formatRenameLabel(file);
    }
    return file.path;
  }

  function isConflictedFile(file: GitChangedFileLike): boolean {
    return "conflicted" in file && (file as { conflicted?: boolean }).conflicted === true;
  }

  function isStagedFile(file: GitChangedFileLike): boolean {
    return (
      props.mode === "uncommitted" &&
      "staged" in file &&
      (file as { staged?: boolean }).staged === true
    );
  }

  function buildFileMenuItems(file: GitChangedFileLike): ContextMenuItem[] {
    const isDeleted = isDeletedChangeStatus(file.status);
    const normalized = normalizeRelativePath(file.path);
    const items: ContextMenuItem[] = [
      {
        id: "gg-file-open-diff",
        label: t("workspace.gitGraph.fileMenuOpenDiff"),
        icon: "file-diff",
        onSelect: () => emit("select-file", file),
      },
    ];

    if (props.mode === "commit" && props.canViewSnapshot) {
      items.push({
        id: "gg-file-view-snapshot",
        label: t("workspace.gitGraph.fileMenuViewSnapshot"),
        icon: "file-text",
        disabled: isDeleted,
        onSelect: () => {
          if (!isDeleted) {
            emit("view-snapshot", file);
          }
        },
      });
    }

    items.push({
      id: "gg-file-view-working",
      label: t("workspace.gitGraph.fileMenuViewWorkingFile"),
      icon: "book-open",
      disabled: isDeleted,
      onSelect: () => {
        if (!isDeleted) {
          emit("view-working-file", file);
        }
      },
    });

    if (props.canViewFileHistory) {
      items.push({
        id: "gg-file-view-history",
        label: t("workspace.gitGraph.fileMenuViewFileHistory"),
        icon: "clock-arrow-down",
        onSelect: () => emit("view-file-history", file),
      });
    }

    items.push(
      { kind: "separator" },
      {
        id: "gg-file-copy-path",
        label: t("workspace.gitGraph.fileMenuCopyPath"),
        icon: "copy",
        onSelect: () => copyWorkspaceText(normalized),
      },
    );

    return items;
  }

  function onFileContextMenu(event: MouseEvent, file: GitChangedFileLike): void {
    if (!props.showContextMenu) {
      return;
    }
    openContextMenuFromEvent(event, {
      ariaLabel: fileBaseName(file.path),
      items: buildFileMenuItems(file),
    });
  }

  function onFileKeydown(event: KeyboardEvent, file: GitChangedFileLike): void {
    if (!props.showContextMenu) {
      return;
    }
    openContextMenuFromKeyboard(event, {
      ariaLabel: fileBaseName(file.path),
      items: buildFileMenuItems(file),
    });
  }

  defineExpose({
    viewMode: activeViewMode,
    filterQuery,
    expandedDirPaths,
    allDirsExpanded,
    treeResult,
    flatTreeItems,
    setViewMode,
    toggleViewMode,
    toggleDir,
    toggleExpandAllDirs,
    onFileContextMenu,
  });
</script>

<style scoped>
  .ws-gg-cf {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }

  .ws-gg-cf-header {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
    padding: 5px 10px;
    border-bottom: 1px solid hsl(var(--border) / 0.7);
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .ws-gg-cf-count {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ws-gg-cf-stats {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-variant-numeric: tabular-nums;
  }

  .ws-gg-cf-controls {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    margin-left: auto;
    flex-shrink: 0;
  }

  .ws-gg-cf-icon-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    border: 1px solid transparent;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--muted-foreground));
  }

  .ws-gg-cf-icon-btn:hover {
    border-color: hsl(var(--border));
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .ws-gg-cf-icon-btn.is-active {
    border-color: hsl(var(--primary) / 0.3);
    background: hsl(var(--primary) / 0.1);
    color: hsl(var(--primary));
  }

  .ws-gg-cf-filter-row {
    position: relative;
    display: flex;
    align-items: center;
    flex-shrink: 0;
    padding: 5px 10px;
    border-bottom: 1px solid hsl(var(--border) / 0.6);
    background: hsl(var(--background) / 0.35);
  }

  .ws-gg-cf-filter-icon {
    position: absolute;
    left: 16px;
    color: hsl(var(--muted-foreground));
    pointer-events: none;
  }

  .ws-gg-cf-filter-input {
    width: 100%;
    height: 22px;
    padding: 0 22px 0 22px;
    border: 1px solid hsl(var(--input));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
  }

  .ws-gg-cf-filter-input::placeholder {
    color: hsl(var(--muted-foreground));
  }

  .ws-gg-cf-filter-clear {
    position: absolute;
    right: 13px;
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--muted-foreground));
  }

  .ws-gg-cf-filter-clear:hover {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .ws-gg-cf-truncated {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
    padding: 4px 10px;
    border-bottom: 1px solid hsl(var(--warning) / 0.25);
    background: hsl(var(--warning) / 0.08);
    color: hsl(var(--warning));
    font-size: var(--font-size-micro);
  }

  .ws-gg-cf-empty {
    margin: 0;
    padding: 16px 12px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
  }

  .ws-gg-cf-list {
    flex: 1 1 0;
    min-height: 0;
    margin: 0;
    padding: 4px 0;
    list-style: none;
    overflow: auto;
  }

  .ws-gg-cf-dir-row,
  .ws-gg-cf-file-row {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    padding: 4px 10px;
    border: 0;
    background: transparent;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: 1.4;
    text-align: left;
  }

  .ws-gg-cf-dir-row:hover,
  .ws-gg-cf-file-row:hover {
    background: hsl(var(--foreground) / 0.05);
  }

  .ws-gg-cf-dir-row:focus-visible,
  .ws-gg-cf-file-row:focus-visible,
  .ws-gg-cf-icon-btn:focus-visible,
  .ws-gg-cf-filter-input:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -1px;
  }

  .ws-gg-cf-chevron {
    flex-shrink: 0;
    color: hsl(var(--muted-foreground));
    transition: transform 120ms ease;
  }

  .ws-gg-cf-chevron.is-open {
    transform: rotate(90deg);
  }

  .ws-gg-cf-dir-icon {
    flex-shrink: 0;
    color: hsl(var(--muted-foreground));
  }

  .ws-gg-cf-dir-name {
    flex: 1 1 0;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--foreground) / 0.9);
    font-weight: 500;
  }

  .ws-gg-cf-dir-count {
    flex-shrink: 0;
    padding: 0 5px;
    border-radius: var(--radius-xs);
    background: hsl(var(--muted));
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    font-variant-numeric: tabular-nums;
  }

  .ws-gg-file-status {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    width: 16px;
    height: 16px;
    border-radius: 3px;
    font-size: var(--font-size-micro);
    line-height: 1;
    font-weight: 600;
  }

  .ws-gg-file-status.is-added {
    background: hsl(var(--success) / 0.14);
    color: hsl(var(--success));
  }

  .ws-gg-file-status.is-deleted {
    background: hsl(var(--destructive) / 0.14);
    color: hsl(var(--destructive));
  }

  .ws-gg-file-status.is-renamed {
    background: hsl(var(--warning) / 0.14);
    color: hsl(var(--warning));
  }

  .ws-gg-file-status.is-modified,
  .ws-gg-file-status.is-untracked {
    background: hsl(var(--primary) / 0.14);
    color: hsl(var(--primary));
  }

  .ws-gg-file-path-wrap {
    display: flex;
    align-items: baseline;
    gap: 6px;
    flex: 1 1 0;
    min-width: 0;
    overflow: hidden;
  }

  .ws-gg-file-name {
    flex-shrink: 0;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--foreground));
  }

  .ws-gg-file-dir {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
  }

  .ws-gg-file-stage-pill {
    flex-shrink: 0;
    padding: 0 5px;
    border-radius: var(--radius-xs);
    font-size: var(--font-size-micro);
    line-height: 1.4;
    font-weight: 500;
  }

  .ws-gg-file-stage-pill.is-staged {
    background: hsl(var(--success) / 0.12);
    color: hsl(var(--success));
  }

  .ws-gg-file-stage-pill.is-conflict {
    background: hsl(var(--destructive) / 0.14);
    color: hsl(var(--destructive));
  }

  .ws-gg-file-stats {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
    font-size: var(--font-size-micro);
    font-variant-numeric: tabular-nums;
  }

  .ws-gg-file-binary {
    padding: 0 5px;
    border-radius: var(--radius-xs);
    background: hsl(var(--muted));
    color: hsl(var(--muted-foreground));
  }

  .ws-gg-stat-add {
    color: hsl(var(--success));
    font-weight: 500;
  }

  .ws-gg-stat-del {
    color: hsl(var(--destructive));
    font-weight: 500;
  }

  .ws-gg-cf.is-inline .ws-gg-cf-list {
    padding: 6px 4px;
  }

  .ws-gg-cf.is-inline .ws-gg-cf-dir-row,
  .ws-gg-cf.is-inline .ws-gg-cf-file-row {
    min-height: 24px;
    padding-top: 2px;
    padding-bottom: 2px;
    padding-right: 10px;
    gap: 6px;
    border-radius: var(--radius-xs);
    line-height: 1.45;
  }

  .ws-gg-cf.is-inline .ws-gg-cf-dir-name {
    color: hsl(var(--foreground) / 0.85);
    font-weight: 400;
  }

  .ws-gg-inline-file-icon {
    flex-shrink: 0;
    color: hsl(var(--muted-foreground) / 0.85);
  }

  .ws-gg-inline-file-copy {
    display: inline-flex;
    align-items: baseline;
    gap: 6px;
    flex: 1 1 0;
    min-width: 0;
    overflow: hidden;
  }

  .ws-gg-inline-file-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--foreground));
  }

  .ws-gg-inline-file-name.is-modified {
    color: hsl(var(--warning));
  }

  .ws-gg-inline-file-name.is-added {
    color: hsl(var(--success));
  }

  .ws-gg-inline-file-name.is-deleted {
    color: hsl(var(--destructive));
    text-decoration: line-through;
  }

  .ws-gg-inline-file-name.is-renamed {
    color: hsl(var(--primary));
  }

  .ws-gg-inline-file-name.is-conflicted {
    color: hsl(var(--destructive));
    font-weight: 600;
  }

  .ws-gg-inline-file-stats {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    flex-shrink: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .ws-gg-inline-stats-sep {
    color: hsl(var(--muted-foreground) / 0.7);
  }

  .ws-gg-cf.is-mobile {
    flex: none;
    overflow: visible;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--card));
  }

  .ws-gg-cf.is-mobile .ws-gg-cf-header {
    min-height: 40px;
    padding: 6px 12px;
  }

  .ws-gg-cf.is-mobile .ws-gg-cf-icon-btn {
    width: 32px;
    height: 32px;
  }

  .ws-gg-cf.is-mobile .ws-gg-cf-filter-row {
    padding: 8px 12px;
  }

  .ws-gg-cf.is-mobile .ws-gg-cf-filter-icon {
    left: 20px;
  }

  .ws-gg-cf.is-mobile .ws-gg-cf-filter-input {
    height: 34px;
    padding: 0 32px 0 28px;
    font-size: var(--font-size-body);
  }

  .ws-gg-cf.is-mobile .ws-gg-cf-filter-clear {
    right: 16px;
    width: 24px;
    height: 24px;
  }

  .ws-gg-cf.is-mobile .ws-gg-cf-list {
    flex: none;
    overflow: visible;
    padding: 4px 0;
  }

  .ws-gg-cf.is-mobile .ws-gg-cf-dir-row,
  .ws-gg-cf.is-mobile .ws-gg-cf-file-row {
    min-height: 44px;
    padding-top: 8px;
    padding-bottom: 8px;
    padding-right: 12px;
    font-size: var(--font-size-body);
    line-height: 1.35;
  }

  .ws-gg-cf.is-mobile .ws-gg-cf-dir-row:active,
  .ws-gg-cf.is-mobile .ws-gg-cf-file-row:active {
    background: hsl(var(--muted) / 0.7);
  }
</style>
