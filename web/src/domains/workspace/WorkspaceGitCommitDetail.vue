<template>
  <div
    class="ws-gg-detail"
    :class="{ 'is-narrow': narrow }"
    data-testid="ws-gg-detail-panel"
    :aria-label="t('workspace.gitGraph.detailCommitLabel')"
  >
    <div class="ws-gg-detail-main">
      <div v-if="loading && !detail" class="ws-gg-detail-state" data-testid="ws-gg-detail-loading">
        <LoaderCircle class="ws-gg-detail-spin" :size="16" aria-hidden="true" />
        <span>{{ t("workspace.gitGraph.detailLoading") }}</span>
      </div>

      <div
        v-else-if="error && !detail"
        class="ws-gg-detail-state is-error"
        data-testid="ws-gg-detail-error"
      >
        <AlertCircle :size="16" aria-hidden="true" />
        <span>{{ t("workspace.gitGraph.detailLoadError") }}</span>
        <button
          type="button"
          class="ws-gg-detail-retry-btn"
          data-testid="ws-gg-detail-retry"
          @click="emit('retry')"
        >
          {{ t("workspace.sidebar.retry") }}
        </button>
      </div>

      <div v-else-if="detail" class="ws-gg-detail-content">
        <section class="ws-gg-detail-meta-col">
          <dl class="ws-gg-detail-meta">
            <div class="ws-gg-detail-meta-row">
              <dt>{{ t("workspace.gitGraph.detailCommitLabel") }}:</dt>
              <dd class="ws-gg-detail-sha-row">
                <span class="ws-gg-detail-mono ws-gg-detail-break">{{ detail.sha }}</span>
                <button
                  type="button"
                  class="ws-gg-detail-copy-btn"
                  :class="{ 'is-copied': copiedSha === detail.sha }"
                  :title="
                    copiedSha === detail.sha
                      ? t('workspace.gitGraph.copiedSha', { sha: displayShortSha })
                      : t('workspace.gitGraph.copySha', { sha: detail.sha })
                  "
                  :aria-label="
                    copiedSha === detail.sha
                      ? t('workspace.gitGraph.copiedSha', { sha: displayShortSha })
                      : t('workspace.gitGraph.copySha', { sha: detail.sha })
                  "
                  data-testid="ws-gg-detail-copy-sha"
                  @click="copyFullSha(detail.sha)"
                >
                  <Check v-if="copiedSha === detail.sha" :size="11" aria-hidden="true" />
                  <Copy v-else :size="11" aria-hidden="true" />
                </button>
              </dd>
            </div>

            <div class="ws-gg-detail-meta-row">
              <dt>{{ t("workspace.gitGraph.detailParentsLabel") }}:</dt>
              <dd class="ws-gg-detail-parents">
                <span
                  v-if="detail.parents.length === 0"
                  class="ws-gg-detail-root-pill"
                  data-testid="ws-gg-detail-root"
                >
                  {{ t("workspace.gitGraph.rootCommitNoParent") }}
                </span>
                <template v-else>
                  <button
                    v-for="parentSha in detail.parents"
                    :key="parentSha"
                    type="button"
                    class="ws-gg-parent-link ws-gg-detail-mono"
                    :title="parentSha"
                    data-testid="ws-gg-parent-sha"
                    @click="emit('select-parent', parentSha)"
                  >
                    {{ parentSha }}
                  </button>
                </template>
              </dd>
            </div>

            <div class="ws-gg-detail-meta-row">
              <dt>{{ t("workspace.gitGraph.detailAuthorLabel") }}:</dt>
              <dd>{{ formatPerson(detail.authorName, detail.authorEmail) }}</dd>
            </div>

            <div v-if="showCommitterRow" class="ws-gg-detail-meta-row">
              <dt>{{ t("workspace.gitGraph.detailCommitterLabel") }}:</dt>
              <dd>
                <span>{{ formatPerson(detail.committerName, detail.committerEmail) }}</span>
                <template v-if="detail.committedAt !== detail.authoredAt">
                  <span class="ws-gg-detail-sep">·</span>
                  <span class="ws-gg-detail-muted">{{ formatFullDate(detail.committedAt) }}</span>
                </template>
              </dd>
            </div>

            <div class="ws-gg-detail-meta-row">
              <dt>{{ t("workspace.gitGraph.colDate") }}:</dt>
              <dd>{{ formatFullDate(detail.authoredAt) }}</dd>
            </div>
          </dl>

          <div v-if="detail.refs.length > 0" class="ws-gg-detail-refs">
            <span
              v-for="refItem in detail.refs"
              :key="refItem.fullName"
              class="ws-gg-detail-ref"
              :class="refBadgeClass(refItem)"
              :title="formatRefBadgeTitle(refItem)"
            >
              <span class="ws-gg-detail-ref-name">{{ refItem.name }}</span>
              <span
                v-if="hasOtherWorktreeCheckout(refItem)"
                class="ws-gg-worktree-badge"
                :title="formatWorktreeTooltip(refItem.checkedOutWorktree!)"
                data-testid="ws-gg-worktree-badge"
              >
                <FolderGit2 :size="10" aria-hidden="true" />
                <span>{{ formatWorktreeLabel(refItem.checkedOutWorktree!) }}</span>
              </span>
            </span>
          </div>

          <p
            v-if="parentOutOfViewHint"
            class="ws-gg-parent-hint"
            data-testid="ws-gg-parent-out-of-view"
          >
            {{ t("workspace.gitGraph.parentNotInLoadedList") }}
          </p>

          <div class="ws-gg-detail-message">
            <p class="ws-gg-detail-subject">{{ displaySubject }}</p>
            <pre
              v-if="detail.body.trim()"
              class="ws-gg-detail-body"
              data-testid="ws-gg-detail-body"
              >{{ detail.body }}</pre>
          </div>

          <div class="ws-gg-detail-summary-stats">
            <span>{{ t("workspace.gitGraph.filesChanged", { count: detail.totalFiles }) }}</span>
            <span v-if="detail.stats.insertions > 0" class="ws-gg-detail-stat-add">
              +{{ detail.stats.insertions }}
            </span>
            <span v-if="detail.stats.deletions > 0" class="ws-gg-detail-stat-del">
              -{{ detail.stats.deletions }}
            </span>
          </div>
        </section>

        <section class="ws-gg-detail-files-col">
          <div
            v-if="detail.parents.length > 1"
            class="ws-gg-parent-diff-bar"
            role="group"
            :aria-label="t('workspace.gitGraph.parentDiffLabel')"
            data-testid="ws-gg-parent-diff-bar"
          >
            <span class="ws-gg-parent-diff-label">
              {{ t("workspace.gitGraph.parentDiffLabel") }}
            </span>
            <div class="ws-gg-parent-diff-tabs">
              <button
                v-for="(parentSha, idx) in detail.parents"
                :key="`${idx}-${parentSha}`"
                type="button"
                class="ws-gg-parent-diff-tab"
                :class="{ 'is-active': activeParentIndex === idx }"
                :aria-pressed="activeParentIndex === idx"
                :data-parent-index="idx"
                :title="parentSha"
                data-testid="ws-gg-parent-diff-tab"
                @click="emit('select-parent-index', idx)"
              >
                {{
                  t("workspace.gitGraph.parentDiffTab", {
                    index: idx + 1,
                    sha: parentSha.slice(0, 8),
                  })
                }}
              </button>
            </div>
          </div>

          <WorkspaceGitChangedFiles
            ref="filesRef"
            variant="inline"
            :view-mode="activeViewMode"
            :show-filter="filterOpen"
            :files="detail.files"
            :total-files="detail.totalFiles"
            :truncated="detail.truncated"
            :stats="detail.stats"
            mode="commit"
            @select-file="onSelectCommitFile"
            @view-snapshot="onViewSnapshot"
            @view-working-file="onViewWorkingFile"
            @view-file-history="onViewFileHistory"
            @update:view-mode="setViewMode"
          />
        </section>
      </div>
    </div>

    <div class="ws-gg-detail-rail" role="toolbar">
      <button
        type="button"
        class="ws-gg-detail-rail-btn"
        :title="t('workspace.gitGraph.detailClose')"
        :aria-label="t('workspace.gitGraph.detailClose')"
        data-testid="ws-gg-detail-close"
        @click="emit('close')"
      >
        <X :size="14" aria-hidden="true" />
      </button>

      <button
        v-if="canQuoteToChat && displayShortSha"
        type="button"
        class="ws-gg-detail-rail-btn"
        :title="t('workspace.gitGraph.quoteCommitTooltip')"
        :aria-label="t('workspace.gitGraph.quoteCommitTooltip')"
        data-testid="ws-git-detail-quote-commit"
        @click="onQuoteCommit"
      >
        <MessageSquareQuote :size="13" aria-hidden="true" />
      </button>

      <template v-if="detail">
        <button
          type="button"
          class="ws-gg-detail-rail-btn"
          :class="{ 'is-active': activeViewMode === 'tree' }"
          :title="t('workspace.gitGraph.filesViewTree')"
          :aria-label="t('workspace.gitGraph.filesViewTree')"
          :aria-pressed="activeViewMode === 'tree'"
          data-testid="ws-gg-detail-view-tree"
          @click="setViewMode('tree')"
        >
          <FolderTree :size="13" aria-hidden="true" />
        </button>

        <button
          type="button"
          class="ws-gg-detail-rail-btn"
          :class="{ 'is-active': activeViewMode === 'list' }"
          :title="t('workspace.gitGraph.filesViewList')"
          :aria-label="t('workspace.gitGraph.filesViewList')"
          :aria-pressed="activeViewMode === 'list'"
          data-testid="ws-gg-detail-view-list"
          @click="setViewMode('list')"
        >
          <List :size="13" aria-hidden="true" />
        </button>

        <span class="ws-gg-detail-rail-sep" aria-hidden="true" />

        <button
          v-if="activeViewMode === 'tree' && hasDirs"
          type="button"
          class="ws-gg-detail-rail-btn"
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
          data-testid="ws-gg-detail-expand-toggle"
          @click="onToggleExpandAll"
        >
          <ChevronsDownUp v-if="allDirsExpanded" :size="13" aria-hidden="true" />
          <ChevronsUpDown v-else :size="13" aria-hidden="true" />
        </button>

        <button
          type="button"
          class="ws-gg-detail-rail-btn"
          :class="{ 'is-active': filterOpen }"
          :title="t('workspace.gitGraph.filesFilterPlaceholder')"
          :aria-label="t('workspace.gitGraph.filesFilterPlaceholder')"
          :aria-pressed="filterOpen"
          data-testid="ws-gg-detail-filter-toggle"
          @click="onToggleFilter"
        >
          <Search :size="13" aria-hidden="true" />
        </button>
      </template>
    </div>
  </div>
