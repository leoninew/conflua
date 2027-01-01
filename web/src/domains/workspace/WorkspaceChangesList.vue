<template>
  <div class="ws-changes-container">
    <div
      v-if="workspace.changesLoading.value && workspace.rootChanges.value.length === 0"
      class="ws-changes-state"
    >
      <LoaderCircle class="ws-spin" :size="15" aria-hidden="true" />
      <span>{{ t("workspace.sidebar.changesLoading") }}</span>
    </div>

    <div v-else-if="workspace.changesError.value" class="ws-changes-state is-error">
      <AlertCircle :size="16" aria-hidden="true" />
      <span>{{ t("workspace.sidebar.changesError") }}</span>
      <button type="button" class="ws-retry-btn" @click="workspace.loadChanges()">
        {{ t("workspace.sidebar.retry") }}
      </button>
    </div>

    <div v-else-if="isGloballyClean" class="ws-changes-empty">
      <span class="ws-changes-empty-icon">
        <CheckCircle2 :size="18" aria-hidden="true" />
      </span>
      <div class="ws-changes-empty-copy">
        <p class="ws-changes-empty-title">{{ t("workspace.sidebar.changesEmptyTitle") }}</p>
        <p class="ws-changes-empty-hint">{{ t("workspace.sidebar.changesEmptyHint") }}</p>
      </div>
    </div>

    <ul v-else class="ws-changes-roots">
      <li v-for="group in workspace.rootChanges.value" :key="group.rootId" class="ws-changes-group">
        <button
          type="button"
          class="ws-group-header"
          :aria-expanded="isExpanded(group.rootId)"
          @click="workspace.toggleChangeRoot(group.rootId)"
          @contextmenu="onChangeRootContextMenu($event, group)"
          @keydown="onChangeRootContextMenuKeydown($event, group)"
        >
          <ChevronRight
            class="ws-chevron"
            :class="{ 'is-open': isExpanded(group.rootId) }"
            :size="14"
            aria-hidden="true"
          />
          <span class="ws-group-label">{{ group.rootLabel }}</span>
          <span
            class="status-badge status-badge-sm ws-group-badge"
            :data-kind="group.kind"
            :data-tone="group.kind === 'worktree' ? 'info' : undefined"
          >
            {{
              group.kind === "main"
                ? t("workspace.sidebar.rootMainBadge")
                : t("workspace.sidebar.rootWorktreeBadge")
            }}
          </span>
          <span class="ws-group-count">{{ group.files.length }}</span>
        </button>

        <div v-if="group.isGitRepo" class="ws-group-meta">
          <span v-if="group.branch" class="ws-group-branch">
            <GitBranch :size="12" aria-hidden="true" />
            <span class="ws-group-branch-text">{{ group.branch }}</span>
          </span>
          <span
            v-if="summary(group).insertions > 0 || summary(group).deletions > 0"
            class="ws-group-stats"
          >
            <span v-if="summary(group).insertions > 0" class="ws-stat-add">
              +{{ summary(group).insertions }}
            </span>
            <span v-if="summary(group).deletions > 0" class="ws-stat-del">
              -{{ summary(group).deletions }}
            </span>
          </span>
        </div>

        <template v-if="isExpanded(group.rootId)">
          <div v-if="!group.isGitRepo" class="ws-non-git-card">
            <GitBranch :size="16" aria-hidden="true" />
            <p class="ws-non-git-title">{{ t("workspace.sidebar.nonGitRepoTitle") }}</p>
            <p class="ws-non-git-hint">{{ t("workspace.sidebar.nonGitRepoHint") }}</p>
          </div>

          <ul v-else class="ws-change-files">
            <li v-for="file in group.files" :key="`${group.rootId}:${file.path}`">
              <button
                type="button"
                class="ws-change-row"
                :class="{ 'is-selected': isSelected(group.rootId, file.path) }"
                :title="file.path"
                @click="emit('open-diff', { rootId: group.rootId, path: file.path })"
                @contextmenu="onChangeFileContextMenu($event, group, file)"
                @keydown="onChangeFileContextMenuKeydown($event, group, file)"
              >
                <span class="ws-change-status" :data-tone="statusTone(file.status)">
                  {{ formatStatusLetter(file.status) }}
                </span>
                <span class="ws-change-copy">
                  <span class="ws-change-name">{{ fileBaseName(file.path) }}</span>
                  <span class="ws-change-dir">
                    {{ fileParentDir(file.path) || t("workspace.sidebar.rootDirectoryLabel") }}
                  </span>
                </span>
                <span class="ws-change-stats">
                  <span
                    v-if="typeof file.insertions === 'number' && file.insertions > 0"
                    class="ws-stat-add"
                  >
                    +{{ file.insertions }}
                  </span>
                  <span
                    v-if="typeof file.deletions === 'number' && file.deletions > 0"
                    class="ws-stat-del"
                  >
                    -{{ file.deletions }}
                  </span>
                </span>
              </button>
            </li>
            <li v-if="group.truncated" class="ws-group-truncated">
              {{ t("workspace.sidebar.changesTruncated") }}
            </li>
          </ul>
        </template>
      </li>
    </ul>
  </div>
