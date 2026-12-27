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
          <span class="ws-root-badge" :data-kind="root.kind">
            {{
              root.kind === "main"
                ? t("workspace.sidebar.rootMainBadge")
                : t("workspace.sidebar.rootWorktreeBadge")
            }}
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

      <div v-if="root.branch || rootChangeCount(root.rootId) > 0" class="ws-root-meta">
        <span v-if="root.branch" class="ws-root-branch" :title="root.branch">
          <GitBranch :size="12" aria-hidden="true" />
          <span class="ws-root-branch-text">{{ root.branch }}</span>
        </span>
        <span v-if="rootChangeCount(root.rootId) > 0" class="ws-root-changes">
          {{ t("workspace.sidebar.rootChangesCount", { count: rootChangeCount(root.rootId) }) }}
        </span>
      </div>

      <div v-if="isRootExpanded(root.rootId)" class="ws-tree-children" role="group">
        <WorkspaceTreeBranch
          :workspace="workspace"
          :root-id="root.rootId"
          path=""
          :depth="1"
          :active-file-key="activeFileKey"
          @open-file="emit('open-file', $event)"
        />
      </div>
    </li>
  </ul>
</template>

<script setup lang="ts">
  import { ChevronRight, ExternalLink, Folder, FolderOpen, GitBranch } from "@lucide/vue";
  import { computed } from "vue";

  import type { WorkspaceMultiRootStore } from "./useWorkspaceMultiRoot";
  import WorkspaceTreeBranch from "./WorkspaceTreeBranch.vue";
  import { useWorkspaceText } from "./workspaceI18n";

  const props = withDefaults(
    defineProps<{
      workspace: WorkspaceMultiRootStore;
      activeChannelId?: string | null;
      showExternalIdeButton?: boolean;
      externalIdeLabel?: string;
    }>(),
    {
      activeChannelId: null,
      showExternalIdeButton: false,
      externalIdeLabel: "",
    },
  );

  const emit = defineEmits<{
    (e: "open-file", payload: { rootId: string; path: string }): void;
    (e: "open-external-root", payload: { rootId: string; channelId: string | null }): void;
  }>();

  const t = useWorkspaceText();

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

  function rootChangeCount(rootId: string): number {
    return props.workspace.changesByRootId.value.get(rootId)?.files.length ?? 0;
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

  .ws-root-badge {
    flex-shrink: 0;
    padding: 0 5px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--muted) / 0.7);
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: 1.5;
    font-weight: 500;
    letter-spacing: 0.02em;
  }

  .ws-root-badge[data-kind="worktree"] {
    border-color: hsl(var(--primary) / 0.25);
    background: hsl(var(--primary) / 0.08);
    color: hsl(var(--primary));
  }

  .ws-root-meta {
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

  .ws-root-branch {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
  }

  .ws-root-branch-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ws-root-changes {
    flex-shrink: 0;
    color: hsl(var(--primary));
    font-weight: 500;
  }

  .ws-tree-children {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
</style>
