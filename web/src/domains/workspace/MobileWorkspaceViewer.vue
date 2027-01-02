<template>
  <div
    v-if="open && currentEntry"
    class="ws-mv-overlay"
    role="dialog"
    aria-modal="true"
    :aria-label="entryName"
    data-testid="ws-mobile-viewer"
  >
    <header class="ws-mv-header">
      <button
        type="button"
        class="ws-mv-icon-btn"
        :aria-label="t('workspace.mobile.back')"
        :title="t('workspace.mobile.back')"
        data-testid="ws-mobile-viewer-back"
        @click="handleBack"
      >
        <ArrowLeft :size="18" aria-hidden="true" />
      </button>

      <div class="ws-mv-title-group">
        <div class="ws-mv-title-row">
          <span class="ws-mv-title" :title="currentEntry.path">{{ entryName }}</span>
          <span
            v-if="isDiffEntry"
            class="status-badge status-badge-sm ws-mv-mode-pill"
            data-tone="info"
            >Diff</span
          >
        </div>
        <div class="ws-mv-subtitle-row">
          <span class="status-badge status-badge-sm ws-mv-root-pill">{{ rootBadgeLabel }}</span>
          <span class="ws-mv-subtitle">{{ headerSubtitle }}</span>
        </div>
      </div>

      <div class="ws-mv-actions">
        <button
          v-if="canTogglePreviewSource && currentEntry.viewKind === 'preview'"
          type="button"
          class="ws-mv-icon-btn"
          :aria-label="t('workspace.stage.viewSource')"
          :title="t('workspace.stage.viewSource')"
          data-testid="ws-mobile-viewer-toggle-mode"
          @click="switchEntryViewKind('source')"
        >
          <Code2 :size="16" aria-hidden="true" />
        </button>

        <button
          v-else-if="canTogglePreviewSource && currentEntry.viewKind === 'source'"
          type="button"
          class="ws-mv-icon-btn"
          :aria-label="t('workspace.stage.openPreview')"
          :title="t('workspace.stage.openPreview')"
          data-testid="ws-mobile-viewer-toggle-mode"
          @click="switchEntryViewKind('preview')"
        >
          <Eye :size="16" aria-hidden="true" />
        </button>

        <button
          v-if="showWordWrapToggle"
          type="button"
          class="ws-mv-icon-btn"
          :class="{ 'is-active': wordWrap }"
          :aria-pressed="wordWrap"
          :aria-label="
            wordWrap ? t('workspace.mobile.wordWrapOff') : t('workspace.mobile.wordWrapOn')
          "
          :title="wordWrap ? t('workspace.mobile.wordWrapOff') : t('workspace.mobile.wordWrapOn')"
          data-testid="ws-mobile-viewer-word-wrap"
          @click="wordWrap = !wordWrap"
        >
          <WrapText :size="16" aria-hidden="true" />
        </button>

        <button
          v-if="canCopyContent"
          type="button"
          class="ws-mv-icon-btn"
          :class="{ 'is-copied': copied }"
          :aria-label="
            copied ? t('workspace.mobile.copiedContent') : t('workspace.mobile.copyContent')
          "
          :title="copied ? t('workspace.mobile.copiedContent') : t('workspace.mobile.copyContent')"
          data-testid="ws-mobile-viewer-copy"
          @click="handleCopyContent"
        >
          <Check v-if="copied" :size="16" aria-hidden="true" />
          <Copy v-else :size="16" aria-hidden="true" />
        </button>

        <button
          type="button"
          class="ws-mv-icon-btn"
          :disabled="loading"
          :aria-label="t('workspace.stage.refresh')"
          :title="t('workspace.stage.refresh')"
          data-testid="ws-mobile-viewer-refresh"
          @click="loadCurrentEntry(true)"
        >
          <RefreshCw :class="{ 'ws-spin': loading }" :size="16" aria-hidden="true" />
        </button>
      </div>
    </header>

    <div
      v-if="currentEntry.source === 'chat'"
      class="ws-mv-banner"
      data-testid="ws-mobile-viewer-chat-banner"
    >
      <MessageSquare :size="13" aria-hidden="true" />
      <span>
        {{
          currentEntry.line
            ? t("workspace.mobile.fromChatLine", { line: currentEntry.line })
            : t("workspace.mobile.fromChat")
        }}
      </span>
    </div>

    <div
      v-if="isCommitDiffEntry && !loading && !error && activeDiffData && activeDiffData.oldPath"
      class="ws-mv-rename-banner"
      data-testid="ws-mobile-viewer-rename-banner"
    >
      <span>
        {{
          t("workspace.gitGraph.commitDiffRenameLabel", {
            oldPath: activeDiffData.oldPath,
            path: activeDiffData.path,
          })
        }}
      </span>
    </div>

    <div
      v-if="
        isDiffEntry &&
        !loading &&
        !error &&
        activeDiffData &&
        !activeDiffData.isBinary &&
        !isDiffBodyTruncatedEmpty
      "
      class="ws-mv-diff-bar"
      data-testid="ws-mobile-viewer-diff-bar"
    >
      <div class="ws-mv-diff-bar-left">
        <span class="ws-mv-diff-inline-label">{{ t("workspace.mobile.inlineDiffLabel") }}</span>
        <span v-if="activeDiffStats" class="ws-mv-diff-stats">
          <span v-if="activeDiffStats.insertions > 0" class="ws-stat-pill is-add">
            +{{ activeDiffStats.insertions }}
          </span>
          <span v-if="activeDiffStats.deletions > 0" class="ws-stat-pill is-del">
            -{{ activeDiffStats.deletions }}
          </span>
        </span>
      </div>

      <div class="ws-mv-diff-bar-right">
        <div class="ws-mv-diff-nav">
          <button
            type="button"
            class="ws-mv-nav-btn"
            :disabled="hunkTotal === 0"
            :aria-label="t('workspace.stage.diffPrevChange')"
            :title="t('workspace.stage.diffPrevChange')"
            data-testid="ws-mobile-viewer-diff-prev"
            @click="diffViewRef?.previousChange()"
          >
            <ChevronUp :size="15" aria-hidden="true" />
          </button>
          <span class="ws-mv-hunk-counter" data-testid="ws-mobile-viewer-hunk-counter">
            {{
              t("workspace.stage.diffHunkCounter", {
                current: hunkCurrent,
                total: hunkTotal,
              })
            }}
          </span>
          <button
            type="button"
            class="ws-mv-nav-btn"
            :disabled="hunkTotal === 0"
            :aria-label="t('workspace.stage.diffNextChange')"
            :title="t('workspace.stage.diffNextChange')"
            data-testid="ws-mobile-viewer-diff-next"
            @click="diffViewRef?.nextChange()"
          >
            <ChevronDown :size="15" aria-hidden="true" />
          </button>
        </div>

        <button
          v-if="!isCommitDiffEntry"
          type="button"
          class="ws-mv-nav-btn is-source"
          :disabled="activeDiffData.modifiedExists === false"
          :aria-label="t('workspace.stage.viewSourceFile')"
          :title="t('workspace.stage.viewSourceFile')"
          data-testid="ws-mobile-viewer-diff-source"
          @click="openSourceFromDiff"
        >
          <FileText :size="15" aria-hidden="true" />
        </button>
      </div>
    </div>

    <main class="ws-mv-body">
      <div v-if="loading" class="ws-mv-state" data-testid="ws-mobile-viewer-loading">
        <LoaderCircle class="ws-spin" :size="20" aria-hidden="true" />
        <span>
          {{ isDiffEntry ? t("workspace.stage.loadingDiff") : t("workspace.stage.loadingFile") }}
        </span>
      </div>

      <div v-else-if="error" class="ws-mv-state is-error" data-testid="ws-mobile-viewer-error">
        <AlertCircle :size="22" aria-hidden="true" />
        <span>
          {{
            isDiffEntry
              ? t("workspace.stage.loadDiffError")
              : isFileNotFoundError
                ? t("workspace.stage.fileNotFoundError")
                : t("workspace.stage.loadFileError")
          }}
        </span>
        <p
          v-if="isFileNotFoundError"
          class="ws-mv-error-path"
          data-testid="ws-mobile-viewer-error-path"
        >
          {{ currentEntry.path }}
        </p>
        <div class="ws-mv-error-actions">
          <button
            v-if="isFileNotFoundError"
            type="button"
            class="ws-mv-state-btn"
            data-testid="ws-mobile-viewer-error-back"
            @click="handleBack"
          >
            {{ t("workspace.mobile.back") }}
          </button>
          <button type="button" class="ws-mv-state-btn" @click="loadCurrentEntry(true)">
            {{ t("workspace.sidebar.retry") }}
          </button>
        </div>
      </div>

      <template v-else-if="isDiffEntry && activeDiffData">
        <div
          v-if="activeDiffData.isBinary"
          class="ws-mv-guard-card"
          data-testid="ws-mobile-viewer-diff-binary"
        >
          <FileWarning :size="24" aria-hidden="true" />
          <p class="ws-mv-guard-title">{{ t("workspace.stage.binaryTitle") }}</p>
          <p class="ws-mv-guard-hint">{{ t("workspace.stage.diffBinaryHint") }}</p>
        </div>

        <div
          v-else-if="isDiffBodyTruncatedEmpty"
          class="ws-mv-guard-card"
          data-testid="ws-mobile-viewer-diff-truncated"
        >
          <FileWarning :size="24" aria-hidden="true" />
          <p class="ws-mv-guard-title">{{ t("workspace.stage.truncatedTitle") }}</p>
          <p class="ws-mv-guard-hint">{{ t("workspace.stage.diffTruncatedHint") }}</p>
        </div>

        <template v-else>
          <div v-if="activeDiffData.truncated" class="ws-mv-truncated-banner">
            <AlertCircle :size="13" aria-hidden="true" />
            <span>{{ t("workspace.stage.diffTruncatedHint") }}</span>
          </div>
          <WorkspaceDiffView
            ref="diffViewRef"
            :cache-key="entryKey"
            :original-content="activeDiffData.originalContent"
            :modified-content="activeDiffData.modifiedContent"
            :language="inferLanguageFromPath(currentEntry.path, activeDiffData.languageHint)"
            :path="currentEntry.path"
            :head-sha="isCommitDiffEntry ? (currentEntry.commitSha ?? null) : activeHeadSha"
            :root-label="rootBadgeLabel"
            :render-side-by-side="false"
            :mobile="true"
            :word-wrap="wordWrap"
            @hunk-change="onHunkChange"
          />
        </template>
      </template>

      <template v-else-if="fileData">
        <div
          v-if="isInlineImagePreview"
          class="ws-mv-image-stage"
          data-testid="ws-mobile-viewer-image"
        >
          <div v-if="imageLoadError || !activeImageUrl" class="ws-mv-guard-card">
            <FileWarning :size="24" aria-hidden="true" />
            <p class="ws-mv-guard-title">{{ t("workspace.stage.imageLoadError") }}</p>
            <p class="ws-mv-guard-hint">{{ t("workspace.stage.imageLoadErrorHint") }}</p>
            <button type="button" class="ws-mv-state-btn" @click="loadCurrentEntry(true)">
              {{ t("workspace.sidebar.retry") }}
            </button>
          </div>

          <template v-else>
            <div class="ws-mv-image-frame" @click="openImageInLightbox">
              <img
                :src="activeImageUrl"
                :alt="entryName"
                decoding="async"
                class="ws-mv-image-preview"
                @load="onImageLoad"
                @error="onImageError"
              />
            </div>
            <button
              type="button"
              class="ws-mv-state-btn ws-mv-lightbox-btn"
              data-testid="ws-mobile-viewer-open-lightbox"
              @click="openImageInLightbox"
            >
              <Maximize2 :size="14" aria-hidden="true" />
              <span>{{ t("workspace.mobile.viewImageFullscreen") }}</span>
            </button>
          </template>
        </div>

        <div
          v-else-if="fileData.isBinary"
          class="ws-mv-guard-card"
          data-testid="ws-mobile-viewer-binary"
        >
          <FileWarning :size="24" aria-hidden="true" />
          <p class="ws-mv-guard-title">{{ t("workspace.stage.binaryTitle") }}</p>
          <p class="ws-mv-guard-hint">
            {{
              t("workspace.mobile.binaryHint", {
                size: formatFileSize(fileData.size),
              })
            }}
          </p>
        </div>

        <div
          v-else-if="fileData.truncated"
          class="ws-mv-guard-card"
          data-testid="ws-mobile-viewer-truncated"
        >
          <FileWarning :size="24" aria-hidden="true" />
          <p class="ws-mv-guard-title">{{ t("workspace.stage.truncatedTitle") }}</p>
          <p class="ws-mv-guard-hint">
            {{
              t("workspace.mobile.truncatedHint", {
                size: formatFileSize(fileData.size),
              })
            }}
          </p>
        </div>

        <WorkspaceMarkdownView
          v-else-if="currentEntry.viewKind === 'preview'"
          :content="fileData.content"
          :path="currentEntry.path"
          :room-id="workspace.roomId.value"
          :root-id="currentEntry.rootId"
          :mobile="true"
          @navigate-link="onMarkdownLinkNavigate"
          @preview-image="onPreviewMarkdownImage"
        />

        <div
          v-else
          ref="sourceViewerRef"
          class="ws-mv-code-viewer"
          :class="{ 'is-word-wrap': wordWrap }"
          data-testid="ws-mobile-viewer-source"
        >
          <div class="ws-mv-code-lines" role="region" :aria-label="entryName">
            <div
              v-for="row in sourceLines"
              :key="row.number"
              class="ws-mv-code-line"
              :class="{ 'is-target-line': currentEntry.line === row.number }"
              :data-line-number="row.number"
            >
              <span class="ws-mv-code-ln" aria-hidden="true">{{ row.number }}</span>
              <!-- eslint-disable-next-line vue/no-v-html -->
              <code class="ws-mv-code-text" v-html="row.html || '&nbsp;'" />
            </div>
          </div>
        </div>
      </template>
    </main>

    <footer class="ws-mv-status-bar" data-testid="ws-mobile-viewer-status-bar">
      <div class="ws-mv-status-left" data-testid="ws-mobile-viewer-status-lang">
        <span>{{ activeLanguageLabel }}</span>
      </div>
      <div class="ws-mv-status-right">
        <template v-for="(item, idx) in statusBarRightItems" :key="`${idx}-${item}`">
          <span v-if="idx > 0" class="ws-status-sep">·</span>
          <span>{{ item }}</span>
        </template>
      </div>
    </footer>

    <ImageLightbox
      :open="lightboxOpen"
      :images="lightboxImages"
      :initial-index="0"
      @close="closeLightbox"
    />
  </div>
