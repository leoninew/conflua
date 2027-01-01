<template>
  <ul class="ws-tree-root" role="tree" :aria-label="t('workspace.sidebar.title')">
    <li v-for="root in workspace.roots.value" :key="root.rootId" class="ws-tree-group" role="none">
      <div class="ws-root-header-line">
        <button
          type="button"
          class="ws-root-row"
          :class="{
            'is-active-channel':
              activeChannelId && root.channelId && root.channelId === activeChannelId,
            'is-expanded': isRootExpanded(root.rootId),
          }"
          role="treeitem"
          :aria-expanded="isRootExpanded(root.rootId)"
          @click="workspace.toggleRoot(root.rootId)"
          @contextmenu="onRootContextMenu($event, root)"
          @keydown="onRootContextMenuKeydown($event, root)"
        >
          <ChevronRight
            class="ws-chevron"
            :class="{ 'is-open': isRootExpanded(root.rootId) }"
            :size="14"
            aria-hidden="true"
          />
          <FolderOpen
            v-if="isRootExpanded(root.rootId)"
            class="ws-root-icon"
            :size="14"
            aria-hidden="true"
          />
          <Folder v-else class="ws-root-icon" :size="14" aria-hidden="true" />
          <span class="ws-root-label" :title="root.path">{{ root.label }}</span>
          <span v-if="root.branch" class="ws-root-branch" :title="root.branch">
            <GitBranch :size="12" aria-hidden="true" />
            <span class="ws-root-branch-text">{{ root.branch }}</span>
          </span>
        </button>

        <button
          v-if="showExternalIdeButton"
          type="button"
          class="ws-root-ide-btn"
          data-testid="ws-root-open-external"
          :title="externalIdeLabel || t('workspace.stage.openExternalIde')"
          :aria-label="externalIdeLabel || t('workspace.stage.openExternalIde')"
          @click="emit('open-external-root', { rootId: root.rootId, channelId: root.channelId })"
        >
          <ExternalLink :size="13" aria-hidden="true" />
        </button>
      </div>

      <div v-if="isRootExpanded(root.rootId)" class="ws-tree-children" role="group">
        <WorkspaceTreeBranch
          :workspace="workspace"
          :root-id="root.rootId"
          path=""
          :depth="1"
          :active-file-key="activeFileKey"
          :can-quote-to-chat="canQuoteToChat"
          :can-open-local-actions="effectiveCanOpenLocalActions"
          :external-ide-label="externalIdeLabel"
          @open-file="emit('open-file', $event)"
          @open-diff="emit('open-diff', $event)"
          @open-external="emit('open-external', $event)"
          @open-explorer="emit('open-explorer', $event)"
          @open-terminal="emit('open-terminal', $event)"
          @quote-path="emit('quote-path', $event)"
        />
      </div>
    </li>
  </ul>
</template>

