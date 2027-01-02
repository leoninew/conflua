<template>
  <div v-if="node?.loading && !node.loaded" class="ws-branch-state" :style="indentStyle">
    <LoaderCircle class="ws-spin" :size="13" aria-hidden="true" />
    <span>{{ t("workspace.sidebar.treeLoading") }}</span>
  </div>
  <div v-else-if="node?.error" class="ws-branch-state is-error" :style="indentStyle">
    <span>{{ t("workspace.sidebar.treeError") }}</span>
    <button
      type="button"
      class="text-link text-link-caption ws-retry-link"
      @click="workspace.loadDir(rootId, path, true)"
    >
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
        @contextmenu="onDirContextMenu($event, item.entry.path)"
        @keydown="onDirContextMenuKeydown($event, item.entry.path)"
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
        :can-quote-to-chat="canQuoteToChat"
        :can-open-local-actions="canOpenLocalActions"
        :external-ide-label="externalIdeLabel"
        @open-file="emit('open-file', $event)"
        @open-diff="emit('open-diff', $event)"
        @open-external="emit('open-external', $event)"
        @open-explorer="emit('open-explorer', $event)"
        @open-terminal="emit('open-terminal', $event)"
        @quote-path="emit('quote-path', $event)"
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
        @contextmenu="onFileContextMenu($event, item.entry.path, item.status)"
        @keydown="onFileContextMenuKeydown($event, item.entry.path, item.status)"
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

  import { openContextMenuFromEvent, openContextMenuFromKeyboard } from "@/services/contextMenu";
  import type {
    WorkspaceExternalOpenPayload,
    WorkspaceMultiRootStore,
  } from "./useWorkspaceMultiRoot";
  import {
    buildWorkspaceDirContextMenuItems,
    buildWorkspaceFileContextMenuItems,
    copyWorkspaceText,
    workspaceFileDisplayName,
    workspaceNormalizedPath,
    type WorkspaceLocalTargetPayload,
  } from "./workspaceContextMenu";
  import { useWorkspaceText } from "./workspaceI18n";
  import { fileExtension, makeDirKey, statusTone } from "./workspacePaths";

  defineOptions({ name: "WorkspaceTreeBranch" });

  const props = withDefaults(
    defineProps<{
      workspace: WorkspaceMultiRootStore;
      rootId: string;
      path: string;
      depth: number;
      activeFileKey: string | null;
      canQuoteToChat?: boolean;
      canOpenLocalActions?: boolean;
      externalIdeLabel?: string;
    }>(),
    {
      canQuoteToChat: true,
      canOpenLocalActions: false,
      externalIdeLabel: "",
    },
  );

  const emit = defineEmits<{
    (
      e: "open-file",
      payload: { rootId: string; path: string; viewKind?: "preview" | "source" },
    ): void;
    (e: "open-diff", payload: { rootId: string; path: string }): void;
    (e: "open-external", payload: WorkspaceExternalOpenPayload): void;
    (e: "open-explorer", payload: WorkspaceLocalTargetPayload): void;
    (e: "open-terminal", payload: WorkspaceLocalTargetPayload): void;
    (e: "quote-path", path: string): void;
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
  function resolveChannelId(): string | null {
    return props.workspace.rootById.value.get(props.rootId)?.channelId ?? null;
  }

  function isGitRepoRoot(): boolean {
    return Boolean(props.workspace.rootById.value.get(props.rootId)?.isGitRepo);
  }

  function buildDirMenuOptions(entryPath: string) {
    const normalized = workspaceNormalizedPath(entryPath);
    return {
      ariaLabel: normalized,
      items: buildWorkspaceDirContextMenuItems({
        canOpenLocalActions: props.canOpenLocalActions,
        translate: t,
        onRefreshDir: () => props.workspace.refreshDir(props.rootId, entryPath),
        onCopyRelativePath: () => copyWorkspaceText(normalized),
        onOpenInExplorer: () =>
          emit("open-explorer", {
            rootId: props.rootId,
            channelId: resolveChannelId(),
            relativePath: normalized,
          }),
        onOpenInTerminal: () =>
          emit("open-terminal", {
            rootId: props.rootId,
            channelId: resolveChannelId(),
            relativePath: normalized,
          }),
      }),
    };
  }

  function onDirContextMenu(event: MouseEvent, entryPath: string): void {
    openContextMenuFromEvent(event, buildDirMenuOptions(entryPath));
  }

  function onDirContextMenuKeydown(event: KeyboardEvent, entryPath: string): void {
    openContextMenuFromKeyboard(event, buildDirMenuOptions(entryPath));
  }

  function buildFileMenuOptions(entryPath: string, status: string | null) {
    const normalized = workspaceNormalizedPath(entryPath);
    return {
      ariaLabel: workspaceFileDisplayName(normalized),
      items: buildWorkspaceFileContextMenuItems({
        path: normalized,
        changeStatus: status,
        canQuoteToChat: props.canQuoteToChat,
        canOpenLocalActions: props.canOpenLocalActions,
        externalIdeLabel: props.externalIdeLabel,
        translate: t,
        onOpen: () => emit("open-file", { rootId: props.rootId, path: entryPath }),
        onOpenPreview: () =>
          emit("open-file", { rootId: props.rootId, path: entryPath, viewKind: "preview" }),
        onOpenSource: () =>
          emit("open-file", { rootId: props.rootId, path: entryPath, viewKind: "source" }),
        onOpenDiff: () => emit("open-diff", { rootId: props.rootId, path: entryPath }),
        onViewFileHistory: isGitRepoRoot()
          ? () => props.workspace.openGitGraphForPath(props.rootId, normalized)
          : undefined,
        onCopyRelativePath: () => copyWorkspaceText(normalized),
        onCopyFileName: () => copyWorkspaceText(workspaceFileDisplayName(normalized)),
        onQuotePath: () => emit("quote-path", normalized),
        onOpenExternalIde: () =>
          emit("open-external", {
            rootId: props.rootId,
            channelId: resolveChannelId(),
            path: normalized,
          }),
        onRevealInExplorer: () =>
          emit("open-explorer", {
            rootId: props.rootId,
            channelId: resolveChannelId(),
            relativePath: normalized,
          }),
      }),
    };
  }

  function onFileContextMenu(event: MouseEvent, entryPath: string, status: string | null): void {
    openContextMenuFromEvent(event, buildFileMenuOptions(entryPath, status));
  }

  function onFileContextMenuKeydown(
    event: KeyboardEvent,
    entryPath: string,
    status: string | null,
  ): void {
    openContextMenuFromKeyboard(event, buildFileMenuOptions(entryPath, status));
  }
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
