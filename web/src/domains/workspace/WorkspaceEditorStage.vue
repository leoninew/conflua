<template>
  <section class="ws-stage" :aria-label="t('workspace.sidebar.title')">
    <header class="ws-tab-bar" role="tablist">
      <div class="ws-tab-strip">
        <div
          v-for="tab in workspace.tabs.value"
          :key="tab.key"
          class="ws-tab"
          :class="{ 'is-active': tab.key === workspace.activeTabKey.value }"
          role="tab"
          :aria-selected="tab.key === workspace.activeTabKey.value"
          :data-tab-key="tab.key"
          :data-view-kind="tab.viewKind"
          tabindex="0"
          @click="workspace.selectTab(tab.key)"
          @auxclick.middle.prevent="workspace.closeTab(tab.key)"
          @keydown.enter.prevent="workspace.selectTab(tab.key)"
          @keydown.space.prevent="workspace.selectTab(tab.key)"
        >
          <Eye
            v-if="tab.viewKind === 'preview'"
            class="ws-tab-icon"
            :size="14"
            aria-hidden="true"
          />
          <FileDiff
            v-else-if="tab.viewKind === 'diff'"
            class="ws-tab-icon"
            :size="14"
            aria-hidden="true"
          />
          <FileText v-else class="ws-tab-icon" :size="14" aria-hidden="true" />

          <span class="ws-tab-label">{{ tabLabel(tab) }}</span>

          <span
            v-if="workspace.needsRootDisambiguation(tab)"
            class="ws-tab-root-pill"
            data-testid="ws-tab-root-pill"
          >
            {{ workspace.getRootBadgeLabel(tab.rootId, t("workspace.sidebar.rootMainBadge")) }}
          </span>

          <button
            type="button"
            class="ws-tab-close"
            :aria-label="t('workspace.stage.closeTab', { title: tabLabel(tab) })"
            @click.stop="workspace.closeTab(tab.key)"
          >
            <X :size="13" aria-hidden="true" />
          </button>
        </div>
      </div>
    </header>

    <template v-if="activeTab">
      <div class="ws-sub-bar">
        <div class="ws-sub-bar-left">
          <span class="ws-root-chip" :data-kind="activeRootKind">
            {{ activeRootChipText }}
          </span>
          <span class="ws-breadcrumb" :title="activeTab.path">{{ activeTab.path }}</span>

          <span v-if="activeTab.viewKind === 'preview'" class="ws-meta-pill">
            {{ t("workspace.stage.markdownBadge") }}
          </span>
          <span v-else-if="activeTab.viewKind === 'source'" class="ws-meta-pill is-lock">
            <Lock :size="11" aria-hidden="true" />
            <span>{{ t("workspace.stage.readonlyBadge") }}</span>
          </span>
          <span v-else-if="activeDiffStats" class="ws-diff-stats">
            <span v-if="activeDiffStats.insertions > 0" class="ws-stat-pill is-add">
              +{{ activeDiffStats.insertions }}
            </span>
            <span v-if="activeDiffStats.deletions > 0" class="ws-stat-pill is-del">
              -{{ activeDiffStats.deletions }}
            </span>
          </span>
        </div>

        <div class="ws-sub-bar-right">
          <template v-if="activeTab.viewKind === 'preview'">
            <button
              type="button"
              class="ws-action-btn"
              data-testid="ws-view-source"
              @click="workspace.openMarkdownSource(activeTab)"
            >
              <Code2 :size="13" aria-hidden="true" />
              <span>{{ t("workspace.stage.viewSource") }}</span>
            </button>
          </template>

          <template v-else-if="activeTab.viewKind === 'source'">
            <button
              v-if="isMarkdownPath(activeTab.path)"
              type="button"
              class="ws-action-btn"
              data-testid="ws-open-preview"
              @click="workspace.openMarkdownPreview(activeTab)"
            >
              <Eye :size="13" aria-hidden="true" />
              <span>{{ t("workspace.stage.openPreview") }}</span>
            </button>
          </template>

          <template v-else-if="activeTab.viewKind === 'diff'">
            <div class="ws-diff-mode-toggle" role="group">
              <button
                type="button"
                class="ws-diff-mode-btn"
                :class="{ 'is-active': diffSideBySide }"
                :aria-pressed="diffSideBySide"
                data-testid="ws-diff-side-by-side"
                @click="diffSideBySide = true"
              >
                {{ t("workspace.stage.diffSideBySide") }}
              </button>
              <button
                type="button"
                class="ws-diff-mode-btn"
                :class="{ 'is-active': !diffSideBySide }"
                :aria-pressed="!diffSideBySide"
                data-testid="ws-diff-inline"
                @click="diffSideBySide = false"
              >
                {{ t("workspace.stage.diffInline") }}
              </button>
            </div>

            <div class="ws-diff-nav">
              <button
                type="button"
                class="ws-icon-action"
                :disabled="hunkTotal === 0"
                :title="t('workspace.stage.diffPrevChange')"
                :aria-label="t('workspace.stage.diffPrevChange')"
                @click="diffViewRef?.previousChange()"
              >
                <ChevronUp :size="14" aria-hidden="true" />
              </button>
              <span class="ws-hunk-counter">
                {{
                  t("workspace.stage.diffHunkCounter", {
                    current: hunkCurrent,
                    total: hunkTotal,
                  })
                }}
              </span>
              <button
                type="button"
                class="ws-icon-action"
                :disabled="hunkTotal === 0"
                :title="t('workspace.stage.diffNextChange')"
                :aria-label="t('workspace.stage.diffNextChange')"
                @click="diffViewRef?.nextChange()"
              >
                <ChevronDown :size="14" aria-hidden="true" />
              </button>
            </div>

            <button
              type="button"
              class="ws-action-btn"
              :disabled="activeTab.diffData?.modifiedExists === false"
              data-testid="ws-diff-view-source"
              @click="workspace.openFile(activeTab.rootId, activeTab.path, { viewKind: 'source' })"
            >
              <FileText :size="13" aria-hidden="true" />
              <span>{{ t("workspace.stage.viewSourceFile") }}</span>
            </button>
          </template>

          <button
            type="button"
            class="ws-icon-action"
            :disabled="activeTab.loading"
            :title="t('workspace.stage.refresh')"
            :aria-label="t('workspace.stage.refresh')"
            data-testid="ws-stage-refresh"
            @click="workspace.refreshTab(activeTab.key)"
          >
            <RefreshCw :class="{ 'ws-spin': activeTab.loading }" :size="14" aria-hidden="true" />
          </button>

          <button
            v-if="showExternalIdeButton"
            type="button"
            class="ws-action-btn"
            data-testid="ws-open-external"
            @click="emitOpenExternal(activeTab)"
          >
            <ExternalLink :size="13" aria-hidden="true" />
            <span>{{ externalIdeLabel || t("workspace.stage.openExternalIde") }}</span>
          </button>
        </div>
      </div>

      <div class="ws-stage-content">
        <div v-if="activeTab.loading" class="ws-stage-state">
          <LoaderCircle class="ws-spin" :size="18" aria-hidden="true" />
          <span>
            {{
              activeTab.viewKind === "diff"
                ? t("workspace.stage.loadingDiff")
                : t("workspace.stage.loadingFile")
            }}
          </span>
        </div>

        <div v-else-if="activeTab.error" class="ws-stage-state is-error">
          <AlertCircle :size="20" aria-hidden="true" />
          <span>
            {{
              activeTab.viewKind === "diff"
                ? t("workspace.stage.loadDiffError")
                : t("workspace.stage.loadFileError")
            }}
          </span>
          <button type="button" class="ws-state-btn" @click="workspace.refreshTab(activeTab.key)">
            {{ t("workspace.sidebar.retry") }}
          </button>
        </div>

        <template v-else-if="activeTab.viewKind === 'diff' && activeTab.diffData">
          <div v-if="activeTab.diffData.isBinary" class="ws-guard-card">
            <FileWarning :size="22" aria-hidden="true" />
            <p class="ws-guard-title">{{ t("workspace.stage.binaryTitle") }}</p>
            <p class="ws-guard-hint">{{ t("workspace.stage.diffBinaryHint") }}</p>
            <button
              v-if="showExternalIdeButton"
              type="button"
              class="ws-state-btn"
              @click="emitOpenExternal(activeTab)"
            >
              <ExternalLink :size="13" aria-hidden="true" />
              <span>{{ externalIdeLabel || t("workspace.stage.openExternalIde") }}</span>
            </button>
          </div>
          <div v-else-if="isDiffBodyTruncatedEmpty" class="ws-guard-card">
            <FileWarning :size="22" aria-hidden="true" />
            <p class="ws-guard-title">{{ t("workspace.stage.truncatedTitle") }}</p>
            <p class="ws-guard-hint">{{ t("workspace.stage.diffTruncatedHint") }}</p>
            <button
              v-if="showExternalIdeButton"
              type="button"
              class="ws-state-btn"
              @click="emitOpenExternal(activeTab)"
            >
              <ExternalLink :size="13" aria-hidden="true" />
              <span>{{ externalIdeLabel || t("workspace.stage.openExternalIde") }}</span>
            </button>
          </div>
          <template v-else>
            <div v-if="activeTab.diffData.truncated" class="ws-truncated-banner">
              <AlertCircle :size="13" aria-hidden="true" />
              <span>{{ t("workspace.stage.diffTruncatedHint") }}</span>
            </div>
            <WorkspaceDiffView
              ref="diffViewRef"
              :original-content="activeTab.diffData.originalContent"
              :modified-content="activeTab.diffData.modifiedContent"
              :language="inferLanguageFromPath(activeTab.path, activeTab.diffData.languageHint)"
              :path="activeTab.path"
              :head-sha="activeHeadSha"
              :root-label="
                workspace.getRootBadgeLabel(activeTab.rootId, t('workspace.sidebar.rootMainBadge'))
              "
              :render-side-by-side="diffSideBySide"
              @hunk-change="onHunkChange"
            />
          </template>
        </template>

        <template v-else-if="activeTab.fileData">
          <div v-if="activeTab.fileData.isBinary" class="ws-guard-card">
            <FileWarning :size="22" aria-hidden="true" />
            <p class="ws-guard-title">{{ t("workspace.stage.binaryTitle") }}</p>
            <p class="ws-guard-hint">
              {{
                t("workspace.stage.binaryHint", {
                  size: formatFileSize(activeTab.fileData.size),
                })
              }}
            </p>
            <button
              v-if="showExternalIdeButton"
              type="button"
              class="ws-state-btn"
              @click="emitOpenExternal(activeTab)"
            >
              <ExternalLink :size="13" aria-hidden="true" />
              <span>{{ externalIdeLabel || t("workspace.stage.openExternalIde") }}</span>
            </button>
          </div>

          <div v-else-if="activeTab.fileData.truncated" class="ws-guard-card">
            <FileWarning :size="22" aria-hidden="true" />
            <p class="ws-guard-title">{{ t("workspace.stage.truncatedTitle") }}</p>
            <p class="ws-guard-hint">
              {{
                t("workspace.stage.truncatedHint", {
                  size: formatFileSize(activeTab.fileData.size),
                })
              }}
            </p>
            <button
              v-if="showExternalIdeButton"
              type="button"
              class="ws-state-btn"
              @click="emitOpenExternal(activeTab)"
            >
              <ExternalLink :size="13" aria-hidden="true" />
              <span>{{ externalIdeLabel || t("workspace.stage.openExternalIde") }}</span>
            </button>
          </div>

          <WorkspaceMarkdownView
            v-else-if="activeTab.viewKind === 'preview'"
            :key="activeTab.key"
            :content="activeTab.fileData.content"
            :path="activeTab.path"
            @navigate-link="onMarkdownLinkNavigate"
          />

          <WorkspaceMonacoEditor
            v-else
            :content="activeTab.fileData.content"
            :language="inferLanguageFromPath(activeTab.path, activeTab.fileData.languageHint)"
            :path="activeTab.path"
            :line="activeTab.target?.line"
            :column="activeTab.target?.column"
          />
        </template>
      </div>

      <footer class="ws-status-bar">
        <div class="ws-status-left">
          <span>{{ statusSummary }}</span>
          <span class="ws-status-sep">·</span>
          <span>
            {{
              t("workspace.stage.statusRoot", {
                root: activeRootLabel,
              })
            }}
          </span>
        </div>
        <div class="ws-status-right">
          <template v-if="activeTab.viewKind === 'diff'">
            <span>
              {{
                t("workspace.stage.statusChanges", {
                  current: hunkCurrent,
                  total: hunkTotal,
                })
              }}
            </span>
          </template>
          <template v-else-if="activeTab.fileData">
            <span>{{ activeTab.fileData.encoding.toUpperCase() }}</span>
            <span class="ws-status-sep">·</span>
            <span>{{ activeTab.fileData.lineEnding.toUpperCase() }}</span>
          </template>
          <span class="ws-status-sep">·</span>
          <span>{{ t("workspace.stage.statusReadonlyMode") }}</span>
        </div>
      </footer>
    </template>

    <div v-else class="ws-stage-empty">
      <div class="ws-stage-empty-icon">
        <FileCode2 :size="28" aria-hidden="true" />
      </div>
      <p class="ws-stage-empty-title">{{ t("workspace.stage.emptyTitle") }}</p>
      <p class="ws-stage-empty-hint">{{ t("workspace.stage.emptyHint") }}</p>
    </div>
  </section>