<script setup lang="ts">
  import { ChevronRight, ExternalLink, Folder, FolderOpen, GitBranch } from "@lucide/vue";
  import { computed } from "vue";

  import { openContextMenuFromEvent, openContextMenuFromKeyboard } from "@/services/contextMenu";
  import type { WorkspaceRoot } from "@/services/workspaceFilesApi";
  import type {
    WorkspaceExternalOpenPayload,
    WorkspaceMultiRootStore,
  } from "./useWorkspaceMultiRoot";
  import {
    buildWorkspaceRootContextMenuItems,
    copyWorkspaceText,
    type WorkspaceLocalTargetPayload,
  } from "./workspaceContextMenu";
  import WorkspaceTreeBranch from "./WorkspaceTreeBranch.vue";
  import { useWorkspaceText } from "./workspaceI18n";

  const props = withDefaults(
    defineProps<{
      workspace: WorkspaceMultiRootStore;
      activeChannelId?: string | null;
      showExternalIdeButton?: boolean;
      canOpenLocalActions?: boolean;
      canQuoteToChat?: boolean;
      externalIdeLabel?: string;
    }>(),
    {
      activeChannelId: null,
      showExternalIdeButton: false,
      canOpenLocalActions: undefined,
      canQuoteToChat: true,
      externalIdeLabel: "",
    },
  );

  const emit = defineEmits<{
    (
      e: "open-file",
      payload: { rootId: string; path: string; viewKind?: "preview" | "source" },
    ): void;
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

  function buildRootMenuOptions(root: WorkspaceRoot) {
    return {
      ariaLabel: root.label,
      items: buildWorkspaceRootContextMenuItems({
        canOpenLocalActions: effectiveCanOpenLocalActions.value,
        externalIdeLabel: props.externalIdeLabel,
        translate: t,
        onRefreshRoot: () => props.workspace.refreshDir(root.rootId, ""),
        onCollapseSubdirs: () => props.workspace.collapseRootSubdirs(root.rootId),
        onCopyDirPath: () => copyWorkspaceText(root.path),
        onOpenExternalIde: () =>
          emit("open-external-root", { rootId: root.rootId, channelId: root.channelId }),
        onOpenInExplorer: () =>
          emit("open-explorer", {
            rootId: root.rootId,
            channelId: root.channelId,
            relativePath: null,
          }),
        onOpenInTerminal: () =>
          emit("open-terminal", {
            rootId: root.rootId,
            channelId: root.channelId,
            relativePath: null,
          }),
      }),
    };
  }

  function onRootContextMenu(event: MouseEvent, root: WorkspaceRoot): void {
    openContextMenuFromEvent(event, buildRootMenuOptions(root));
  }

  function onRootContextMenuKeydown(event: KeyboardEvent, root: WorkspaceRoot): void {
    openContextMenuFromKeyboard(event, buildRootMenuOptions(root));
  }

  const activeFileKey = computed(() => {
    const tab = props.workspace.activeTab.value;
    if (!tab) {
      return null;
    }
    return `${tab.rootId}\0${tab.path}`;
  });

  function isRootExpanded(rootId: string): boolean {
    return props.workspace.expandedRootIds.has(rootId);
  }
</script>

<style scoped>
  .ws-tree-root {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin: 0;
    padding: 0 6px 12px;
    list-style: none;
  }

  .ws-tree-group {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .ws-root-header-line {
    display: flex;
    align-items: center;
    gap: 2px;
    min-width: 0;
  }

  .ws-root-row {
    display: flex;
    flex: 1 1 auto;
    align-items: center;
    gap: 6px;
    min-width: 0;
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
    transition: background-color 120ms ease;
  }

  .ws-root-ide-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    width: 24px;
    height: 24px;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--muted-foreground));
    opacity: 0;
    transition:
      opacity 120ms ease,
      background-color 120ms ease,
      color 120ms ease;
  }

  .ws-root-header-line:hover .ws-root-ide-btn,
  .ws-root-header-line:focus-within .ws-root-ide-btn {
    opacity: 1;
  }

  .ws-root-ide-btn:hover {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .ws-root-row:hover {
    background: hsl(var(--foreground) / 0.04);
  }

  .ws-root-row.is-active-channel {
    color: hsl(var(--primary));
  }

  .ws-chevron {
    flex-shrink: 0;
    color: hsl(var(--muted-foreground));
    transition: transform 140ms ease;
  }

  .ws-chevron.is-open {
    transform: rotate(90deg);
  }

  .ws-root-icon {
    flex-shrink: 0;
    color: hsl(var(--muted-foreground));
  }

  .ws-root-row.is-active-channel .ws-root-icon {
    color: hsl(var(--primary));
  }

  .ws-root-label {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ws-root-branch {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    flex: 0 1 auto;
    min-width: 0;
    max-width: 48%;
    margin-left: auto;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: var(--line-height-micro);
    font-weight: 400;
  }

  .ws-root-branch svg {
    flex-shrink: 0;
  }

  .ws-root-branch-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ws-tree-children {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
</style>