</template>

<script setup lang="ts">
  import { AlertCircle, CheckCircle2, ChevronRight, GitBranch, LoaderCircle } from "@lucide/vue";
  import { computed } from "vue";

  import { openContextMenuFromEvent, openContextMenuFromKeyboard } from "@/services/contextMenu";
  import type { WorkspaceChangedFile, WorkspaceRootChanges } from "@/services/workspaceFilesApi";
  import type {
    WorkspaceExternalOpenPayload,
    WorkspaceMultiRootStore,
  } from "./useWorkspaceMultiRoot";
  import {
    buildWorkspaceChangeFileContextMenuItems,
    buildWorkspaceChangeRootContextMenuItems,
    copyWorkspaceText,
    isDeletedChangeStatus,
    workspaceFileDisplayName,
    workspaceNormalizedPath,
    type WorkspaceLocalTargetPayload,
  } from "./workspaceContextMenu";
  import { useWorkspaceText } from "./workspaceI18n";
  import {
    fileBaseName,
    fileParentDir,
    formatStatusLetter,
    statusTone,
    summarizeRootChanges,
  } from "./workspacePaths";

  const props = withDefaults(
    defineProps<{
      workspace: WorkspaceMultiRootStore;
      showExternalIdeButton?: boolean;
      canOpenLocalActions?: boolean;
      canQuoteToChat?: boolean;
      externalIdeLabel?: string;
    }>(),
    {
      showExternalIdeButton: false,
      canOpenLocalActions: undefined,
      canQuoteToChat: true,
      externalIdeLabel: "",
    },
  );

  const emit = defineEmits<{
    (e: "open-diff", payload: { rootId: string; path: string }): void;
    (e: "open-external-root", payload: { rootId: string; channelId: string | null }): void;
    (e: "open-external", payload: WorkspaceExternalOpenPayload): void;
    (e: "open-explorer", payload: WorkspaceLocalTargetPayload): void;
    (e: "open-terminal", payload: WorkspaceLocalTargetPayload): void;
    (e: "quote-path", path: string): void;
  }>();

  const t = useWorkspaceText();

  const effectiveCanOpenLocalActions = computed(
    () => props.canOpenLocalActions ?? props.showExternalIdeButton,
  );

  const isGloballyClean = computed(() => {
    const groups = props.workspace.rootChanges.value;
    if (groups.length === 0) {
      return false;
    }
    return groups.every((group) => group.isGitRepo && group.files.length === 0);
  });

  function isExpanded(rootId: string): boolean {
    return props.workspace.expandedChangeRootIds.has(rootId);
  }

  function summary(group: WorkspaceRootChanges) {
    return summarizeRootChanges(group);
  }

  function isSelected(rootId: string, path: string): boolean {
    const active = props.workspace.activeTab.value;
    return Boolean(
      active && active.viewKind === "diff" && active.rootId === rootId && active.path === path,
    );
  }

  function buildChangeRootMenuOptions(group: WorkspaceRootChanges) {
    return {
      ariaLabel: group.rootLabel,
      items: buildWorkspaceChangeRootContextMenuItems({
        canOpenLocalActions: effectiveCanOpenLocalActions.value,
        externalIdeLabel: props.externalIdeLabel,
        translate: t,
        onRefreshChanges: () => props.workspace.loadChanges(),
        onOpenExternalIde: () =>
          emit("open-external-root", {
            rootId: group.rootId,
            channelId: group.channelId ?? null,
          }),
        onOpenInExplorer: () =>
          emit("open-explorer", {
            rootId: group.rootId,
            channelId: group.channelId ?? null,
            relativePath: null,
          }),
        onOpenInTerminal: () =>
          emit("open-terminal", {
            rootId: group.rootId,
            channelId: group.channelId ?? null,
            relativePath: null,
          }),
      }),
    };
  }

  function onChangeRootContextMenu(event: MouseEvent, group: WorkspaceRootChanges): void {
    openContextMenuFromEvent(event, buildChangeRootMenuOptions(group));
  }

  function onChangeRootContextMenuKeydown(event: KeyboardEvent, group: WorkspaceRootChanges): void {
    openContextMenuFromKeyboard(event, buildChangeRootMenuOptions(group));
  }

  function buildChangeFileMenuOptions(group: WorkspaceRootChanges, file: WorkspaceChangedFile) {
    const normalized = workspaceNormalizedPath(file.path);
    const isDeleted = isDeletedChangeStatus(file.status);
    return {
      ariaLabel: workspaceFileDisplayName(normalized),
      items: buildWorkspaceChangeFileContextMenuItems({
        status: file.status,
        canQuoteToChat: props.canQuoteToChat,
        canOpenLocalActions: effectiveCanOpenLocalActions.value,
        externalIdeLabel: props.externalIdeLabel,
        translate: t,
        onOpenDiff: () => emit("open-diff", { rootId: group.rootId, path: file.path }),
        onViewSourceFile: () => {
          if (!isDeleted) {
            props.workspace.openFile(group.rootId, file.path, { viewKind: "source" });
          }
        },
        onCopyRelativePath: () => copyWorkspaceText(normalized),
        onQuotePath: () => emit("quote-path", normalized),
        onOpenExternalIde: () => {
          if (!isDeleted) {
            emit("open-external", {
              rootId: group.rootId,
              channelId: group.channelId ?? null,
              path: normalized,
            });
          }
        },
        onRevealInExplorer: () => {
          if (!isDeleted) {
            emit("open-explorer", {
              rootId: group.rootId,
              channelId: group.channelId ?? null,
              relativePath: normalized,
            });
          }
        },
      }),
    };
  }

  function onChangeFileContextMenu(
    event: MouseEvent,
    group: WorkspaceRootChanges,
    file: WorkspaceChangedFile,
  ): void {
    openContextMenuFromEvent(event, buildChangeFileMenuOptions(group, file));
  }

  function onChangeFileContextMenuKeydown(
    event: KeyboardEvent,
    group: WorkspaceRootChanges,
    file: WorkspaceChangedFile,
  ): void {
    openContextMenuFromKeyboard(event, buildChangeFileMenuOptions(group, file));
  }
