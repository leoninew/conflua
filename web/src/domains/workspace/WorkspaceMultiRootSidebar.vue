<template>
  <aside class="ws-sidebar" :aria-label="t('workspace.sidebar.title')">
    <header v-if="showHeader" class="ws-sidebar-header">
      <div class="ws-sidebar-header-left">
        <slot name="header-left">
          <span class="ws-sidebar-title">{{ t("workspace.sidebar.title") }}</span>
        </slot>
      </div>

      <div class="ws-sidebar-header-actions">
        <button
          type="button"
          class="icon-button ws-header-icon-btn"
          :class="{ 'is-active': workspace.sidebarMode.value === 'changes' }"
          :aria-pressed="workspace.sidebarMode.value === 'changes'"
          :title="toggleChangesTitle"
          :aria-label="toggleChangesTitle"
          data-testid="ws-toggle-changes"
          @click="workspace.toggleSidebarMode()"
        >
          <FileDiff :size="15" aria-hidden="true" />
        </button>

        <button
          type="button"
          class="icon-button ws-header-icon-btn"
          :disabled="isRefreshing"
          :title="t('workspace.sidebar.refresh')"
          :aria-label="t('workspace.sidebar.refresh')"
          data-testid="ws-refresh"
          @click="workspace.refreshAll()"
        >
          <RefreshCw :class="{ 'ws-spin': isRefreshing }" :size="15" aria-hidden="true" />
        </button>
      </div>
    </header>

    <div class="ws-sidebar-body">
      <template v-if="workspace.sidebarMode.value === 'files'">
        <div class="ws-search-wrap">
          <Search class="ws-search-icon" :size="14" aria-hidden="true" />
          <input
            ref="searchInputRef"
            type="search"
            class="ws-search-input"
            :value="workspace.searchQuery.value"
            :placeholder="t('workspace.sidebar.searchPlaceholder')"
            :aria-label="t('workspace.sidebar.searchPlaceholder')"
            data-testid="ws-search-input"
            @input="onSearchInput"
            @keydown.escape="onSearchEscape"
          />
          <button
            v-if="workspace.searchQuery.value"
            type="button"
            class="ws-search-clear"
            :aria-label="t('workspace.sidebar.clearSearch')"
            @click="clearAndFocus"
          >
            <X :size="13" aria-hidden="true" />
          </button>
          <span v-else class="ws-search-shortcut" aria-hidden="true">
            <kbd>Ctrl</kbd>
            <kbd>P</kbd>
          </span>
        </div>

        <div v-if="hasSearchQuery" class="ws-search-results">
          <div v-if="workspace.searchLoading.value" class="ws-sidebar-state">
            <LoaderCircle class="ws-spin" :size="15" aria-hidden="true" />
            <span>{{ t("workspace.sidebar.searchLoading") }}</span>
          </div>
          <div v-else-if="workspace.searchError.value" class="ws-sidebar-state is-error">
            <span>{{ t("workspace.sidebar.searchError") }}</span>
            <button
              type="button"
              class="ws-retry-btn"
              @click="workspace.runSearch(workspace.searchQuery.value)"
            >
              {{ t("workspace.sidebar.retry") }}
            </button>
          </div>
          <div v-else-if="workspace.searchMatches.value.length === 0" class="ws-sidebar-state">
            <span>{{ t("workspace.sidebar.searchEmpty") }}</span>
          </div>
          <ul v-else class="ws-match-list">
            <li
              v-for="match in workspace.searchMatches.value"
              :key="`${match.rootId}:${match.path}`"
            >
              <button
                type="button"
                class="ws-match-row"
                :title="match.path"
                @click="onOpenFile({ rootId: match.rootId, path: match.path })"
                @contextmenu="onSearchMatchContextMenu($event, match)"
                @keydown="onSearchMatchContextMenuKeydown($event, match)"
              >
                <FileText class="ws-match-icon" :size="14" aria-hidden="true" />
                <span class="ws-match-copy">
                  <span class="ws-match-name">{{ match.name }}</span>
                  <span class="ws-match-dir">
                    {{ match.directory || t("workspace.sidebar.rootDirectoryLabel") }}
                  </span>
                </span>
                <span class="ws-match-root">
                  {{
                    workspace.getRootBadgeLabel(match.rootId, t("workspace.sidebar.rootMainBadge"))
                  }}
                </span>
              </button>
            </li>
            <li v-if="workspace.searchTruncated.value" class="ws-search-truncated">
              {{
                t("workspace.sidebar.searchTruncated", {
                  count: workspace.searchMatches.value.length,
                })
              }}
            </li>
          </ul>
        </div>

        <template v-else>
          <div
            v-if="workspace.rootsLoading.value && workspace.roots.value.length === 0"
            class="ws-sidebar-state"
          >
            <LoaderCircle class="ws-spin" :size="15" aria-hidden="true" />
            <span>{{ t("workspace.sidebar.rootsLoading") }}</span>
          </div>
          <div v-else-if="workspace.rootsError.value" class="ws-sidebar-state is-error">
            <span>{{ t("workspace.sidebar.rootsError") }}</span>
            <button type="button" class="ws-retry-btn" @click="workspace.loadRoots(true)">
              {{ t("workspace.sidebar.retry") }}
            </button>
          </div>
          <div v-else-if="workspace.roots.value.length === 0" class="ws-sidebar-state">
            <span>{{ t("workspace.sidebar.rootsEmpty") }}</span>
          </div>
          <WorkspaceFileTree
            v-else
            :workspace="workspace"
            :active-channel-id="activeChannelId"
            :show-external-ide-button="showExternalIdeButton"
            :can-open-local-actions="effectiveCanOpenLocalActions"
            :can-quote-to-chat="canQuoteToChat"
            :external-ide-label="externalIdeLabel"
            @open-file="onOpenFile"
            @open-diff="onOpenDiff"
            @open-external-root="emit('open-external-root', $event)"
            @open-external="emit('open-external', $event)"
            @open-explorer="emit('open-explorer', $event)"
            @open-terminal="emit('open-terminal', $event)"
            @quote-path="emit('quote-path', $event)"
          />
        </template>
      </template>

      <WorkspaceChangesList
        v-else
        :workspace="workspace"
        :show-external-ide-button="showExternalIdeButton"
        :can-open-local-actions="effectiveCanOpenLocalActions"
        :can-quote-to-chat="canQuoteToChat"
        :external-ide-label="externalIdeLabel"
        @open-diff="onOpenDiff"
        @open-external-root="emit('open-external-root', $event)"
        @open-external="emit('open-external', $event)"
        @open-explorer="emit('open-explorer', $event)"
        @open-terminal="emit('open-terminal', $event)"
        @quote-path="emit('quote-path', $event)"
      />
    </div>
  </aside>