</template>

<script setup lang="ts">
  import {
    AlertCircle,
    ChevronDown,
    ChevronUp,
    Code2,
    ExternalLink,
    Eye,
    FileCode2,
    FileDiff,
    FileText,
    FileWarning,
    LoaderCircle,
    Lock,
    RefreshCw,
    X,
  } from "@lucide/vue";
  import { computed, ref, watch } from "vue";

  import type {
    WorkspaceExternalOpenPayload,
    WorkspaceMultiRootStore,
    WorkspaceTab,
  } from "./useWorkspaceMultiRoot";
  import WorkspaceDiffView from "./WorkspaceDiffView.vue";
  import { useWorkspaceText } from "./workspaceI18n";
  import WorkspaceMarkdownView from "./WorkspaceMarkdownView.vue";
  import WorkspaceMonacoEditor from "./WorkspaceMonacoEditor.vue";
  import {
    fileParentDir,
    formatFileSize,
    inferLanguageFromPath,
    isMarkdownPath,
    normalizeRelativePath,
  } from "./workspacePaths";

  const props = withDefaults(
    defineProps<{
      workspace: WorkspaceMultiRootStore;
      showExternalIdeButton?: boolean;
      externalIdeLabel?: string;
    }>(),
    {
      showExternalIdeButton: false,
      externalIdeLabel: "",
    },
  );

  const emit = defineEmits<{
    (e: "open-external", payload: WorkspaceExternalOpenPayload): void;
  }>();

  const t = useWorkspaceText();
  const diffSideBySide = ref(true);
  const hunkCurrent = ref(0);
  const hunkTotal = ref(0);
  const diffViewRef = ref<InstanceType<typeof WorkspaceDiffView> | null>(null);

  const activeTab = computed(() => props.workspace.activeTab.value);

  const activeRoot = computed(() =>
    activeTab.value ? props.workspace.rootById.value.get(activeTab.value.rootId) : undefined,
  );

  const activeRootKind = computed(() => activeRoot.value?.kind ?? "main");

  const activeRootLabel = computed(() => {
    if (!activeTab.value) {
      return "";
    }
    return (
      activeRoot.value?.label ||
      props.workspace.getRootBadgeLabel(
        activeTab.value.rootId,
        t("workspace.sidebar.rootMainBadge"),
      )
    );
  });

  const activeRootChipText = computed(() => {
    if (!activeTab.value) {
      return "";
    }
    const mainBadge = t("workspace.sidebar.rootMainBadge");
    if (activeRootKind.value === "worktree") {
      return `${t("workspace.sidebar.rootWorktreeBadge")} · ${props.workspace.getRootBadgeLabel(activeTab.value.rootId, mainBadge)}`;
    }
    return mainBadge;
  });

  const activeHeadSha = computed(() => {
    if (!activeTab.value) {
      return null;
    }
    return props.workspace.changesByRootId.value.get(activeTab.value.rootId)?.headSha ?? null;
  });

  const isDiffBodyTruncatedEmpty = computed(() => {
    const data = activeTab.value?.diffData;
    return Boolean(
      data &&
      data.truncated &&
      data.originalContent === "" &&
      data.modifiedContent === "" &&
      (data.originalExists || data.modifiedExists),
    );
  });

  const activeDiffStats = computed(() => {
    const tab = activeTab.value;
    if (!tab || tab.viewKind !== "diff") {
      return null;
    }
    const group = props.workspace.changesByRootId.value.get(tab.rootId);
    const file = group?.files.find((item) => normalizeRelativePath(item.path) === tab.path);
    if (!file) {
      return null;
    }
    return {
      insertions: file.insertions ?? 0,
      deletions: file.deletions ?? 0,
    };
  });

  const statusSummary = computed(() => {
    const tab = activeTab.value;
    if (!tab) {
      return "";
    }
    if (tab.viewKind === "preview") {
      return t("workspace.stage.statusPreview");
    }
    if (tab.viewKind === "diff") {
      return t("workspace.stage.statusDiff");
    }
    return t("workspace.stage.statusSource");
  });

  function tabLabel(tab: WorkspaceTab): string {
    if (tab.viewKind === "preview") {
      return t("workspace.stage.tabPreviewPrefix", { name: tab.name });
    }
    if (tab.viewKind === "diff") {
      return t("workspace.stage.tabDiffSuffix", { name: tab.name });
    }
    return tab.name;
  }

  function onHunkChange(payload: { current: number; total: number }): void {
    hunkCurrent.value = payload.current;
    hunkTotal.value = payload.total;
  }

  function emitOpenExternal(tab: WorkspaceTab): void {
    const payload = props.workspace.buildExternalOpenPayload(tab);
    if (tab.viewKind === "diff" && tab.diffData && !tab.diffData.modifiedExists) {
      emit("open-external", {
        rootId: payload.rootId,
        channelId: payload.channelId,
        path: "",
      });
      return;
    }
    emit("open-external", payload);
  }

  function onMarkdownLinkNavigate(href: string): void {
    const tab = activeTab.value;
    if (!tab) {
      return;
    }
    const cleanHref = href.split("#", 1)[0].split("?", 1)[0];
    if (!cleanHref || /^[a-z]+:/i.test(cleanHref)) {
      return;
    }
    const baseDir = fileParentDir(tab.path);
    const joined = baseDir ? `${baseDir}/${cleanHref}` : cleanHref;
    const segments: string[] = [];
    for (const part of joined.replace(/\\/g, "/").split("/")) {
      if (!part || part === ".") {
        continue;
      }
      if (part === "..") {
        if (segments.length === 0) {
          return;
        }
        segments.pop();
      } else {
        segments.push(part);
      }
    }
    if (segments.length > 0) {
      props.workspace.openFile(tab.rootId, segments.join("/"));
    }
  }

  watch(
    () => activeTab.value?.key,
    () => {
      hunkCurrent.value = 0;
      hunkTotal.value = 0;
    },
  );