</template>

<script setup lang="ts">
  import {
    AlertCircle,
    ArrowLeft,
    Check,
    ChevronDown,
    ChevronUp,
    Code2,
    Copy,
    Eye,
    FileText,
    FileWarning,
    LoaderCircle,
    Maximize2,
    MessageSquare,
    RefreshCw,
    WrapText,
  } from "@lucide/vue";
  import { computed, nextTick, onBeforeUnmount, onDeactivated, ref, watch } from "vue";

  import ImageLightbox from "@/components/ImageLightbox.vue";
  import type { LightboxImage } from "@/components/imageLightboxState";
  import { highlightCodeHtml } from "@/domains/room/codeHighlight";
  import { useBackHandler } from "@/services/mobileBack";
  import {
    buildWorkspaceRawUrl,
    fetchWorkspaceFile,
    fetchWorkspaceGitCommitDiff,
    fetchWorkspaceGitDiff,
  } from "@/services/workspaceFilesApi";
  import type {
    WorkspaceFileResponse,
    WorkspaceGitCommitDiffResponse,
    WorkspaceGitDiffResponse,
  } from "@/services/workspaceFilesApi";
  import { copyText } from "@/utils/clipboard";
  import { isWorkspaceFileNotFoundError } from "./resolveWorkspaceFileLink";
  import type { WorkspaceMultiRootStore } from "./useWorkspaceMultiRoot";
  import WorkspaceDiffView from "./WorkspaceDiffView.vue";
  import { useWorkspaceText } from "./workspaceI18n";
  import WorkspaceMarkdownView from "./WorkspaceMarkdownView.vue";
  import {
    fileBaseName,
    fileParentDir,
    formatFileSize,
    formatLanguageLabel,
    inferLanguageFromPath,
    isImagePath,
    isPreviewablePath,
    isSvgPath,
    normalizeRelativePath,
    parseMarkdownLineFragment,
    resolveRelativeAssetPath,
  } from "./workspacePaths";
  import type { WorkspaceTabViewKind } from "./workspacePaths";

  export type MobileViewerEntry = {
    rootId: string;
    path: string;
    viewKind: WorkspaceTabViewKind;
    line?: number;
    column?: number;
    source?: "chat" | "browser" | "link";
    initialFileData?: WorkspaceFileResponse;
    commitSha?: string;
    commitShortSha?: string;
    parentSha?: string | null;
    parentIndex?: number;
    oldPath?: string | null;
  };

  const props = defineProps<{
    open: boolean;
    workspace: WorkspaceMultiRootStore;
    initialEntry: MobileViewerEntry | null;
  }>();

  const emit = defineEmits<{
    (e: "close"): void;
  }>();

  const t = useWorkspaceText();

  const stack = ref<MobileViewerEntry[]>([]);
  const loading = ref(false);
  const error = ref<unknown>(null);
  const fileData = ref<WorkspaceFileResponse | null>(null);
  const diffData = ref<WorkspaceGitDiffResponse | null>(null);
  const commitDiffData = ref<WorkspaceGitCommitDiffResponse | null>(null);
  const requestSeq = ref(0);
  const wordWrap = ref(false);
  const copied = ref(false);

  const hunkCurrent = ref(0);
  const hunkTotal = ref(0);
  const diffViewRef = ref<InstanceType<typeof WorkspaceDiffView> | null>(null);
  const sourceViewerRef = ref<HTMLElement | null>(null);

  const MAX_HIGHLIGHT_CHARS = 200_000;

  function escapeCodeHtml(raw: string): string {
    return raw
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;")
      .replace(/'/g, "&#39;");
  }

  function splitHighlightedHtmlLines(html: string): string[] {
    const rawLines = html.split("\n");
    const result: string[] = [];
    const openTags: string[] = [];
    for (const rawLine of rawLines) {
      let line = openTags.join("") + rawLine;
      const tagRe = /<(\/?)span([^>]*)>/g;
      let match: RegExpExecArray | null;
      while ((match = tagRe.exec(rawLine)) !== null) {
        if (match[1] === "/") {
          openTags.pop();
        } else {
          openTags.push(`<span${match[2]}>`);
        }
      }
      for (let i = openTags.length - 1; i >= 0; i -= 1) {
        line += "</span>";
      }
      result.push(line);
    }
    return result;
  }

  const imageNaturalSize = ref<{ width: number; height: number } | null>(null);
  const imageLoadError = ref(false);
  const imageRefreshTick = ref(0);
  const lightboxOpen = ref(false);
  const lightboxImages = ref<LightboxImage[]>([]);

  let activeController: AbortController | null = null;
  let copiedTimer: ReturnType<typeof setTimeout> | null = null;
  let disposed = false;

  const currentEntry = computed<MobileViewerEntry | null>(() => stack.value.at(-1) ?? null);

  const isCommitDiffEntry = computed(() => currentEntry.value?.viewKind === "commit-diff");
  const isDiffEntry = computed(
    () => currentEntry.value?.viewKind === "diff" || isCommitDiffEntry.value,
  );
  const activeDiffData = computed<WorkspaceGitDiffResponse | WorkspaceGitCommitDiffResponse | null>(
    () => (isCommitDiffEntry.value ? commitDiffData.value : diffData.value),
  );

  const entryKey = computed(() => {
    const entry = currentEntry.value;
    if (!entry) {
      return "";
    }
    if (entry.viewKind === "commit-diff") {
      return `${entry.rootId}\0${entry.path}\0${entry.viewKind}\0${entry.commitSha ?? ""}\0${entry.parentIndex ?? 0}\0${entry.oldPath ?? ""}`;
    }
    return `${entry.rootId}\0${entry.path}\0${entry.viewKind}`;
  });

  const entryName = computed(() => {
    const entry = currentEntry.value;
    return entry ? fileBaseName(entry.path) : "";
  });

  const rootBadgeLabel = computed(() => {
    const entry = currentEntry.value;
    if (!entry) {
      return "";
    }
    return props.workspace.getRootBadgeLabel(entry.rootId, t("workspace.sidebar.rootMainBadge"));
  });

  const activeHeadSha = computed(() => {
    const entry = currentEntry.value;
    if (!entry) {
      return null;
    }
    return props.workspace.changesByRootId.value.get(entry.rootId)?.headSha ?? null;
  });

  const headerSubtitle = computed(() => {
    const entry = currentEntry.value;
    if (!entry) {
      return "";
    }
    if (entry.viewKind === "commit-diff") {
      const commitShort = entry.commitShortSha || entry.commitSha?.slice(0, 8) || "";
      const resolvedParent = commitDiffData.value?.parentSha ?? entry.parentSha ?? null;
      if (resolvedParent) {
        return t("workspace.mobile.commitDiffSubtitle", {
          parent: resolvedParent.slice(0, 8),
          commit: commitShort,
        });
      }
      return t("workspace.mobile.commitDiffRootSubtitle", {
        commit: commitShort,
      });
    }
    if (entry.viewKind === "diff") {
      return activeHeadSha.value
        ? t("workspace.mobile.diffHeaderSubtitle", { sha: activeHeadSha.value.slice(0, 8) })
        : t("workspace.mobile.diffHeaderNoHead");
    }
    return fileParentDir(entry.path) || t("workspace.sidebar.rootDirectoryLabel");
  });

  const isInlineImagePreview = computed(() => {
    const entry = currentEntry.value;
    if (!entry || isDiffEntry.value || !isImagePath(entry.path)) {
      return false;
    }
    return !(isSvgPath(entry.path) && entry.viewKind === "source");
  });

  const sourceLines = computed<Array<{ number: number; html: string }>>(() => {
    const entry = currentEntry.value;
    const data = fileData.value;
    if (
      !entry ||
      entry.viewKind !== "source" ||
      !data ||
      data.isBinary ||
      data.truncated ||
      isInlineImagePreview.value
    ) {
      return [];
    }
    const normalized = data.content.replace(/\r\n?/g, "\n");
    const trimmedTrailingNewline = normalized.endsWith("\n") ? normalized.slice(0, -1) : normalized;
    const highlighted =
      trimmedTrailingNewline.length <= MAX_HIGHLIGHT_CHARS
        ? highlightCodeHtml(
            trimmedTrailingNewline,
            inferLanguageFromPath(entry.path, data.languageHint),
            { escapeHtml: escapeCodeHtml },
          )
        : escapeCodeHtml(trimmedTrailingNewline);
    return splitHighlightedHtmlLines(highlighted).map((html, idx) => ({
      number: idx + 1,
      html,
    }));
  });

  const activeImageUrl = computed(() => {
    const entry = currentEntry.value;
    if (!entry || !isInlineImagePreview.value) {
      return "";
    }
    const mtime = fileData.value?.mtimeMs;
    const cacheBust =
      mtime !== null && mtime !== undefined
        ? imageRefreshTick.value > 0
          ? `${mtime}-${imageRefreshTick.value}`
          : mtime
        : imageRefreshTick.value > 0
          ? imageRefreshTick.value
          : undefined;
    return buildWorkspaceRawUrl(props.workspace.roomId.value, entry.rootId, entry.path, cacheBust);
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
    const entry = currentEntry.value;
    if (!entry || entry.viewKind !== "diff") {
      return null;
    }
    const group = props.workspace.changesByRootId.value.get(entry.rootId);
    const file = group?.files.find((item) => normalizeRelativePath(item.path) === entry.path);
    if (!file) {
      return null;
    }
    return {
      insertions: file.insertions ?? 0,
      deletions: file.deletions ?? 0,
    };
  });

  const showWordWrapToggle = computed(() => {
    const entry = currentEntry.value;
    if (!entry || loading.value || error.value) {
      return false;
    }
    if (isDiffEntry.value) {
      return Boolean(
        activeDiffData.value && !activeDiffData.value.isBinary && !isDiffBodyTruncatedEmpty.value,
      );
    }
    if (entry.viewKind === "source") {
      return Boolean(
        fileData.value &&
        !fileData.value.isBinary &&
        !fileData.value.truncated &&
        !isInlineImagePreview.value,
      );
    }
    return false;
  });

  const copyPayload = computed(() => {
    const entry = currentEntry.value;
    if (!entry || loading.value || error.value) {
      return "";
    }
    if (isDiffEntry.value) {
      if (
        !activeDiffData.value ||
        activeDiffData.value.isBinary ||
        isDiffBodyTruncatedEmpty.value
      ) {
        return "";
      }
      return activeDiffData.value.unifiedDiff || activeDiffData.value.modifiedContent;
    }
    if (
      !fileData.value ||
      fileData.value.isBinary ||
      fileData.value.truncated ||
      isInlineImagePreview.value
    ) {
      return "";
    }
    return fileData.value.content;
  });

  const canCopyContent = computed(() => copyPayload.value.length > 0);

  const activeLanguageLabel = computed(() => {
    const entry = currentEntry.value;
    if (!entry) {
      return "";
    }
    const hint = isDiffEntry.value
      ? activeDiffData.value?.languageHint
      : fileData.value?.languageHint;
    return formatLanguageLabel(entry.path, hint);
  });

  const isFileNotFoundError = computed(
    () =>
      currentEntry.value !== null &&
      !isDiffEntry.value &&
      isWorkspaceFileNotFoundError(error.value),
  );

  const canTogglePreviewSource = computed(() => {
    const entry = currentEntry.value;
    if (!entry || Boolean(error.value)) {
      return false;
    }
    if (fileData.value && (fileData.value.isBinary || fileData.value.truncated)) {
      return false;
    }
    if (entry.viewKind === "preview") {
      return true;
    }
    return entry.viewKind === "source" && isPreviewablePath(entry.path);
  });

  const statusBarRightItems = computed<string[]>(() => {
    const entry = currentEntry.value;
    if (!entry) {
      return [];
    }
    const items: string[] = [];
    const isGuardFile = Boolean(
      fileData.value && (fileData.value.isBinary || fileData.value.truncated),
    );

    if (!loading.value && !error.value) {
      if (isDiffEntry.value && activeDiffData.value) {
        if (!activeDiffData.value.isBinary && !isDiffBodyTruncatedEmpty.value) {
          items.push(
            t("workspace.stage.statusChanges", {
              current: hunkCurrent.value,
              total: hunkTotal.value,
            }),
          );
        }
      } else if (fileData.value) {
        if (isInlineImagePreview.value) {
          if (imageNaturalSize.value) {
            items.push(`${imageNaturalSize.value.width} × ${imageNaturalSize.value.height}`);
          }
          items.push(formatFileSize(fileData.value.size));
        } else if (isGuardFile) {
          items.push(formatFileSize(fileData.value.size));
        } else if (entry.viewKind === "source" && entry.line) {
          items.push(`Ln ${entry.line}`);
        }
      }
    }

    items.push(t("workspace.stage.readonlyBadge"));
    return items;
  });

  function normalizeEntry(entry: MobileViewerEntry): MobileViewerEntry {
    return {
      ...entry,
      path: normalizeRelativePath(entry.path),
    };
  }

  function abortActiveRequest(): void {
    if (activeController) {
      activeController.abort();
      activeController = null;
    }
  }

  function clearCopyFeedback(): void {
    if (copiedTimer) {
      clearTimeout(copiedTimer);
      copiedTimer = null;
    }
    copied.value = false;
  }

  function resetViewerData(): void {
    abortActiveRequest();
    clearCopyFeedback();
    loading.value = false;
    error.value = null;
    fileData.value = null;
    diffData.value = null;
    commitDiffData.value = null;
    hunkCurrent.value = 0;
    hunkTotal.value = 0;
    imageNaturalSize.value = null;
    imageLoadError.value = false;
    lightboxOpen.value = false;
    lightboxImages.value = [];
  }

  async function loadCurrentEntry(force = false): Promise<void> {
    const entry = currentEntry.value;
    const roomId = props.workspace.roomId.value;
    if (!props.open || !entry || !roomId) {
      return;
    }

    abortActiveRequest();
    requestSeq.value += 1;
    if (force) {
      imageRefreshTick.value += 1;
    }

    hunkCurrent.value = 0;
    hunkTotal.value = 0;
    imageNaturalSize.value = null;
    imageLoadError.value = false;
    clearCopyFeedback();

    const entryIsDiff = entry.viewKind === "diff" || entry.viewKind === "commit-diff";

    if (
      !force &&
      !entryIsDiff &&
      fileData.value &&
      fileData.value.rootId === entry.rootId &&
      normalizeRelativePath(fileData.value.path) === entry.path
    ) {
      error.value = null;
      loading.value = false;
      return;
    }

    if (
      !force &&
      !entryIsDiff &&
      entry.initialFileData &&
      entry.initialFileData.rootId === entry.rootId &&
      normalizeRelativePath(entry.initialFileData.path) === entry.path
    ) {
      diffData.value = null;
      commitDiffData.value = null;
      fileData.value = entry.initialFileData;
      delete entry.initialFileData;
      error.value = null;
      loading.value = false;
      return;
    }

    if (
      !force &&
      entry.viewKind === "diff" &&
      diffData.value &&
      diffData.value.rootId === entry.rootId &&
      normalizeRelativePath(diffData.value.path) === entry.path
    ) {
      error.value = null;
      loading.value = false;
      return;
    }

    if (
      !force &&
      entry.viewKind === "commit-diff" &&
      commitDiffData.value &&
      commitDiffData.value.rootId === entry.rootId &&
      commitDiffData.value.sha === (entry.commitSha ?? "") &&
      (commitDiffData.value.parentIndex ?? 0) === (entry.parentIndex ?? 0) &&
      normalizeRelativePath(commitDiffData.value.path) === entry.path
    ) {
      error.value = null;
      loading.value = false;
      return;
    }

    const controller = new AbortController();
    activeController = controller;
    const seq = requestSeq.value;
    loading.value = true;
    error.value = null;

    try {
      if (entry.viewKind === "commit-diff") {
        fileData.value = null;
        diffData.value = null;
        const data = await fetchWorkspaceGitCommitDiff(roomId, {
          rootId: entry.rootId,
          sha: entry.commitSha ?? "",
          path: entry.path,
          ...(entry.oldPath ? { oldPath: entry.oldPath } : {}),
          ...(entry.parentIndex !== undefined ? { parentIndex: entry.parentIndex } : {}),
          signal: controller.signal,
        });
        if (disposed || seq !== requestSeq.value || controller.signal.aborted) {
          return;
        }
        commitDiffData.value = data;
      } else if (entry.viewKind === "diff") {
        fileData.value = null;
        commitDiffData.value = null;
        const data = await fetchWorkspaceGitDiff(roomId, {
          rootId: entry.rootId,
          path: entry.path,
          signal: controller.signal,
        });
        if (disposed || seq !== requestSeq.value || controller.signal.aborted) {
          return;
        }
        diffData.value = data;
      } else {
        diffData.value = null;
        commitDiffData.value = null;
        const data = await fetchWorkspaceFile(roomId, {
          rootId: entry.rootId,
          path: entry.path,
          signal: controller.signal,
        });
        if (disposed || seq !== requestSeq.value || controller.signal.aborted) {
          return;
        }
        fileData.value = data;
      }
    } catch (err) {
      if (disposed || seq !== requestSeq.value || controller.signal.aborted) {
        return;
      }
      error.value = err;
    } finally {
      if (seq === requestSeq.value && !controller.signal.aborted) {
        loading.value = false;
        if (activeController === controller) {
          activeController = null;
        }
      }
    }
  }

  function pushEntry(entry: MobileViewerEntry): void {
    stack.value = [...stack.value, normalizeEntry(entry)];
  }

  function switchEntryViewKind(viewKind: "preview" | "source"): void {
    const entry = currentEntry.value;
    if (!entry || entry.viewKind === viewKind) {
      return;
    }
    const next = [...stack.value];
    next[next.length - 1] = {
      ...entry,
      viewKind,
    };
    stack.value = next;
  }

  function openSourceFromDiff(): void {
    const entry = currentEntry.value;
    if (!entry || !diffData.value || diffData.value.modifiedExists === false) {
      return;
    }
    pushEntry({
      rootId: entry.rootId,
      path: entry.path,
      viewKind: "source",
      source: "link",
    });
  }

  function onMarkdownLinkNavigate(href: string): void {
    const entry = currentEntry.value;
    if (!entry) {
      return;
    }
    const resolved = resolveRelativeAssetPath(entry.path, href);
    if (!resolved) {
      return;
    }
    const lineTarget = parseMarkdownLineFragment(href);
    pushEntry({
      rootId: entry.rootId,
      path: resolved,
      viewKind: lineTarget ? "source" : isPreviewablePath(resolved) ? "preview" : "source",
      ...(lineTarget ? { line: lineTarget.line } : {}),
      ...(lineTarget?.column !== undefined ? { column: lineTarget.column } : {}),
      source: "link",
    });
  }

  function onPreviewMarkdownImage(payload: { src: string; alt: string }): void {
    const src = payload.src.trim();
    if (!src) {
      return;
    }
    lightboxImages.value = [{ src, alt: payload.alt || entryName.value }];
    lightboxOpen.value = true;
  }

  function openImageInLightbox(): void {
    if (!activeImageUrl.value) {
      return;
    }
    lightboxImages.value = [{ src: activeImageUrl.value, alt: entryName.value }];
    lightboxOpen.value = true;
  }

  function closeLightbox(): void {
    lightboxOpen.value = false;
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

  function onHunkChange(payload: { current: number; total: number }): void {
    hunkCurrent.value = payload.current;
    hunkTotal.value = payload.total;
  }

  async function handleCopyContent(): Promise<void> {
    const text = copyPayload.value;
    if (!text) {
      return;
    }
    try {
      await copyText(text);
      clearCopyFeedback();
      copied.value = true;
      copiedTimer = setTimeout(() => {
        copied.value = false;
        copiedTimer = null;
      }, 1600);
    } catch {
      copied.value = false;
    }
  }

  function handleBack(): void {
    if (lightboxOpen.value) {
      closeLightbox();
      return;
    }
    if (stack.value.length > 1) {
      stack.value = stack.value.slice(0, -1);
      return;
    }
    emit("close");
  }

  useBackHandler(
    () => props.open && Boolean(currentEntry.value),
    () => handleBack(),
  );

  watch(
    () => [props.open, props.initialEntry] as const,
    ([isOpen, entry]) => {
      if (!isOpen || !entry) {
        stack.value = [];
        resetViewerData();
        return;
      }
      lightboxOpen.value = false;
      stack.value = [normalizeEntry(entry)];
    },
    { immediate: true, flush: "sync" },
  );

  watch(
    () => [props.open, entryKey.value, props.workspace.roomId.value] as const,
    ([isOpen, nextKey, nextRoomId], prev) => {
      if (!isOpen || !nextKey || !nextRoomId) {
        return;
      }
      const [prevOpen, prevKey, prevRoomId] = prev ?? [false, "", ""];
      if (isOpen === prevOpen && nextKey === prevKey && nextRoomId === prevRoomId) {
        return;
      }
      void loadCurrentEntry(false);
    },
    { immediate: true },
  );

  watch(
    () => [sourceLines.value.length, currentEntry.value?.line, entryKey.value] as const,
    async ([lineCount, targetLine]) => {
      if (!lineCount || !targetLine) {
        return;
      }
      await nextTick();
      const container = sourceViewerRef.value;
      if (!container || typeof container.querySelector !== "function") {
        return;
      }
      const lineEl = container.querySelector<HTMLElement>(`[data-line-number="${targetLine}"]`);
      lineEl?.scrollIntoView?.({ block: "center" });
    },
  );

  onDeactivated(() => {
    abortActiveRequest();
    lightboxOpen.value = false;
  });

  onBeforeUnmount(() => {
    disposed = true;
    abortActiveRequest();
    clearCopyFeedback();
  });
</script>

<style scoped>
  .ws-mv-overlay {
    position: fixed;
    inset: 0;
    z-index: 60;
    display: flex;
    flex-direction: column;
    width: 100%;
    height: var(--app-viewport-height, 100dvh);
    padding-top: env(safe-area-inset-top);
    padding-bottom: env(safe-area-inset-bottom);
    padding-left: env(safe-area-inset-left);
    padding-right: env(safe-area-inset-right);
    overflow: hidden;
    background: hsl(var(--card));
    color: hsl(var(--foreground));
  }

  .ws-mv-header {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
    min-height: 50px;
    padding: 6px 8px;
    border-bottom: 1px solid hsl(var(--border));
    background: hsl(var(--card));
  }

  .ws-mv-title-group {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .ws-mv-title-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .ws-mv-title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: 1.25;
    font-weight: 600;
  }

  .ws-mv-subtitle-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .ws-mv-subtitle {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: 1.3;
  }

  .ws-mv-actions {
    display: flex;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
  }

  .ws-mv-icon-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    width: 34px;
    height: 34px;
    padding: 0;
    border: 1px solid transparent;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--muted-foreground));
  }

  .ws-mv-icon-btn:active:not(:disabled) {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .ws-mv-icon-btn.is-active {
    border-color: hsl(var(--primary) / 0.3);
    background: hsl(var(--primary) / 0.12);
    color: hsl(var(--primary));
  }

  .ws-mv-icon-btn.is-copied {
    color: hsl(var(--success));
  }

  .ws-mv-icon-btn:disabled {
    opacity: 0.4;
  }

  .ws-mv-banner {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
    padding: 6px 12px;
    border-bottom: 1px solid hsl(var(--primary) / 0.2);
    background: hsl(var(--primary) / 0.08);
    color: hsl(var(--primary));
    font-size: var(--font-size-micro);
    line-height: 1.4;
    font-weight: 500;
  }

  .ws-mv-rename-banner {
    display: flex;
    align-items: center;
    flex-shrink: 0;
    padding: 5px 12px;
    border-bottom: 1px solid hsl(var(--border));
    background: hsl(var(--muted) / 0.45);
    color: hsl(var(--muted-foreground));
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
    font-size: var(--font-size-micro);
    line-height: 1.35;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ws-mv-diff-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-shrink: 0;
    height: 38px;
    padding: 0 10px 0 12px;
    border-bottom: 1px solid hsl(var(--border));
    background: hsl(var(--background) / 0.55);
  }

  .ws-mv-diff-bar-left,
  .ws-mv-diff-bar-right {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .ws-mv-diff-inline-label {
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    font-weight: 500;
    white-space: nowrap;
  }

  .ws-mv-diff-stats {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .ws-mv-diff-nav {
    display: inline-flex;
    align-items: center;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
  }

  .ws-mv-nav-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 28px;
    height: 26px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--muted-foreground));
  }

  .ws-mv-nav-btn.is-source {
    width: 30px;
    height: 28px;
    border: 1px solid hsl(var(--border));
    background: hsl(var(--card));
  }

  .ws-mv-nav-btn:disabled {
    opacity: 0.4;
  }

  .ws-mv-hunk-counter {
    min-width: 36px;
    padding: 0 2px;
    text-align: center;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    font-variant-numeric: tabular-nums;
  }

  .ws-mv-body {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }

  .ws-mv-state {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    padding: 28px 20px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-body);
    text-align: center;
  }

  .ws-mv-state.is-error {
    color: hsl(var(--destructive));
  }

  .ws-mv-error-path {
    margin: 0;
    max-width: 100%;
    color: hsl(var(--muted-foreground));
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    word-break: break-all;
  }

  .ws-mv-error-actions {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .ws-mv-guard-card {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    margin: auto 16px;
    padding: 24px 20px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-md);
    background: hsl(var(--background) / 0.5);
    color: hsl(var(--muted-foreground));
    text-align: center;
  }

  .ws-mv-guard-title {
    margin: 0;
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    font-weight: 600;
  }

  .ws-mv-guard-hint {
    margin: 0;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .ws-mv-state-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    min-height: 34px;
    padding: 0 14px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .ws-mv-truncated-banner {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
    padding: 6px 12px;
    border-bottom: 1px solid hsl(var(--warning) / 0.25);
    background: hsl(var(--warning) / 0.08);
    color: hsl(var(--warning));
    font-size: var(--font-size-micro);
  }

  .ws-mv-image-stage {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 14px;
    min-width: 0;
    min-height: 0;
    padding: 16px;
    overflow: auto;
    background: hsl(var(--background) / 0.35);
  }

  .ws-mv-image-frame {
    display: flex;
    align-items: center;
    justify-content: center;
    max-width: 100%;
    max-height: 100%;
    padding: 10px;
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

  .ws-mv-image-preview {
    display: block;
    max-width: 100%;
    max-height: calc(var(--app-viewport-height, 100dvh) - 190px);
    object-fit: contain;
  }

  .ws-mv-lightbox-btn {
    flex-shrink: 0;
  }

  .ws-mv-code-viewer {
    flex: 1 1 0;
    min-width: 0;
    min-height: 0;
    overflow: auto;
    -webkit-overflow-scrolling: touch;
    contain: layout style;
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
    font-size: 13px;
    line-height: 1.55;
    tab-size: 2;
  }

  .ws-mv-code-lines {
    display: flex;
    flex-direction: column;
    min-width: max-content;
    padding: 8px 0 16px;
  }

  .ws-mv-code-viewer.is-word-wrap .ws-mv-code-lines {
    min-width: 0;
    width: 100%;
  }

  .ws-mv-code-line {
    display: flex;
    align-items: flex-start;
    padding: 0 12px 0 0;
  }

  .ws-mv-code-line.is-target-line {
    background: hsl(var(--primary) / 0.14);
  }

  .ws-mv-code-ln {
    flex-shrink: 0;
    min-width: 44px;
    padding: 0 10px 0 8px;
    color: hsl(var(--muted-foreground) / 0.7);
    text-align: right;
    user-select: none;
    font-variant-numeric: tabular-nums;
  }

  .ws-mv-code-line.is-target-line .ws-mv-code-ln {
    color: hsl(var(--primary));
    font-weight: 600;
  }

  .ws-mv-code-text {
    flex: 1 1 auto;
    min-width: 0;
    font-family: inherit;
    white-space: pre;
  }

  .ws-mv-code-viewer.is-word-wrap .ws-mv-code-text {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    word-break: break-word;
  }

  .ws-mv-status-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-shrink: 0;
    height: 28px;
    padding: 0 12px;
    border-top: 1px solid hsl(var(--border));
    background: hsl(var(--background) / 0.45);
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: 1;
    font-variant-numeric: tabular-nums;
  }

  .ws-mv-status-left,
  .ws-mv-status-right {
    display: flex;
    align-items: center;
    gap: 5px;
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