</template>

<script setup lang="ts">
  import { FileDiff, FileText, LoaderCircle, RefreshCw, Search, X } from "@lucide/vue";
  import { computed, nextTick, ref } from "vue";

  import { openContextMenuFromEvent, openContextMenuFromKeyboard } from "@/services/contextMenu";
  import type { WorkspaceSearchMatch } from "@/services/workspaceFilesApi";
  import type {
    WorkspaceExternalOpenPayload,
    WorkspaceMultiRootStore,
  } from "./useWorkspaceMultiRoot";
  import {
    buildWorkspaceFileContextMenuItems,
    copyWorkspaceText,
    workspaceFileDisplayName,
    workspaceNormalizedPath,
    type WorkspaceLocalTargetPayload,
  } from "./workspaceContextMenu";
  import WorkspaceChangesList from "./WorkspaceChangesList.vue";
  import WorkspaceFileTree from "./WorkspaceFileTree.vue";
  import { useWorkspaceText } from "./workspaceI18n";

  const props = withDefaults(
    defineProps<{
      workspace: WorkspaceMultiRootStore;
      activeChannelId?: string | null;
      showHeader?: boolean;
      showExternalIdeButton?: boolean;
      canOpenLocalActions?: boolean;
      canQuoteToChat?: boolean;
      externalIdeLabel?: string;
    }>(),
    {
      activeChannelId: null,
      showHeader: true,
      showExternalIdeButton: false,
      canOpenLocalActions: undefined,
      canQuoteToChat: true,
      externalIdeLabel: "",
    },
  );

  const emit = defineEmits<{
    (e: "open-file", payload: { rootId: string; path: string }): void;
    (e: "open-diff", payload: { rootId: string; path: string }): void;
    (e: "open-external-root", payload: { rootId: string; channelId: string | null }): void;
    (e: "open-external", payload: WorkspaceExternalOpenPayload): void;
    (e: "open-explorer", payload: WorkspaceLocalTargetPayload): void;
    (e: "open-terminal", payload: WorkspaceLocalTargetPayload): void;
    (e: "quote-path", path: string): void;
  }>();

  const effectiveCanOpenLocalActions = computed(
    () => props.canOpenLocalActions ?? props.showExternalIdeButton,
  );

  const t = useWorkspaceText();
  const searchInputRef = ref<HTMLInputElement | null>(null);

  const hasSearchQuery = computed(() => props.workspace.searchQuery.value.trim().length > 0);
  const isRefreshing = computed(
    () => props.workspace.rootsLoading.value || props.workspace.changesLoading.value,
  );
  const toggleChangesTitle = computed(() =>
    props.workspace.sidebarMode.value === "changes"
      ? t("workspace.sidebar.toggleFiles")
      : t("workspace.sidebar.toggleChanges"),
  );

  function onSearchInput(event: Event): void {
    const target = event.target as HTMLInputElement;
    props.workspace.setSearchQuery(target.value);
  }

  function onSearchEscape(): void {
    if (props.workspace.searchQuery.value) {
      props.workspace.clearSearch();
    }
  }

  function clearAndFocus(): void {
    props.workspace.clearSearch();
    searchInputRef.value?.focus();
  }

  function onOpenFile(payload: {
    rootId: string;
    path: string;
    viewKind?: "preview" | "source";
  }): void {
    props.workspace.openFile(
      payload.rootId,
      payload.path,
      payload.viewKind ? { viewKind: payload.viewKind } : undefined,
    );
    emit("open-file", { rootId: payload.rootId, path: payload.path });
  }

  function onOpenDiff(payload: { rootId: string; path: string }): void {
    props.workspace.openDiff(payload.rootId, payload.path);
    emit("open-diff", payload);
  }

  function buildSearchMatchMenuOptions(match: WorkspaceSearchMatch) {
    const normalized = workspaceNormalizedPath(match.path);
    const root = props.workspace.rootById.value.get(match.rootId);
    const channelId = root?.channelId ?? null;
    const isGitRepo = Boolean(root?.isGitRepo);
    const changeStatus = props.workspace.getFileStatus(match.rootId, normalized);
    return {
      ariaLabel: workspaceFileDisplayName(normalized),
      items: buildWorkspaceFileContextMenuItems({
        path: normalized,
        changeStatus,
        canQuoteToChat: props.canQuoteToChat,
        canOpenLocalActions: effectiveCanOpenLocalActions.value,
        externalIdeLabel: props.externalIdeLabel,
        translate: t,
        onOpen: () => onOpenFile({ rootId: match.rootId, path: match.path }),
        onOpenPreview: () =>
          onOpenFile({ rootId: match.rootId, path: match.path, viewKind: "preview" }),
        onOpenSource: () =>
          onOpenFile({ rootId: match.rootId, path: match.path, viewKind: "source" }),
        onOpenDiff: () => onOpenDiff({ rootId: match.rootId, path: match.path }),
        onViewFileHistory: isGitRepo
          ? () => props.workspace.openGitGraphForPath(match.rootId, normalized)
          : undefined,
        onCopyRelativePath: () => copyWorkspaceText(normalized),
        onCopyFileName: () => copyWorkspaceText(workspaceFileDisplayName(normalized)),
        onQuotePath: () => emit("quote-path", normalized),
        onOpenExternalIde: () =>
          emit("open-external", { rootId: match.rootId, channelId, path: normalized }),
        onRevealInExplorer: () =>
          emit("open-explorer", { rootId: match.rootId, channelId, relativePath: normalized }),
      }),
    };
  }

  function onSearchMatchContextMenu(event: MouseEvent, match: WorkspaceSearchMatch): void {
    openContextMenuFromEvent(event, buildSearchMatchMenuOptions(match));
  }

  function onSearchMatchContextMenuKeydown(
    event: KeyboardEvent,
    match: WorkspaceSearchMatch,
  ): void {
    openContextMenuFromKeyboard(event, buildSearchMatchMenuOptions(match));
  }

  async function focusSearch(): Promise<void> {
    if (props.workspace.sidebarMode.value !== "files") {
      props.workspace.setSidebarMode("files");
      await nextTick();
    }
    searchInputRef.value?.focus();
    searchInputRef.value?.select();
  }

  defineExpose({ focusSearch });