</script>

<style scoped>
  .ws-stage {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    height: 100%;
    overflow: hidden;
    background: hsl(var(--card));
    color: hsl(var(--foreground));
  }

  .ws-tab-bar {
    display: flex;
    align-items: stretch;
    flex-shrink: 0;
    height: 50px;
    border-bottom: 1px solid hsl(var(--border));
    background: hsl(var(--card));
    overflow-x: auto;
    scrollbar-width: none;
  }

  .ws-tab-bar::-webkit-scrollbar {
    display: none;
  }

  .ws-tab-strip {
    display: flex;
    align-items: stretch;
    min-width: 0;
  }

  .ws-tab {
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
    max-width: 280px;
    padding: 0 10px 0 14px;
    border-right: 1px solid hsl(var(--border) / 0.65);
    border-bottom: 2px solid transparent;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
    white-space: nowrap;
    cursor: pointer;
    user-select: none;
    transition:
      color 120ms ease,
      background-color 120ms ease;
  }

  .ws-tab:hover {
    color: hsl(var(--foreground));
    background: hsl(var(--foreground) / 0.03);
  }

  .ws-tab.is-active {
    border-bottom-color: hsl(var(--primary));
    color: hsl(var(--foreground));
    font-weight: 500;
  }

  .ws-tab:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -2px;
  }

  .ws-tab-icon {
    flex-shrink: 0;
    color: hsl(var(--muted-foreground));
  }

  .ws-tab.is-active .ws-tab-icon {
    color: hsl(var(--primary));
  }

  .ws-tab-label {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .ws-tab-root-pill {
    flex-shrink: 0;
    padding: 0 5px;
    border-radius: var(--radius-xs);
    background: hsl(var(--muted));
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: 1.5;
    font-weight: 400;
  }

  .ws-tab-close {
    display: grid;
    place-items: center;
    flex-shrink: 0;
    width: 20px;
    height: 20px;
    margin-left: 2px;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--muted-foreground));
  }

  .ws-tab-close:hover {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .ws-sub-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-shrink: 0;
    height: 42px;
    padding: 0 14px;
    border-bottom: 1px solid hsl(var(--border));
    background: hsl(var(--background) / 0.45);
  }

  .ws-sub-bar-left {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .ws-root-chip {
    flex-shrink: 0;
    padding: 1px 6px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--muted));
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: 1.45;
    font-weight: 500;
  }

  .ws-root-chip[data-kind="worktree"] {
    border-color: hsl(var(--primary) / 0.25);
    background: hsl(var(--primary) / 0.1);
    color: hsl(var(--primary));
  }

  .ws-breadcrumb {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 500;
  }

  .ws-meta-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
    padding: 1px 6px;
    border-radius: var(--radius-xs);
    background: hsl(var(--muted));
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: 1.45;
  }

  .ws-diff-stats {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .ws-stat-pill {
    padding: 1px 5px;
    border-radius: var(--radius-xs);
    font-size: var(--font-size-micro);
    line-height: 1.4;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }

  .ws-stat-pill.is-add {
    background: hsl(var(--success) / 0.14);
    color: hsl(var(--success));
  }

  .ws-stat-pill.is-del {
    background: hsl(var(--destructive) / 0.12);
    color: hsl(var(--destructive));
  }

  .ws-sub-bar-right {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .ws-action-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 28px;
    padding: 0 9px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: 1;
    font-weight: 500;
    white-space: nowrap;
  }

  .ws-action-btn:hover:not(:disabled) {
    background: hsl(var(--muted));
  }

  .ws-icon-action {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 28px;
    height: 28px;
    border: 1px solid transparent;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--muted-foreground));
  }

  .ws-icon-action:hover:not(:disabled) {
    border-color: hsl(var(--border));
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .ws-icon-action:disabled {
    opacity: 0.4;
  }

  .ws-diff-mode-toggle {
    display: inline-flex;
    align-items: center;
    padding: 2px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--muted));
  }

  .ws-diff-mode-btn {
    height: 22px;
    padding: 0 8px;
    border: 0;
    border-radius: 3px;
    background: transparent;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: 1;
    font-weight: 500;
  }

  .ws-diff-mode-btn.is-active {
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    box-shadow: var(--shadow-sm);
  }

  .ws-diff-nav {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
  }

  .ws-diff-nav .ws-icon-action {
    width: 24px;
    height: 26px;
    border: 0;
  }

  .ws-hunk-counter {
    min-width: 34px;
    text-align: center;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    font-variant-numeric: tabular-nums;
  }

  .ws-stage-content {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }

  .ws-stage-state,
  .ws-stage-empty {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    padding: 32px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-body);
    text-align: center;
  }

  .ws-stage-state.is-error {
    color: hsl(var(--destructive));
  }

  .ws-stage-empty-icon {
    display: grid;
    place-items: center;
    width: 52px;
    height: 52px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-lg);
    background: hsl(var(--muted) / 0.45);
    color: hsl(var(--muted-foreground));
  }

  .ws-stage-empty-title {
    margin: 0;
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    font-weight: 600;
  }

  .ws-stage-empty-hint {
    margin: 0;
    max-width: 360px;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .ws-guard-card {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    margin: auto;
    max-width: 440px;
    padding: 28px 32px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-md);
    background: hsl(var(--background) / 0.5);
    color: hsl(var(--muted-foreground));
    text-align: center;
  }

  .ws-guard-title {
    margin: 0;
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    font-weight: 600;
  }

  .ws-guard-hint {
    margin: 0;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .ws-state-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 30px;
    padding: 0 12px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .ws-state-btn:hover {
    background: hsl(var(--muted));
  }

  .ws-truncated-banner {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
    padding: 6px 14px;
    border-bottom: 1px solid hsl(var(--warning) / 0.25);
    background: hsl(var(--warning) / 0.08);
    color: hsl(var(--warning));
    font-size: var(--font-size-caption);
  }

  .ws-status-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-shrink: 0;
    height: 28px;
    padding: 0 14px;
    border-top: 1px solid hsl(var(--border));
    background: hsl(var(--background) / 0.45);
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: 1;
    font-variant-numeric: tabular-nums;
  }

  .ws-status-left,
  .ws-status-right {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    white-space: nowrap;
  }

  .ws-status-sep {
    opacity: 0.55;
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