</template>

<script setup lang="ts">
  import {
    AlertCircle,
    Check,
    ChevronsDownUp,
    ChevronsUpDown,
    Copy,
    FolderGit2,
    FolderTree,
    List,
    LoaderCircle,
    MessageSquareQuote,
    Search,
    X,
  } from "@lucide/vue";
  import { computed, getCurrentScope, onScopeDispose, ref } from "vue";

  import type {
    WorkspaceGitCheckedOutWorktree,
    WorkspaceGitCommit,
    WorkspaceGitCommitDetailResponse,
    WorkspaceGitCommitFile,
    WorkspaceGitCommitRef,
  } from "@/services/workspaceFilesApi";
  import { copyText } from "@/utils/clipboard";
  import { formatDateTime } from "@/utils/time";
  import type { GitChangedFileLike } from "./gitFileTree";
  import { formatWorkspaceCommitReference } from "./workspaceContextMenu";
  import WorkspaceGitChangedFiles from "./WorkspaceGitChangedFiles.vue";
  import { useWorkspaceText } from "./workspaceI18n";
  import { normalizeRelativePath } from "./workspacePaths";

  const FILES_VIEW_MODE_STORAGE_KEY = "conflua.gitGraph.filesViewMode";

  function readStoredViewMode(): "tree" | "list" {
    if (typeof window === "undefined") {
      return "tree";
    }
    try {
      return window.localStorage?.getItem(FILES_VIEW_MODE_STORAGE_KEY) === "list" ? "list" : "tree";
    } catch {
      return "tree";
    }
  }

  function writeStoredViewMode(mode: "tree" | "list"): void {
    if (typeof window === "undefined") {
      return;
    }
    try {
      window.localStorage?.setItem(FILES_VIEW_MODE_STORAGE_KEY, mode);
    } catch {
      // Ignore storage errors in restricted environments.
    }
  }

  const props = withDefaults(
    defineProps<{
      detail: WorkspaceGitCommitDetailResponse | null;
      loading: boolean;
      error: unknown;
      selectedSha: string | null;
      selectedCommitSummary?: WorkspaceGitCommit | null;
      selectedParentIndex?: number;
      parentOutOfViewHint?: boolean;
      canQuoteToChat?: boolean;
      narrow?: boolean;
      filesViewMode?: "tree" | "list";
    }>(),
    {
      selectedCommitSummary: null,
      selectedParentIndex: 0,
      parentOutOfViewHint: false,
      canQuoteToChat: false,
      narrow: false,
      filesViewMode: undefined,
    },
  );

  const emit = defineEmits<{
    (e: "close"): void;
    (e: "retry"): void;
    (e: "select-parent", sha: string): void;
    (e: "select-parent-index", index: number): void;
    (e: "open-commit-diff", file: WorkspaceGitCommitFile): void;
    (e: "open-commit-file", file: WorkspaceGitCommitFile): void;
    (e: "open-working-file", file: WorkspaceGitCommitFile): void;
    (e: "view-file-history", file: WorkspaceGitCommitFile): void;
    (e: "quote-commit", text: string): void;
    (e: "update:files-view-mode", mode: "tree" | "list"): void;
  }>();

  const t = useWorkspaceText();
  const filesRef = ref<InstanceType<typeof WorkspaceGitChangedFiles> | null>(null);
  const internalViewMode = ref<"tree" | "list">(readStoredViewMode());
  const filterOpen = ref(false);
  const copiedSha = ref<string | null>(null);
  let copyTimer: ReturnType<typeof setTimeout> | null = null;

  const activeViewMode = computed<"tree" | "list">(
    () => props.filesViewMode ?? internalViewMode.value,
  );

  const displaySha = computed(
    () => props.detail?.sha ?? props.selectedCommitSummary?.sha ?? props.selectedSha ?? "",
  );
  const displayShortSha = computed(
    () =>
      props.detail?.shortSha ??
      props.selectedCommitSummary?.shortSha ??
      displaySha.value.slice(0, 8),
  );
  const displaySubject = computed(() => {
    const raw = props.detail?.subject ?? props.selectedCommitSummary?.subject ?? "";
    return raw || t("workspace.gitGraph.noSubject");
  });

  const activeParentIndex = computed(
    () => props.detail?.parentIndex ?? props.selectedParentIndex ?? 0,
  );

  const showCommitterRow = computed(() => {
    const d = props.detail;
    if (!d) {
      return false;
    }
    return (
      d.committerName !== d.authorName ||
      d.committerEmail !== d.authorEmail ||
      d.committedAt !== d.authoredAt
    );
  });

  const hasDirs = computed(() =>
    (props.detail?.files ?? []).some((file) => normalizeRelativePath(file.path).includes("/")),
  );

  const allDirsExpanded = computed(() => {
    const exposed = filesRef.value as { allDirsExpanded?: boolean } | null;
    return exposed?.allDirsExpanded ?? true;
  });

  function setViewMode(mode: "tree" | "list"): void {
    internalViewMode.value = mode;
    writeStoredViewMode(mode);
    emit("update:files-view-mode", mode);
  }

  function onToggleExpandAll(): void {
    filesRef.value?.toggleExpandAllDirs();
  }

  function onToggleFilter(): void {
    if (filterOpen.value) {
      filterOpen.value = false;
      const exposed = filesRef.value as { filterQuery?: string } | null;
      if (exposed && "filterQuery" in exposed) {
        exposed.filterQuery = "";
      }
    } else {
      filterOpen.value = true;
    }
  }

  function hasOtherWorktreeCheckout(item: WorkspaceGitCommitRef): boolean {
    return Boolean(
      item.kind === "local" && item.checkedOutWorktree && !item.checkedOutWorktree.isCurrentRoot,
    );
  }

  function formatWorktreeLabel(wt: WorkspaceGitCheckedOutWorktree): string {
    if (wt.isMain) {
      return t("workspace.gitGraph.worktreeMainShort");
    }
    return wt.channelName?.trim() || wt.label;
  }

  function formatWorktreeTooltip(wt: WorkspaceGitCheckedOutWorktree): string {
    if (wt.isMain) {
      return t("workspace.gitGraph.worktreeTooltipMain", { label: wt.label });
    }
    if (wt.channelName?.trim()) {
      return t("workspace.gitGraph.worktreeTooltipChannel", { channel: wt.channelName.trim() });
    }
    return t("workspace.gitGraph.worktreeTooltipExternal", { label: wt.label });
  }

  function formatRefBadgeTitle(item: WorkspaceGitCommitRef): string {
    if (hasOtherWorktreeCheckout(item)) {
      return `${item.fullName} · ${formatWorktreeTooltip(item.checkedOutWorktree!)}`;
    }
    return item.fullName;
  }

  function refBadgeClass(item: WorkspaceGitCommitRef): Record<string, boolean> {
    return {
      "is-local": item.kind === "local",
      "is-remote": item.kind === "remote",
      "is-tag": item.kind === "tag",
      "is-head": item.isHead,
      "has-worktree": hasOtherWorktreeCheckout(item),
    };
  }

  function onQuoteCommit(): void {
    if (!props.canQuoteToChat || !displayShortSha.value) {
      return;
    }
    const text = formatWorkspaceCommitReference({
      shortSha: displayShortSha.value,
      subject: props.detail?.subject ?? props.selectedCommitSummary?.subject ?? "",
    });
    if (text) {
      emit("quote-commit", text);
    }
  }

  function formatPerson(name: string, email: string): string {
    return email ? `${name} <${email}>` : name;
  }

  function formatFullDate(iso: string): string {
    if (!iso || Number.isNaN(Date.parse(iso))) {
      return iso;
    }
    return formatDateTime(iso);
  }

  function asCommitFile(file: GitChangedFileLike): WorkspaceGitCommitFile {
    return {
      path: file.path,
      oldPath: file.oldPath ?? null,
      status: file.status,
      insertions: file.insertions,
      deletions: file.deletions,
      isBinary: Boolean(file.isBinary),
    };
  }

  function onSelectCommitFile(file: GitChangedFileLike): void {
    emit("open-commit-diff", asCommitFile(file));
  }

  function onViewSnapshot(file: GitChangedFileLike): void {
    emit("open-commit-file", asCommitFile(file));
  }

  function onViewWorkingFile(file: GitChangedFileLike): void {
    emit("open-working-file", asCommitFile(file));
  }

  function onViewFileHistory(file: GitChangedFileLike): void {
    emit("view-file-history", asCommitFile(file));
  }

  async function copyFullSha(sha: string): Promise<void> {
    try {
      await copyText(sha);
      copiedSha.value = sha;
      if (copyTimer !== null) {
        clearTimeout(copyTimer);
      }
      copyTimer = setTimeout(() => {
        copyTimer = null;
        if (copiedSha.value === sha) {
          copiedSha.value = null;
        }
      }, 1600);
    } catch {
      // Clipboard unavailable in restricted browser context.
    }
  }

  if (getCurrentScope()) {
    onScopeDispose(() => {
      if (copyTimer !== null) {
        clearTimeout(copyTimer);
        copyTimer = null;
      }
    });
  }