</script>

<style scoped>
  .ws-sidebar {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    height: 100%;
    background: hsl(var(--card));
    color: hsl(var(--foreground));
  }

  .ws-sidebar-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-shrink: 0;
    height: 50px;
    padding: 0 10px 0 14px;
    border-bottom: 1px solid hsl(var(--border));
  }

  .ws-sidebar-header-left {
    display: flex;
    align-items: center;
    align-self: stretch;
    height: 100%;
    gap: 6px;
    min-width: 0;
  }

  .ws-sidebar-title {
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 600;
    white-space: nowrap;
  }

  .ws-sidebar-header-actions {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .ws-header-icon-btn {
    width: 28px;
    height: 28px;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: transparent;
    color: hsl(var(--muted-foreground));
    transition:
      background-color 120ms ease,
      color 120ms ease,
      border-color 120ms ease;
  }

  .ws-header-icon-btn.is-active {
    border-color: hsl(var(--primary) / 0.3);
    background: hsl(var(--primary) / 0.14);
    color: hsl(var(--primary));
  }

  .ws-header-icon-btn.is-active:hover:not(:disabled) {
    background: hsl(var(--primary) / 0.2);
    color: hsl(var(--primary));
  }

  .ws-sidebar-body {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    padding-top: 8px;
    overflow-y: auto;
    overscroll-behavior: contain;
    scrollbar-width: thin;
  }

  .ws-search-wrap {
    position: relative;
    display: flex;
    align-items: center;
    margin: 0 8px 8px;
    padding: 0 6px 0 8px;
    min-height: 32px;
    border: 1px solid hsl(var(--input));
    border-radius: var(--radius-sm);
    background: hsl(var(--background) / 0.55);
    transition: border-color 120ms ease;
  }

  .ws-search-wrap:focus-within {
    border-color: hsl(var(--primary) / 0.65);
    background: hsl(var(--card));
  }

  .ws-search-icon {
    flex-shrink: 0;
    color: hsl(var(--muted-foreground));
    margin-right: 6px;
  }

  .ws-search-input {
    flex: 1 1 auto;
    min-width: 0;
    border: 0;
    background: transparent;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    outline: none;
  }

  .ws-search-input::placeholder {
    color: hsl(var(--muted-foreground));
  }

  .ws-search-input::-webkit-search-cancel-button {
    appearance: none;
  }

  .ws-search-clear {
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--muted-foreground));
  }

  .ws-search-clear:hover {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .ws-search-shortcut {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
    margin-left: 4px;
  }

  .ws-search-shortcut kbd {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 18px;
    height: 18px;
    padding: 0 4px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--muted-foreground));
    font-family: inherit;
    font-size: var(--font-size-micro);
    line-height: 1;
    font-weight: 500;
  }

  .ws-sidebar-state {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 24px 12px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    text-align: center;
  }

  .ws-sidebar-state.is-error {
    color: hsl(var(--destructive));
  }

  .ws-retry-btn {
    padding: 4px 10px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
  }

  .ws-search-results {
    min-width: 0;
    padding: 0 6px 12px;
  }

  .ws-match-list {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .ws-match-row {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 6px 8px;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--foreground));
    text-align: left;
  }

  .ws-match-row:hover {
    background: hsl(var(--foreground) / 0.045);
  }

  .ws-match-icon {
    flex-shrink: 0;
    color: hsl(var(--muted-foreground));
  }

  .ws-match-copy {
    display: flex;
    flex-direction: column;
    flex: 1 1 auto;
    min-width: 0;
  }

  .ws-match-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-caption);
    line-height: 1.35;
    font-weight: 500;
  }

  .ws-match-dir {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: 1.3;
  }

  .ws-match-root {
    flex-shrink: 0;
    padding: 0 5px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--muted) / 0.7);
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: 1.45;
  }

  .ws-search-truncated {
    padding: 6px 8px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
  }

  .ws-spin {
    animation: ws-spin 800ms linear infinite;
  }

  @keyframes ws-spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
