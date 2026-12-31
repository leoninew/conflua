<template>
  <div v-if="node?.loading && !node.loaded" class="ws-branch-state" :style="indentStyle">
    <LoaderCircle class="ws-spin" :size="13" aria-hidden="true" />
    <span>{{ t("workspace.sidebar.treeLoading") }}</span>
  </div>
  <div v-else-if="node?.error" class="ws-branch-state is-error" :style="indentStyle">
    <span>{{ t("workspace.sidebar.treeError") }}</span>
    <button type="button" class="ws-retry-link" @click="workspace.loadDir(rootId, path, true)">
      {{ t("workspace.sidebar.retry") }}
    </button>
  </div>
  <div
    v-else-if="node?.loaded && node.entries.length === 0"
    class="ws-branch-state"
    :style="indentStyle"
  >
    <span>{{ t("workspace.sidebar.treeEmpty") }}</span>
  </div>
  <template v-else-if="node">
    <template v-for="item in renderedEntries" :key="`${rootId}:${item.entry.path}`">
      <button
        v-if="item.entry.kind === 'dir'"
        type="button"
        class="ws-tree-entry is-dir"
        :class="{ 'is-ignored': item.entry.ignored }"
        :style="indentStyle"
        role="treeitem"
        :aria-expanded="item.isExpanded"
        :title="item.entry.path"
        @click="workspace.toggleDir(rootId, item.entry.path)"
      >
        <ChevronRight
          class="ws-chevron"
          :class="{ 'is-open': item.isExpanded }"
          :size="13"
          aria-hidden="true"
        />
        <FolderOpen v-if="item.isExpanded" class="ws-entry-icon" :size="14" aria-hidden="true" />
        <Folder v-else class="ws-entry-icon" :size="14" aria-hidden="true" />
        <span class="ws-entry-name">{{ item.entry.name }}</span>
      </button>

      <WorkspaceTreeBranch
        v-if="item.entry.kind === 'dir' && item.isExpanded"
        :workspace="workspace"
        :root-id="rootId"
        :path="item.entry.path"
        :depth="depth + 1"
        :active-file-key="activeFileKey"
        @open-file="emit('open-file', $event)"
      />

      <button
        v-if="item.entry.kind === 'file'"
        type="button"
        class="ws-tree-entry is-file"
        :class="{
          'is-selected': item.isSelected,
          'is-ignored': item.entry.ignored,
        }"
        :style="indentStyle"
        role="treeitem"
        :aria-selected="item.isSelected"
        :title="item.entry.path"
        @click="emit('open-file', { rootId, path: item.entry.path })"
      >
        <span class="ws-chevron-spacer" aria-hidden="true" />
        <FileCode2 v-if="item.isCode" class="ws-entry-icon" :size="14" aria-hidden="true" />
        <FileText v-else class="ws-entry-icon" :size="14" aria-hidden="true" />
        <span class="ws-entry-name">{{ item.entry.name }}</span>
        <span v-if="item.status" class="ws-entry-status" :data-tone="item.statusToneValue">
          {{ item.status }}
        </span>
      </button>
    </template>

    <div v-if="node.truncated" class="ws-branch-state is-muted" :style="indentStyle">
      <span>{{ t("workspace.sidebar.treeTruncated") }}</span>
    </div>
  </template>
</template>

<script setup lang="ts">
  import { ChevronRight, FileCode2, FileText, Folder, FolderOpen, LoaderCircle } from "@lucide/vue";
  import { computed } from "vue";

  import type { WorkspaceMultiRootStore } from "./useWorkspaceMultiRoot";
  import { useWorkspaceText } from "./workspaceI18n";
  import { fileExtension, makeDirKey, statusTone } from "./workspacePaths";

  defineOptions({ name: "WorkspaceTreeBranch" });

  const props = defineProps<{
    workspace: WorkspaceMultiRootStore;
    rootId: string;
    path: string;
    depth: number;
    activeFileKey: string | null;
  }>();

  const emit = defineEmits<{
    (e: "open-file", payload: { rootId: string; path: string }): void;
  }>();

  const t = useWorkspaceText();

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

  const node = computed(() => props.workspace.getTreeState(props.rootId, props.path));

  const indentStyle = computed(() => ({
    paddingLeft: `${Math.min(props.depth, 8) * 14 + 6}px`,
  }));

  const renderedEntries = computed(() => {
    const entries = node.value?.entries ?? [];
    const rootId = props.rootId;
    const activeKey = props.activeFileKey;
    const hasRootChanges =
      (props.workspace.changesByRootId.value.get(rootId)?.files.length ?? 0) > 0;
    return entries.map((entry) => {
      if (entry.kind === "dir") {
        return {
          entry,
          isExpanded: props.workspace.expandedDirKeys.has(makeDirKey(rootId, entry.path)),
          isSelected: false,
          isCode: false,
          status: null as string | null,
          statusToneValue: "",
        };
      }
      const status = hasRootChanges ? props.workspace.getFileStatus(rootId, entry.path) : null;
      return {
        entry,
        isExpanded: false,
        isSelected: activeKey === `${rootId}\0${entry.path}`,
        isCode: CODE_EXTENSIONS.has(fileExtension(entry.name)),
        status,
        statusToneValue: status ? statusTone(status) : "",
      };
    });
  });
</script>

<style scoped>
  .ws-tree-entry {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    min-height: 28px;
    padding: 3px 8px 3px 6px;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--foreground) / 0.9);
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
    text-align: left;
    transition: background-color 120ms ease;
  }

  .ws-tree-entry:hover {
    background: hsl(var(--foreground) / 0.045);
  }

  .ws-tree-entry.is-ignored {
    color: hsl(var(--muted-foreground));
  }

  .ws-tree-entry.is-selected {
    border-radius: 0;
    background: var(--selection-background);
    box-shadow: inset 2px 0 0 hsl(var(--primary));
    color: hsl(var(--primary));
    font-weight: 500;
  }

  .ws-chevron {
    flex-shrink: 0;
    color: hsl(var(--muted-foreground));
    transition: transform 140ms ease;
  }

  .ws-chevron.is-open {
    transform: rotate(90deg);
  }

  .ws-chevron-spacer {
    flex: 0 0 13px;
    width: 13px;
  }

  .ws-entry-icon {
    flex-shrink: 0;
    color: hsl(var(--muted-foreground));
  }

  .ws-tree-entry.is-selected .ws-entry-icon {
    color: hsl(var(--primary));
  }

  .ws-entry-name {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ws-entry-status {
    flex-shrink: 0;
    font-size: var(--font-size-micro);
    line-height: 1;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }

  .ws-entry-status[data-tone="modified"] {
    color: hsl(var(--warning));
  }

  .ws-entry-status[data-tone="added"],
  .ws-entry-status[data-tone="untracked"] {
    color: hsl(var(--success));
  }

  .ws-entry-status[data-tone="deleted"] {
    color: hsl(var(--destructive));
  }

  .ws-entry-status[data-tone="renamed"] {
    color: hsl(var(--primary));
  }

  .ws-branch-state {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 26px;
    padding-right: 8px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .ws-branch-state.is-error {
    color: hsl(var(--destructive));
  }

  .ws-retry-link {
    border: 0;
    background: transparent;
    color: hsl(var(--primary));
    font-size: var(--font-size-caption);
    padding: 0;
    text-decoration: underline;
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