</script>

<style scoped>
  .ws-changes-container {
    display: flex;
    flex-direction: column;
    min-width: 0;
    padding: 0 6px 12px;
  }

  .ws-changes-state {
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

  .ws-changes-state.is-error {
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

  .ws-changes-empty {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    margin: 8px 2px;
    padding: 12px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--muted) / 0.35);
  }

  .ws-changes-empty-icon {
    flex-shrink: 0;
    color: hsl(var(--success));
    margin-top: 1px;
  }

  .ws-changes-empty-copy {
    min-width: 0;
  }

  .ws-changes-empty-title {
    margin: 0;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 600;
  }

  .ws-changes-empty-hint {
    margin: 2px 0 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .ws-changes-roots {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .ws-changes-group {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .ws-group-header {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    min-height: 30px;
    padding: 4px 6px;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 600;
    text-align: left;
  }

  .ws-group-header:hover {
    background: hsl(var(--foreground) / 0.04);
  }

  .ws-chevron {
    flex-shrink: 0;
    color: hsl(var(--muted-foreground));
    transition: transform 140ms ease;
  }

  .ws-chevron.is-open {
    transform: rotate(90deg);
  }

  .ws-group-label {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ws-group-count {
    flex-shrink: 0;
    min-width: 20px;
    padding: 1px 6px;
    border-radius: var(--radius-xs);
    background: hsl(var(--primary) / 0.1);
    color: hsl(var(--primary));
    font-size: var(--font-size-micro);
    line-height: 1.4;
    font-weight: 600;
    text-align: center;
    font-variant-numeric: tabular-nums;
  }

  .ws-group-meta {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    min-width: 0;
    padding: 0 8px 4px 26px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: var(--line-height-micro);
    font-variant-numeric: tabular-nums;
  }

  .ws-group-branch {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
  }

  .ws-group-branch-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ws-group-stats,
  .ws-change-stats {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
    font-size: var(--font-size-micro);
    line-height: 1.2;
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }

  .ws-stat-add {
    color: hsl(var(--success));
  }

  .ws-stat-del {
    color: hsl(var(--destructive));
  }

  .ws-non-git-card {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    margin: 4px 6px;
    padding: 12px 10px;
    border: 1px dashed hsl(var(--border));
    border-radius: var(--radius-sm);
    color: hsl(var(--muted-foreground));
    text-align: center;
  }

  .ws-non-git-title {
    margin: 0;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 500;
  }

  .ws-non-git-hint {
    margin: 0;
    font-size: var(--font-size-micro);
    line-height: var(--line-height-micro);
  }

  .ws-change-files {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .ws-change-row {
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
    transition: background-color 120ms ease;
  }

  .ws-change-row:hover {
    background: hsl(var(--foreground) / 0.045);
  }

  .ws-change-row.is-selected {
    border-radius: 0;
    background: var(--selection-background);
    box-shadow: inset 2px 0 0 hsl(var(--primary));
  }

  .ws-change-status {
    flex-shrink: 0;
    width: 14px;
    text-align: center;
    font-size: var(--font-size-micro);
    line-height: 1;
    font-weight: 600;
  }

  .ws-change-status[data-tone="modified"] {
    color: hsl(var(--warning));
  }

  .ws-change-status[data-tone="added"],
  .ws-change-status[data-tone="untracked"] {
    color: hsl(var(--success));
  }

  .ws-change-status[data-tone="deleted"] {
    color: hsl(var(--destructive));
  }

  .ws-change-status[data-tone="renamed"] {
    color: hsl(var(--primary));
  }

  .ws-change-copy {
    display: flex;
    flex-direction: column;
    flex: 1 1 auto;
    min-width: 0;
  }

  .ws-change-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-caption);
    line-height: 1.35;
    font-weight: 500;
  }

  .ws-change-dir {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: 1.3;
  }

  .ws-group-truncated {
    padding: 4px 8px;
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