</script>

<style scoped>
  .ws-gg-detail {
    display: flex;
    flex: 1 1 0;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }

  .ws-gg-detail-main {
    display: flex;
    flex: 1 1 0;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }

  .ws-gg-detail-state {
    display: flex;
    flex: 1 1 0;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 18px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
  }

  .ws-gg-detail-state.is-error {
    color: hsl(var(--destructive));
  }

  .ws-gg-detail-retry-btn {
    padding: 3px 9px;
    border: 1px solid hsl(var(--destructive) / 0.4);
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--destructive));
    font-size: var(--font-size-caption);
    font-weight: 500;
    cursor: pointer;
  }

  .ws-gg-detail-content {
    display: flex;
    flex: 1 1 0;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }

  .ws-gg-detail.is-narrow .ws-gg-detail-content {
    flex-direction: column;
  }

  .ws-gg-detail-meta-col {
    display: flex;
    flex: 0 0 46%;
    flex-direction: column;
    gap: 8px;
    min-width: 220px;
    max-width: 540px;
    padding: 10px 14px;
    border-right: 1px solid hsl(var(--border) / 0.65);
    overflow-y: auto;
  }

  .ws-gg-detail.is-narrow .ws-gg-detail-meta-col {
    flex: 0 1 46%;
    max-width: none;
    border-right: 0;
    border-bottom: 1px solid hsl(var(--border) / 0.65);
  }

  .ws-gg-detail-meta {
    display: flex;
    flex-direction: column;
    gap: 3px;
    margin: 0;
    font-size: var(--font-size-caption);
    line-height: 1.45;
  }

  .ws-gg-detail-meta-row {
    display: flex;
    align-items: baseline;
    gap: 6px;
    min-width: 0;
  }

  .ws-gg-detail-meta-row dt {
    flex-shrink: 0;
    color: hsl(var(--foreground));
    font-weight: 600;
  }

  .ws-gg-detail-meta-row dd {
    min-width: 0;
    margin: 0;
    color: hsl(var(--foreground) / 0.9);
    word-break: break-word;
  }

  .ws-gg-detail-sha-row {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px;
  }

  .ws-gg-detail-copy-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 18px;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--muted-foreground));
    cursor: pointer;
  }

  .ws-gg-detail-copy-btn:hover {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .ws-gg-detail-copy-btn.is-copied {
    color: hsl(var(--success));
  }

  .ws-gg-detail-mono {
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
    font-size: var(--font-size-micro);
  }

  .ws-gg-detail-break {
    word-break: break-all;
  }

  .ws-gg-detail-sep {
    margin: 0 5px;
    color: hsl(var(--muted-foreground));
  }

  .ws-gg-detail-muted {
    color: hsl(var(--muted-foreground));
  }

  .ws-gg-detail-parents {
    display: inline-flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }

  .ws-gg-parent-link {
    padding: 0;
    border: 0;
    background: transparent;
    color: hsl(var(--primary));
    text-decoration: underline;
    text-underline-offset: 2px;
    word-break: break-all;
    text-align: left;
    cursor: pointer;
  }

  .ws-gg-parent-link:hover {
    opacity: 0.85;
  }

  .ws-gg-detail-root-pill {
    display: inline-flex;
    align-items: center;
    height: 18px;
    padding: 0 6px;
    border-radius: var(--radius-xs);
    background: hsl(var(--muted));
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
  }

  .ws-gg-detail-refs {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
  }

  .ws-gg-detail-ref {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    max-width: 180px;
    height: 18px;
    padding: 0 6px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    font-size: var(--font-size-micro);
    line-height: 1;
    font-weight: 500;
    white-space: nowrap;
    overflow: hidden;
  }

  .ws-gg-detail-ref.has-worktree {
    max-width: 268px;
  }

  .ws-gg-detail-ref-name {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .ws-gg-worktree-badge {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    flex-shrink: 0;
    max-width: 96px;
    height: 14px;
    padding: 0 4px;
    border-radius: 3px;
    background: hsl(var(--background) / 0.78);
    color: hsl(var(--foreground));
    font-size: var(--font-size-micro);
    line-height: 1;
    font-weight: 500;
    overflow: hidden;
  }

  .ws-gg-worktree-badge > span {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .ws-gg-detail-ref.is-local {
    border-color: var(--ws-git-badge-local-border);
    background: var(--ws-git-badge-local-bg);
    color: var(--ws-git-badge-local-fg);
  }

  .ws-gg-detail-ref.is-remote {
    border-color: var(--ws-git-badge-remote-border);
    background: var(--ws-git-badge-remote-bg);
    color: var(--ws-git-badge-remote-fg);
  }

  .ws-gg-detail-ref.is-tag {
    border-color: var(--ws-git-badge-tag-border);
    background: var(--ws-git-badge-tag-bg);
    color: var(--ws-git-badge-tag-fg);
  }

  .ws-gg-detail-ref.is-head {
    border-color: var(--ws-git-badge-head-border);
    background: var(--ws-git-badge-head-bg);
    color: var(--ws-git-badge-head-fg);
    font-weight: 600;
  }

  .ws-gg-parent-hint {
    margin: 0;
    padding: 5px 8px;
    border-radius: var(--radius-xs);
    background: hsl(var(--warning) / 0.1);
    color: hsl(var(--warning));
    font-size: var(--font-size-micro);
    line-height: 1.4;
  }

  .ws-gg-detail-message {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding-top: 4px;
  }

  .ws-gg-detail-subject {
    margin: 0;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    font-weight: 500;
    line-height: 1.5;
    word-break: break-word;
  }

  .ws-gg-detail-body {
    margin: 0;
    color: hsl(var(--foreground) / 0.85);
    font-family: inherit;
    font-size: var(--font-size-caption);
    line-height: 1.55;
    white-space: pre-wrap;
    word-break: break-word;
  }

  .ws-gg-detail-summary-stats {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: auto;
    padding-top: 6px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    font-variant-numeric: tabular-nums;
  }

  .ws-gg-detail-stat-add {
    color: hsl(var(--success));
    font-weight: 500;
  }

  .ws-gg-detail-stat-del {
    color: hsl(var(--destructive));
    font-weight: 500;
  }

  .ws-gg-detail-files-col {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }

  .ws-gg-parent-diff-bar {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
    flex-wrap: wrap;
    padding: 5px 10px;
    border-bottom: 1px solid hsl(var(--border) / 0.65);
    background: hsl(var(--background) / 0.35);
    font-size: var(--font-size-micro);
  }

  .ws-gg-parent-diff-label {
    color: hsl(var(--muted-foreground));
    font-weight: 500;
  }

  .ws-gg-parent-diff-tabs {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-wrap: wrap;
  }

  .ws-gg-parent-diff-tab {
    height: 20px;
    padding: 0 7px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--muted-foreground));
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
    font-size: var(--font-size-micro);
    line-height: 1;
    cursor: pointer;
  }

  .ws-gg-parent-diff-tab:hover {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .ws-gg-parent-diff-tab.is-active {
    border-color: hsl(var(--primary) / 0.45);
    background: hsl(var(--primary) / 0.14);
    color: hsl(var(--primary));
    font-weight: 600;
  }

  .ws-gg-detail-rail {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
    width: 30px;
    padding: 5px 3px;
    border-left: 1px solid hsl(var(--border) / 0.65);
    background: hsl(var(--card) / 0.55);
  }

  .ws-gg-detail-rail-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    border: 1px solid transparent;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--muted-foreground));
    cursor: pointer;
  }

  .ws-gg-detail-rail-btn:hover {
    border-color: hsl(var(--border));
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .ws-gg-detail-rail-btn.is-active {
    border-color: hsl(var(--primary) / 0.35);
    background: hsl(var(--primary) / 0.14);
    color: hsl(var(--primary));
  }

  .ws-gg-detail-rail-sep {
    width: 14px;
    height: 1px;
    margin: 2px 0;
    background: hsl(var(--border) / 0.7);
  }

  .ws-gg-detail-copy-btn:focus-visible,
  .ws-gg-parent-link:focus-visible,
  .ws-gg-parent-diff-tab:focus-visible,
  .ws-gg-detail-rail-btn:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -1px;
  }

  .ws-gg-detail-spin {
    animation: ws-gg-detail-spin 0.9s linear infinite;
  }

  @keyframes ws-gg-detail-spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }
</style>
