<template>
  <section class="ws-stage" :aria-label="t('workspace.sidebar.title')">
    <header class="ws-tab-bar">
      <div class="ws-tab-strip" role="tablist">
        <div
          v-for="(tab, tabIndex) in workspace.tabs.value"
          :key="tab.key"
          class="ws-tab"
          :class="{ 'is-active': tab.key === workspace.activeTabKey.value }"
          role="tab"
          :aria-selected="tab.key === workspace.activeTabKey.value"
          :data-tab-key="tab.key"
          :data-view-kind="tab.viewKind"
          :title="tabTitle(tab)"
          tabindex="0"
          @click="workspace.selectTab(tab.key)"
          @auxclick.middle.prevent="workspace.closeTab(tab.key)"
          @contextmenu="onTabContextMenu($event, tab, tabIndex)"
          @keydown="onTabKeydown($event, tab, tabIndex)"
        >
          <Eye
            v-if="tab.viewKind === 'preview'"
            class="ws-tab-icon"
            :size="14"
            aria-hidden="true"
          />
          <FileDiff
            v-else-if="
              tab.viewKind === 'diff' ||
              tab.viewKind === 'commit-diff' ||
              tab.viewKind === 'commit-compare-diff' ||
              tab.viewKind === 'stash-diff'
            "
            class="ws-tab-icon"
            :size="14"
            aria-hidden="true"
          />
          <History
            v-else-if="tab.viewKind === 'commit-file'"
            class="ws-tab-icon"
            :size="14"
            aria-hidden="true"
          />
          <GitBranch
            v-else-if="tab.viewKind === 'git-graph'"
            class="ws-tab-icon"
            :size="14"
            aria-hidden="true"
          />
          <FileText v-else class="ws-tab-icon" :size="14" aria-hidden="true" />

          <span class="ws-tab-label">{{ tabLabel(tab) }}</span>

          <span
            v-if="workspace.needsRootDisambiguation(tab)"
            class="status-badge status-badge-sm ws-tab-root-pill"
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

      <div class="ws-tab-actions">
        <template v-if="hasActiveTabContentActions && activeTab">
          <button
            v-if="activeTab.viewKind === 'preview'"
            type="button"
            class="ws-icon-action"
            :disabled="Boolean(activeTab.error)"
            :title="t('workspace.stage.viewSource')"
            :aria-label="t('workspace.stage.viewSource')"
            data-testid="ws-view-source"
            @click="workspace.openMarkdownSource(activeTab)"
          >
            <Code2 :size="14" aria-hidden="true" />
          </button>

          <button
            v-else-if="activeTab.viewKind === 'source' && isPreviewablePath(activeTab.path)"
            type="button"
            class="ws-icon-action"
            :disabled="Boolean(activeTab.error)"
            :title="t('workspace.stage.openPreview')"
            :aria-label="t('workspace.stage.openPreview')"
            data-testid="ws-open-preview"
            @click="workspace.openMarkdownPreview(activeTab)"
          >
            <Eye :size="14" aria-hidden="true" />
          </button>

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
            class="ws-icon-action"
            :disabled="Boolean(activeTab.error)"
            :title="externalIdeLabel || t('workspace.stage.openExternalIde')"
            :aria-label="externalIdeLabel || t('workspace.stage.openExternalIde')"
            data-testid="ws-open-external"
            @click="emitOpenExternal(activeTab)"
          >
            <ExternalLink :size="14" aria-hidden="true" />
          </button>

          <span
            class="ws-tab-actions-divider"
            data-testid="ws-tab-actions-divider"
            aria-hidden="true"
          />
        </template>

        <button
          type="button"
          class="ws-icon-action ws-git-graph-trigger"
          :class="{ 'is-active': isGitGraphTabActive }"
          :aria-pressed="isGitGraphTabActive"
          :title="t('workspace.gitGraph.openTooltip')"
          :aria-label="t('workspace.gitGraph.openTooltip')"
          data-testid="ws-open-git-graph"
          @click="workspace.openGitGraph()"
        >
          <GitBranch :size="14" aria-hidden="true" />
        </button>
      </div>
    </header>

    <WorkspaceGitGraphView
      v-if="hasGitGraphTab"
      v-show="isGitGraphTabActive"
      :workspace="workspace"
      :show-external-ide-button="showExternalIdeButton"
      :can-quote-to-chat="canQuoteToChat"
      :can-create-worktree-channel="canCreateWorktreeChannel"
      :external-ide-label="externalIdeLabel"
      @open-external="emit('open-external', $event)"
      @quote-commit="emit('quote-commit', $event)"
      @switch-channel="emit('switch-channel', $event)"
      @create-worktree-channel="emit('create-worktree-channel', $event)"
    />

    <template v-if="activeTab && !isGitGraphTabActive">
      <div v-if="isActiveDiffTab" class="ws-sub-bar">
        <div class="ws-sub-bar-left">
          <template v-if="activeTab.viewKind === 'commit-diff'">
            <span
              class="ws-commit-diff-chip"
              data-testid="ws-commit-diff-meta"
              :title="activeCommitDiffRangeTitle"
            >
              <span v-if="activeTab.commitDiffData?.status" class="ws-commit-diff-status">
                {{ formatStatusLetter(activeTab.commitDiffData.status) }}
              </span>
              <span>{{ activeCommitDiffRangeText }}</span>
            </span>
            <span
              v-if="activeTab.commitDiffData?.oldPath"
              class="ws-commit-diff-rename"
              :title="
                t('workspace.gitGraph.commitDiffRenameLabel', {
                  oldPath: activeTab.commitDiffData.oldPath,
                  path: activeTab.commitDiffData.path,
                })
              "
            >
              {{
                t("workspace.gitGraph.commitDiffRenameLabel", {
                  oldPath: activeTab.commitDiffData.oldPath,
                  path: activeTab.commitDiffData.path,
                })
              }}
            </span>
          </template>
          <template v-else-if="activeTab.viewKind === 'commit-compare-diff'">
            <span
              class="ws-commit-diff-chip"
              data-testid="ws-compare-diff-meta"
              :title="activeCompareDiffRangeTitle"
            >
              <span v-if="activeTab.compareDiffData?.status" class="ws-commit-diff-status">
                {{ formatStatusLetter(activeTab.compareDiffData.status) }}
              </span>
              <span>{{ activeCompareDiffRangeText }}</span>
            </span>
            <span
              v-if="activeTab.compareDiffData?.oldPath"
              class="ws-commit-diff-rename"
              :title="
                t('workspace.gitGraph.commitDiffRenameLabel', {
                  oldPath: activeTab.compareDiffData.oldPath,
                  path: activeTab.compareDiffData.path,
                })
              "
            >
              {{
                t("workspace.gitGraph.commitDiffRenameLabel", {
                  oldPath: activeTab.compareDiffData.oldPath,
                  path: activeTab.compareDiffData.path,
                })
              }}
            </span>
          </template>
          <template v-else-if="activeTab.viewKind === 'stash-diff'">
            <span
              class="ws-commit-diff-chip"
              data-testid="ws-stash-diff-meta"
              :title="activeStashDiffRangeTitle"
            >
              <span v-if="activeTab.stashDiffData?.status" class="ws-commit-diff-status">
                {{ formatStatusLetter(activeTab.stashDiffData.status) }}
              </span>
              <span>{{ activeStashDiffRangeText }}</span>
            </span>
            <span
              v-if="activeTab.stashDiffData?.oldPath"
              class="ws-commit-diff-rename"
              :title="
                t('workspace.gitGraph.commitDiffRenameLabel', {
                  oldPath: activeTab.stashDiffData.oldPath,
                  path: activeTab.stashDiffData.path,
                })
              "
            >
              {{
                t("workspace.gitGraph.commitDiffRenameLabel", {
                  oldPath: activeTab.stashDiffData.oldPath,
                  path: activeTab.stashDiffData.path,
                })
              }}
            </span>
          </template>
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
            class="ws-icon-action"
            :disabled="activeDiffData?.modifiedExists === false"
            :title="t('workspace.stage.viewSourceFile')"
            :aria-label="t('workspace.stage.viewSourceFile')"
            data-testid="ws-diff-view-source"
            @click="workspace.openFile(activeTab.rootId, activeTab.path, { viewKind: 'source' })"
          >
            <FileText :size="14" aria-hidden="true" />
          </button>
        </div>
      </div>

      <div
        v-else-if="activeTab.viewKind === 'commit-file'"
        class="ws-sub-bar"
        data-testid="ws-commit-file-subbar"
      >
        <div class="ws-sub-bar-left">
          <span
            class="ws-commit-diff-chip"
            data-testid="ws-commit-file-meta"
            :title="activeTab.commitSha || ''"
          >
            {{
              t("workspace.gitGraph.commitFileSnapshotBadge", {
                sha: activeTab.commitShortSha || activeTab.commitSha?.slice(0, 8) || "",
              })
            }}
          </span>
          <span class="ws-commit-diff-rename" :title="activeTab.path">
            {{ activeTab.path }}
          </span>
        </div>

        <div class="ws-sub-bar-right">
          <button
            type="button"
            class="ws-icon-action"
            :title="t('workspace.gitGraph.fileMenuViewWorkingFile')"
            :aria-label="t('workspace.gitGraph.fileMenuViewWorkingFile')"
            data-testid="ws-commit-file-view-working"
            @click="workspace.openFile(activeTab.rootId, activeTab.path, { viewKind: 'source' })"
          >
            <FileText :size="14" aria-hidden="true" />
          </button>
        </div>
      </div>

      <div class="ws-stage-content">
        <div v-if="activeTab.loading" class="ws-stage-state">
          <LoaderCircle class="ws-spin" :size="18" aria-hidden="true" />
          <span>
            {{
              isActiveDiffTab ? t("workspace.stage.loadingDiff") : t("workspace.stage.loadingFile")
            }}
          </span>
        </div>

        <div
          v-else-if="activeTab.error"
          class="ws-stage-state is-error"
          data-testid="ws-stage-error"
        >
          <AlertCircle :size="20" aria-hidden="true" />
          <span>
            {{
              isActiveDiffTab
                ? t("workspace.stage.loadDiffError")
                : isActiveTabNotFoundError
                  ? t("workspace.stage.fileNotFoundError")
                  : t("workspace.stage.loadFileError")
            }}
          </span>
          <p
            v-if="isActiveTabNotFoundError"
            class="ws-error-path"
            data-testid="ws-stage-error-path"
          >
            {{ activeTab.path }}
          </p>
          <div class="ws-error-actions">
            <button
              v-if="isActiveTabNotFoundError"
              type="button"
              class="ws-state-btn"
              data-testid="ws-stage-error-close"
              @click="workspace.closeTab(activeTab.key)"
            >
              {{ t("workspace.stage.closeCurrentTab") }}
            </button>
            <button type="button" class="ws-state-btn" @click="workspace.refreshTab(activeTab.key)">
              {{ t("workspace.sidebar.retry") }}
            </button>
          </div>
        </div>

        <template v-else-if="isActiveDiffTab && activeDiffData">
          <div v-if="activeDiffData.isBinary" class="ws-guard-card">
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
            <div v-if="activeDiffData.truncated" class="ws-truncated-banner">
              <AlertCircle :size="13" aria-hidden="true" />
              <span>{{ t("workspace.stage.diffTruncatedHint") }}</span>
            </div>
            <WorkspaceDiffView
              ref="diffViewRef"
              :original-content="activeDiffData.originalContent"
              :modified-content="activeDiffData.modifiedContent"
              :cache-key="activeTab.key"
              :language="inferLanguageFromPath(activeTab.path, activeDiffData.languageHint)"
              :path="activeTab.path"
              :head-sha="activeHeadSha"
              :original-label="activeDiffOriginalLabel"
              :modified-label="activeDiffModifiedLabel"
              :root-label="
                workspace.getRootBadgeLabel(activeTab.rootId, t('workspace.sidebar.rootMainBadge'))
              "
              :render-side-by-side="diffSideBySide"
              :modified-exists="activeDiffData.modifiedExists"
              :can-quote-to-chat="canQuoteToChat"
              :can-open-external-ide="canOpenExternalIdeForTab(activeTab)"
              :external-ide-label="externalIdeLabel"
              @hunk-change="onHunkChange"
              @quote-location="emit('quote-path', $event)"
              @open-external-at-line="emitOpenExternalAtLine(activeTab, $event)"
            />
          </template>
        </template>

        <template v-else-if="activeFileData">
          <div v-if="isInlineImagePreview" class="ws-image-stage" data-testid="ws-image-preview">
            <div v-if="imageLoadError || !activeImageUrl" class="ws-guard-card">
              <FileWarning :size="22" aria-hidden="true" />
              <p class="ws-guard-title">{{ t("workspace.stage.imageLoadError") }}</p>
              <p class="ws-guard-hint">{{ t("workspace.stage.imageLoadErrorHint") }}</p>
              <div class="ws-guard-actions">
                <button
                  type="button"
                  class="ws-state-btn"
                  @click="workspace.refreshTab(activeTab.key)"
                >
                  {{ t("workspace.sidebar.retry") }}
                </button>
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
            </div>
            <div v-else class="ws-image-frame">
              <img
                :src="activeImageUrl"
                :alt="activeTab.name"
                class="ws-image-preview"
                @load="onImageLoad"
                @error="onImageError"
              />
            </div>
          </div>

          <div v-else-if="activeFileData.isBinary" class="ws-guard-card">
            <FileWarning :size="22" aria-hidden="true" />
            <p class="ws-guard-title">{{ t("workspace.stage.binaryTitle") }}</p>
            <p class="ws-guard-hint">
              {{
                t("workspace.stage.binaryHint", {
                  size: formatFileSize(activeFileData.size),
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

          <div v-else-if="activeFileData.truncated" class="ws-guard-card">
            <FileWarning :size="22" aria-hidden="true" />
            <p class="ws-guard-title">{{ t("workspace.stage.truncatedTitle") }}</p>
            <p class="ws-guard-hint">
              {{
                t("workspace.stage.truncatedHint", {
                  size: formatFileSize(activeFileData.size),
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
            :cache-key="activeTab.key"
            :content="activeFileData.content"
            :path="activeTab.path"
            :room-id="workspace.roomId.value"
            :root-id="activeTab.rootId"
            :can-view-source="!activeTab.error"
            :can-refresh="!activeTab.loading"
            :can-open-local-actions="effectiveCanOpenLocalActions"
            :external-ide-label="externalIdeLabel"
            @navigate-link="onMarkdownLinkNavigate"
            @preview-image="emit('preview-image', $event)"
            @view-source="workspace.openMarkdownSource(activeTab)"
            @refresh="workspace.refreshTab(activeTab.key)"
            @open-external="emitOpenExternal(activeTab)"
          />

          <WorkspaceMonacoEditor
            v-else
            :cache-key="activeTab.key"
            :content="activeFileData.content"
            :language="inferLanguageFromPath(activeTab.path, activeFileData.languageHint)"
            :path="activeTab.path"
            :line="activeTab.target?.line"
            :column="activeTab.target?.column"
            :can-quote-to-chat="canQuoteToChat"
            :can-open-external-ide="canOpenExternalIdeForTab(activeTab)"
            :external-ide-label="externalIdeLabel"
            @quote-location="emit('quote-path', $event)"
            @open-external-at-line="emitOpenExternalAtLine(activeTab, $event)"
          />
        </template>
      </div>

      <footer class="ws-status-bar">
        <div class="ws-status-left" data-testid="ws-status-language">
          <span>{{ activeLanguageLabel }}</span>
        </div>
        <div class="ws-status-right">
          <template v-if="isActiveDiffTab">
            <span>
              {{
                t("workspace.stage.statusChanges", {
                  current: hunkCurrent,
                  total: hunkTotal,
                })
              }}
            </span>
          </template>
          <template v-else-if="isInlineImagePreview && activeFileData">
            <template v-if="imageNaturalSize">
              <span>{{ imageNaturalSize.width }} × {{ imageNaturalSize.height }}</span>
              <span class="ws-status-sep">·</span>
            </template>
            <span>{{ formatFileSize(activeFileData.size) }}</span>
          </template>
          <template v-else-if="activeFileData">
            <span>{{ activeFileData.encoding.toUpperCase() }}</span>
            <span class="ws-status-sep">·</span>
            <span>{{ activeFileData.lineEnding.toUpperCase() }}</span>
          </template>
          <span v-if="hasStatusRightMeta" class="ws-status-sep">·</span>
          <span>{{ t("workspace.stage.statusReadonlyMode") }}</span>
        </div>
      </footer>
    </template>

    <div v-else-if="!activeTab" class="ws-stage-empty">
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
    GitBranch,
    History,
    LoaderCircle,
    RefreshCw,
    X,
  } from "@lucide/vue";
  import { computed, ref, watch } from "vue";

  import { openContextMenuFromEvent, openContextMenuFromKeyboard } from "@/services/contextMenu";
  import { buildWorkspaceRawUrl } from "@/services/workspaceFilesApi";
  import { isWorkspaceFileNotFoundError } from "./resolveWorkspaceFileLink";
  import type {
    WorkspaceExternalOpenPayload,
    WorkspaceMultiRootStore,
    WorkspaceTab,
  } from "./useWorkspaceMultiRoot";
  import {
    buildWorkspaceTabContextMenuItems,
    copyWorkspaceText,
    workspaceNormalizedPath,
    type WorkspaceLocalTargetPayload,
  } from "./workspaceContextMenu";
  import WorkspaceDiffView from "./WorkspaceDiffView.vue";
  import WorkspaceGitGraphView from "./WorkspaceGitGraphView.vue";
  import { useWorkspaceText } from "./workspaceI18n";
  import WorkspaceMarkdownView from "./WorkspaceMarkdownView.vue";
  import WorkspaceMonacoEditor from "./WorkspaceMonacoEditor.vue";
  import {
    formatFileSize,
    formatLanguageLabel,
    formatStatusLetter,
    inferLanguageFromPath,
    isImagePath,
    isPreviewablePath,
    isSvgPath,
    normalizeRelativePath,
    parseMarkdownLineFragment,
    resolveRelativeAssetPath,
  } from "./workspacePaths";

  const props = withDefaults(
    defineProps<{
      workspace: WorkspaceMultiRootStore;
      showExternalIdeButton?: boolean;
      canOpenLocalActions?: boolean;
      canQuoteToChat?: boolean;
      canCreateWorktreeChannel?: boolean;
      externalIdeLabel?: string;
    }>(),
    {
      showExternalIdeButton: false,
      canOpenLocalActions: undefined,
      canQuoteToChat: true,
      canCreateWorktreeChannel: false,
      externalIdeLabel: "",
    },
  );

  const emit = defineEmits<{
    (e: "open-external", payload: WorkspaceExternalOpenPayload): void;
    (e: "open-explorer", payload: WorkspaceLocalTargetPayload): void;
    (e: "quote-path", path: string): void;
    (e: "quote-commit", text: string): void;
    (e: "switch-channel", channelId: string): void;
    (e: "create-worktree-channel", payload: { baseBranch: string }): void;
    (e: "preview-image", payload: { src: string; alt: string }): void;
  }>();

  const effectiveCanOpenLocalActions = computed(
    () => props.canOpenLocalActions ?? props.showExternalIdeButton,
  );

  const t = useWorkspaceText();
  const diffSideBySide = ref(true);
  const hunkCurrent = ref(0);
  const hunkTotal = ref(0);
  const diffViewRef = ref<InstanceType<typeof WorkspaceDiffView> | null>(null);
  const imageNaturalSize = ref<{ width: number; height: number } | null>(null);
  const imageLoadError = ref(false);

  const activeTab = computed(() => props.workspace.activeTab.value);
  const hasGitGraphTab = computed(() =>
    props.workspace.tabs.value.some((tab) => tab.viewKind === "git-graph"),
  );
  const isGitGraphTabActive = computed(() => activeTab.value?.viewKind === "git-graph");
  const isActiveDiffTab = computed(
    () =>
      activeTab.value?.viewKind === "diff" ||
      activeTab.value?.viewKind === "commit-diff" ||
      activeTab.value?.viewKind === "commit-compare-diff" ||
      activeTab.value?.viewKind === "stash-diff",
  );
  const activeDiffData = computed(() => {
    const tab = activeTab.value;
    if (!tab) {
      return null;
    }
    if (tab.viewKind === "commit-diff") {
      return tab.commitDiffData;
    }
    if (tab.viewKind === "commit-compare-diff") {
      return tab.compareDiffData ?? null;
    }
    if (tab.viewKind === "stash-diff") {
      return tab.stashDiffData ?? null;
    }
    if (tab.viewKind === "diff") {
      return tab.diffData;
    }
    return null;
  });
  const activeFileData = computed(() => {
    const tab = activeTab.value;
    if (!tab) {
      return null;
    }
    if (tab.viewKind === "commit-file") {
      return tab.commitFileData ?? null;
    }
    return tab.fileData;
  });
  const activeDiffOriginalLabel = computed(() => {
    const tab = activeTab.value;
    if (!tab) {
      return undefined;
    }
    if (tab.viewKind === "commit-diff" && tab.commitDiffData) {
      const parentSha = tab.commitDiffData.parentSha;
      return parentSha
        ? t("workspace.gitGraph.diffParentLabel", { sha: parentSha.slice(0, 8) })
        : t("workspace.gitGraph.diffRootEmptyLabel");
    }
    if (tab.viewKind === "commit-compare-diff") {
      const baseShort =
        tab.compareBaseShortSha ||
        tab.compareDiffData?.baseSha.slice(0, 8) ||
        tab.compareBaseSha?.slice(0, 8) ||
        "";
      return baseShort
        ? t("workspace.gitGraph.compareDiffBaseLabel", { sha: baseShort })
        : undefined;
    }
    if (tab.viewKind === "stash-diff") {
      const parentShort = tab.stashDiffData?.parentSha.slice(0, 8) || "";
      return parentShort
        ? t("workspace.gitGraph.stashDiffBaseLabel", { sha: parentShort })
        : undefined;
    }
    return undefined;
  });
  const activeDiffModifiedLabel = computed(() => {
    const tab = activeTab.value;
    if (!tab) {
      return undefined;
    }
    if (tab.viewKind === "commit-diff" && tab.commitDiffData) {
      const shortSha = tab.commitShortSha || tab.commitDiffData.sha.slice(0, 8);
      return t("workspace.gitGraph.diffCommitLabel", { sha: shortSha });
    }
    if (tab.viewKind === "commit-compare-diff") {
      if (tab.compareHeadIsWorking || tab.compareDiffData?.headIsWorking) {
        return t("workspace.gitGraph.compareDiffWorkingLabel");
      }
      const headShort =
        tab.compareHeadShortSha ||
        tab.compareDiffData?.headSha?.slice(0, 8) ||
        tab.compareHeadSha?.slice(0, 8) ||
        "";
      return headShort
        ? t("workspace.gitGraph.compareDiffHeadLabel", { sha: headShort })
        : undefined;
    }
    if (tab.viewKind === "stash-diff") {
      return (
        tab.stashSelector ||
        tab.stashDiffData?.selector ||
        (tab.stashIndex !== undefined ? `stash@{${tab.stashIndex}}` : undefined)
      );
    }
    return undefined;
  });
  const activeCommitDiffRangeText = computed(() => {
    const tab = activeTab.value;
    if (!tab || tab.viewKind !== "commit-diff") {
      return "";
    }
    const commitShort = tab.commitShortSha || tab.commitSha?.slice(0, 8) || "";
    const data = tab.commitDiffData;
    if (!data) {
      return commitShort;
    }
    if (!data.parentSha) {
      return `${t("workspace.gitGraph.diffRootEmptyLabel")} → ${commitShort}`;
    }
    return `${data.parentSha.slice(0, 8)} → ${commitShort}`;
  });
  const activeCommitDiffRangeTitle = computed(() => {
    const tab = activeTab.value;
    if (!tab || tab.viewKind !== "commit-diff") {
      return "";
    }
    const data = tab.commitDiffData;
    if (!data) {
      return tab.commitSha ?? "";
    }
    return data.parentSha ? `${data.parentSha} → ${data.sha}` : data.sha;
  });
  const activeCompareDiffRangeText = computed(() => {
    const tab = activeTab.value;
    if (!tab || tab.viewKind !== "commit-compare-diff") {
      return "";
    }
    const baseShort =
      tab.compareBaseShortSha ||
      tab.compareDiffData?.baseSha.slice(0, 8) ||
      tab.compareBaseSha?.slice(0, 8) ||
      "";
    const headLabel =
      tab.compareHeadIsWorking || tab.compareDiffData?.headIsWorking
        ? t("workspace.gitGraph.compareDiffWorkingLabel")
        : tab.compareHeadShortSha ||
          tab.compareDiffData?.headSha?.slice(0, 8) ||
          tab.compareHeadSha?.slice(0, 8) ||
          "";
    return `${baseShort} → ${headLabel}`;
  });
  const activeCompareDiffRangeTitle = computed(() => {
    const tab = activeTab.value;
    if (!tab || tab.viewKind !== "commit-compare-diff") {
      return "";
    }
    const baseFull = tab.compareDiffData?.baseSha ?? tab.compareBaseSha ?? "";
    const headFull =
      tab.compareHeadIsWorking || tab.compareDiffData?.headIsWorking
        ? t("workspace.gitGraph.compareDiffWorkingLabel")
        : (tab.compareDiffData?.headSha ?? tab.compareHeadSha ?? "");
    return `${baseFull} → ${headFull}`;
  });
  const activeStashDiffRangeText = computed(() => {
    const tab = activeTab.value;
    if (!tab || tab.viewKind !== "stash-diff") {
      return "";
    }
    const selector =
      tab.stashSelector ||
      tab.stashDiffData?.selector ||
      (tab.stashIndex !== undefined ? `stash@{${tab.stashIndex}}` : "");
    const parentShort = tab.stashDiffData?.parentSha.slice(0, 8) || "";
    return parentShort ? `${parentShort} → ${selector}` : selector;
  });
  const activeStashDiffRangeTitle = computed(() => {
    const tab = activeTab.value;
    if (!tab || tab.viewKind !== "stash-diff") {
      return "";
    }
    const selector =
      tab.stashSelector ||
      tab.stashDiffData?.selector ||
      (tab.stashIndex !== undefined ? `stash@{${tab.stashIndex}}` : "");
    const parentFull = tab.stashDiffData?.parentSha ?? "";
    return parentFull ? `${parentFull} → ${selector}` : selector;
  });
  const hasActiveTabContentActions = computed(
    () => activeTab.value !== null && activeTab.value.viewKind !== "git-graph",
  );

  const isActiveTabNotFoundError = computed(
    () =>
      activeTab.value !== null &&
      !isActiveDiffTab.value &&
      activeTab.value.viewKind !== "git-graph" &&
      isWorkspaceFileNotFoundError(activeTab.value.error),
  );

  const hasStatusRightMeta = computed(() => {
    const tab = activeTab.value;
    if (!tab || tab.viewKind === "git-graph") {
      return false;
    }
    return isActiveDiffTab.value || activeFileData.value !== null;
  });

  const isInlineImagePreview = computed(() => {
    const tab = activeTab.value;
    if (
      !tab ||
      isActiveDiffTab.value ||
      tab.viewKind === "commit-file" ||
      tab.viewKind === "git-graph" ||
      !isImagePath(tab.path)
    ) {
      return false;
    }
    return !(isSvgPath(tab.path) && tab.viewKind === "source");
  });

  const activeImageUrl = computed(() => {
    const tab = activeTab.value;
    if (!tab || !isInlineImagePreview.value) {
      return "";
    }
    const mtime = tab.fileData?.mtimeMs;
    const cacheBust =
      mtime !== null && mtime !== undefined
        ? tab.requestSeq > 1
          ? `${mtime}-${tab.requestSeq}`
          : mtime
        : tab.requestSeq > 1
          ? tab.requestSeq
          : undefined;
    return buildWorkspaceRawUrl(props.workspace.roomId.value, tab.rootId, tab.path, cacheBust);
  });

  const activeHeadSha = computed(() => {
    if (!activeTab.value) {
      return null;
    }
    return props.workspace.changesByRootId.value.get(activeTab.value.rootId)?.headSha ?? null;
  });

  const isDiffBodyTruncatedEmpty = computed(() => {
    const data = activeDiffData.value;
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

  const activeLanguageLabel = computed(() => {
    const tab = activeTab.value;
    if (!tab || tab.viewKind === "git-graph") {
      return "";
    }
    const hint =
      tab.viewKind === "commit-diff"
        ? tab.commitDiffData?.languageHint
        : tab.viewKind === "commit-compare-diff"
          ? tab.compareDiffData?.languageHint
          : tab.viewKind === "stash-diff"
            ? tab.stashDiffData?.languageHint
            : tab.viewKind === "commit-file"
              ? tab.commitFileData?.languageHint
              : tab.viewKind === "diff"
                ? tab.diffData?.languageHint
                : tab.fileData?.languageHint;
    return formatLanguageLabel(tab.path, hint);
  });

  function tabTitle(tab: WorkspaceTab): string {
    if (tab.viewKind === "git-graph") {
      return t("workspace.gitGraph.tabTitle");
    }
    if (tab.viewKind === "commit-diff" || tab.viewKind === "commit-file") {
      const shortSha = tab.commitShortSha || tab.commitSha?.slice(0, 8) || "";
      return shortSha ? `${tab.path} @ ${shortSha}` : tab.path;
    }
    if (tab.viewKind === "commit-compare-diff") {
      const baseShort = tab.compareBaseShortSha || tab.compareBaseSha?.slice(0, 8) || "";
      const headLabel = tab.compareHeadIsWorking
        ? t("workspace.gitGraph.compareDiffWorkingLabel")
        : tab.compareHeadShortSha || tab.compareHeadSha?.slice(0, 8) || "";
      return `${tab.path} (${baseShort} → ${headLabel})`;
    }
    if (tab.viewKind === "stash-diff") {
      const selector =
        tab.stashSelector ||
        tab.stashDiffData?.selector ||
        (tab.stashIndex !== undefined ? `stash@{${tab.stashIndex}}` : "");
      return selector ? `${tab.path} (${selector})` : tab.path;
    }
    return tab.path;
  }

  function tabLabel(tab: WorkspaceTab): string {
    if (tab.viewKind === "git-graph") {
      return t("workspace.gitGraph.tabTitle");
    }
    if (tab.viewKind === "commit-diff") {
      const shortSha = tab.commitShortSha || tab.commitSha?.slice(0, 8) || "";
      return shortSha
        ? t("workspace.gitGraph.tabCommitDiff", { name: tab.name, sha: shortSha })
        : tab.name;
    }
    if (tab.viewKind === "commit-file") {
      const shortSha = tab.commitShortSha || tab.commitSha?.slice(0, 8) || "";
      return shortSha
        ? t("workspace.gitGraph.tabCommitFile", { name: tab.name, sha: shortSha })
        : tab.name;
    }
    if (tab.viewKind === "commit-compare-diff") {
      const baseShort = tab.compareBaseShortSha || tab.compareBaseSha?.slice(0, 8) || "";
      const headLabel = tab.compareHeadIsWorking
        ? t("workspace.gitGraph.compareDiffWorkingLabel")
        : tab.compareHeadShortSha || tab.compareHeadSha?.slice(0, 8) || "";
      return baseShort && headLabel
        ? t("workspace.gitGraph.tabCompareDiff", {
            name: tab.name,
            base: baseShort,
            head: headLabel,
          })
        : tab.name;
    }
    if (tab.viewKind === "stash-diff") {
      const selector =
        tab.stashSelector ||
        tab.stashDiffData?.selector ||
        (tab.stashIndex !== undefined ? `stash@{${tab.stashIndex}}` : "");
      return selector
        ? t("workspace.gitGraph.tabStashDiff", { name: tab.name, selector })
        : tab.name;
    }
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

  function onImageLoad(event: Event): void {
    const img = event.target;
    imageLoadError.value = false;
    if (img instanceof HTMLImageElement && img.naturalWidth > 0 && img.naturalHeight > 0) {
      imageNaturalSize.value = { width: img.naturalWidth, height: img.naturalHeight };
    }
  }

  function onImageError(): void {
    imageLoadError.value = true;
    imageNaturalSize.value = null;
  }

  function resolveTabDiffData(tab: WorkspaceTab) {
    if (tab.viewKind === "commit-diff") {
      return tab.commitDiffData;
    }
    if (tab.viewKind === "commit-compare-diff") {
      return tab.compareDiffData ?? null;
    }
    if (tab.viewKind === "stash-diff") {
      return tab.stashDiffData ?? null;
    }
    if (tab.viewKind === "diff") {
      return tab.diffData;
    }
    return null;
  }

  function isDiffTabKind(viewKind: WorkspaceTab["viewKind"]): boolean {
    return (
      viewKind === "diff" ||
      viewKind === "commit-diff" ||
      viewKind === "commit-compare-diff" ||
      viewKind === "stash-diff"
    );
  }

  function canOpenExternalIdeForTab(tab: WorkspaceTab): boolean {
    const diff = resolveTabDiffData(tab);
    return (
      effectiveCanOpenLocalActions.value &&
      !tab.error &&
      tab.viewKind !== "git-graph" &&
      !(isDiffTabKind(tab.viewKind) && diff?.modifiedExists === false)
    );
  }

  function emitOpenExternal(tab: WorkspaceTab): void {
    const payload = props.workspace.buildExternalOpenPayload(tab);
    const diff = resolveTabDiffData(tab);
    if (isDiffTabKind(tab.viewKind) && diff && !diff.modifiedExists) {
      emit("open-external", {
        rootId: payload.rootId,
        channelId: payload.channelId,
        path: "",
      });
      return;
    }
    emit("open-external", payload);
  }

  function emitOpenExternalAtLine(
    tab: WorkspaceTab,
    target: { line: number; column: number },
  ): void {
    if (!canOpenExternalIdeForTab(tab)) {
      return;
    }
    const payload = props.workspace.buildExternalOpenPayload(tab);
    emit("open-external", {
      ...payload,
      line: target.line,
      column: target.column,
    });
  }

  function emitRevealInExplorer(tab: WorkspaceTab): void {
    const diff = resolveTabDiffData(tab);
    if (
      tab.viewKind === "git-graph" ||
      (isDiffTabKind(tab.viewKind) && diff?.modifiedExists === false)
    ) {
      return;
    }
    const payload = props.workspace.buildExternalOpenPayload(tab);
    emit("open-explorer", {
      rootId: payload.rootId,
      channelId: payload.channelId,
      relativePath: payload.path,
    });
  }

  function buildTabContextMenuOptions(tab: WorkspaceTab, tabIndex: number) {
    return {
      ariaLabel: tabLabel(tab),
      items: buildWorkspaceTabContextMenuItems({
        tab,
        tabIndex,
        tabCount: props.workspace.tabs.value.length,
        canQuoteToChat: props.canQuoteToChat,
        canOpenLocalActions: effectiveCanOpenLocalActions.value,
        externalIdeLabel: props.externalIdeLabel,
        translate: t,
        onClose: () => props.workspace.closeTab(tab.key),
        onCloseOthers: () => props.workspace.closeOtherTabs(tab.key),
        onCloseRight: () => props.workspace.closeTabsToRight(tab.key),
        onCloseAll: () => props.workspace.closeAllTabs(),
        onRefresh: () => props.workspace.refreshTab(tab.key),
        onViewSource: () => props.workspace.openMarkdownSource(tab),
        onOpenPreview: () => props.workspace.openMarkdownPreview(tab),
        onViewSourceFile: () =>
          props.workspace.openFile(tab.rootId, tab.path, { viewKind: "source" }),
        onCopyRelativePath: () => copyWorkspaceText(workspaceNormalizedPath(tab.path)),
        onQuotePath: () => emit("quote-path", workspaceNormalizedPath(tab.path)),
        onOpenExternalIde: () => emitOpenExternal(tab),
        onRevealInExplorer: () => emitRevealInExplorer(tab),
      }),
    };
  }

  function onTabContextMenu(event: MouseEvent, tab: WorkspaceTab, tabIndex: number): void {
    // Do not call selectTab here so right-clicking an inactive tab preserves the active tab.
    openContextMenuFromEvent(event, buildTabContextMenuOptions(tab, tabIndex));
  }

  function onTabKeydown(event: KeyboardEvent, tab: WorkspaceTab, tabIndex: number): void {
    if (event.key === "Enter" || event.key === " ") {
      if (event.target === event.currentTarget) {
        event.preventDefault();
        props.workspace.selectTab(tab.key);
      }
      return;
    }
    openContextMenuFromKeyboard(event, buildTabContextMenuOptions(tab, tabIndex));
  }

  function onMarkdownLinkNavigate(href: string): void {
    const tab = activeTab.value;
    if (!tab) {
      return;
    }
    const resolved = resolveRelativeAssetPath(tab.path, href);
    if (!resolved) {
      return;
    }
    const lineTarget = parseMarkdownLineFragment(href);
    props.workspace.openFile(tab.rootId, resolved, {
      ...(lineTarget ? { line: lineTarget.line, viewKind: "source" as const } : {}),
      ...(lineTarget?.column !== undefined ? { column: lineTarget.column } : {}),
    });
  }

  watch(
    () => [activeTab.value?.key, activeImageUrl.value] as const,
    () => {
      hunkCurrent.value = 0;
      hunkTotal.value = 0;
      imageNaturalSize.value = null;
      imageLoadError.value = false;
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
    overflow: hidden;
  }

  .ws-tab-strip {
    display: flex;
    align-items: stretch;
    flex: 1 1 0;
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: none;
  }

  .ws-tab-strip::-webkit-scrollbar {
    display: none;
  }

  .ws-tab-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
    padding: 0 12px;
    background: hsl(var(--card));
  }

  .ws-tab-actions-divider {
    flex-shrink: 0;
    width: 1px;
    height: 18px;
    margin: 0 2px;
    background: hsl(var(--border));
  }

  .ws-git-graph-trigger.is-active {
    border-color: hsl(var(--primary) / 0.35);
    background: hsl(var(--primary) / 0.12);
    color: hsl(var(--primary));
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
    transition: color 120ms ease;
  }

  .ws-tab-close:hover {
    background: transparent;
    color: hsl(var(--foreground));
  }

  .ws-tab-close:focus-visible {
    outline: 1px solid hsl(var(--muted-foreground) / 0.7);
    outline-offset: -1px;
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

  .ws-diff-stats {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .ws-commit-diff-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
    padding: 2px 8px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--muted-foreground));
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
    font-size: var(--font-size-micro);
    line-height: 1.3;
    font-weight: 500;
  }

  .ws-commit-diff-status {
    color: hsl(var(--primary));
    font-weight: 600;
  }

  .ws-commit-diff-rename {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
  }

  .ws-sub-bar-right {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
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

  .ws-error-path {
    margin: 0;
    max-width: 520px;
    color: hsl(var(--muted-foreground));
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    word-break: break-all;
  }

  .ws-error-actions {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    flex-wrap: wrap;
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

  .ws-guard-actions {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .ws-image-stage {
    display: flex;
    flex: 1 1 0;
    align-items: center;
    justify-content: center;
    min-width: 0;
    min-height: 0;
    padding: 24px;
    overflow: auto;
    background: hsl(var(--background) / 0.35);
  }

  .ws-image-frame {
    display: flex;
    align-items: center;
    justify-content: center;
    max-width: 100%;
    max-height: 100%;
    padding: 12px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-md);
    background-color: hsl(var(--card));
    background-image:
      linear-gradient(45deg, hsl(var(--muted) / 0.75) 25%, transparent 25%),
      linear-gradient(-45deg, hsl(var(--muted) / 0.75) 25%, transparent 25%),
      linear-gradient(45deg, transparent 75%, hsl(var(--muted) / 0.75) 75%),
      linear-gradient(-45deg, transparent 75%, hsl(var(--muted) / 0.75) 75%);
    background-size: 16px 16px;
    background-position:
      0 0,
      0 8px,
      8px -8px,
      -8px 0;
  }

  .ws-image-preview {
    display: block;
    max-width: 100%;
    max-height: calc(100vh - 220px);
    object-fit: contain;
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
