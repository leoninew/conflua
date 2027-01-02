<template>
  <AppSheet
    :open="sheetOpen"
    :title="t('workspace.mobile.gitCommitSheetTitle')"
    content-class="mgcs-sheet"
    @close="onSheetClose"
  >
    <div class="mgcs-container" data-testid="mobile-git-commit-sheet">
      <div class="mgcs-summary">
        <p class="mgcs-subject" data-testid="mobile-git-sheet-subject">{{ displaySubject }}</p>

        <div class="mgcs-sha-bar">
          <code class="mgcs-short-sha">{{ displayShortSha }}</code>
          <button
            v-if="displaySha"
            type="button"
            class="mgcs-copy-sha-btn"
            :class="{ 'is-copied': copiedSha === displaySha }"
            :aria-label="
              copiedSha === displaySha
                ? t('workspace.gitGraph.copiedSha', { sha: displayShortSha })
                : t('workspace.gitGraph.copySha', { sha: displaySha })
            "
            :title="
              copiedSha === displaySha
                ? t('workspace.gitGraph.copiedSha', { sha: displayShortSha })
                : t('workspace.gitGraph.copySha', { sha: displaySha })
            "
            data-testid="mobile-git-sheet-copy-sha"
            @click="copyFullSha(displaySha)"
          >
            <Check v-if="copiedSha === displaySha" :size="13" aria-hidden="true" />
            <Copy v-else :size="13" aria-hidden="true" />
            <span>
              {{
                copiedSha === displaySha
                  ? t("workspace.mobile.copiedContent")
                  : t("workspace.gitGraph.menuCopyFullSha")
              }}
            </span>
          </button>
        </div>

        <div v-if="displayedRefs.length > 0" class="mgcs-refs">
          <span
            v-for="refItem in displayedRefs"
            :key="refItem.fullName"
            class="mgcs-ref-pill"
            :class="refBadgeClass(refItem)"
          >
            <span class="mgcs-ref-name">{{ refItem.name }}</span>
            <span
              v-if="hasOtherWorktreeCheckout(refItem)"
              class="mgcs-wt-badge"
              :title="formatWorktreeTooltip(refItem.checkedOutWorktree!)"
              data-testid="mobile-git-sheet-worktree-badge"
            >
              <FolderGit2 :size="10" aria-hidden="true" />
              <span>{{ formatWorktreeLabel(refItem.checkedOutWorktree!) }}</span>
            </span>
          </span>
        </div>
      </div>

      <div v-if="loading && !detail" class="mgcs-state" data-testid="mobile-git-sheet-loading">
        <LoaderCircle class="mgcs-spin" :size="18" aria-hidden="true" />
        <span>{{ t("workspace.gitGraph.detailLoading") }}</span>
      </div>

      <div
        v-else-if="error && !detail"
        class="mgcs-state is-error"
        data-testid="mobile-git-sheet-error"
      >
        <AlertCircle :size="18" aria-hidden="true" />
        <span>{{ t("workspace.gitGraph.detailLoadError") }}</span>
        <button
          type="button"
          class="mgcs-retry-btn"
          data-testid="mobile-git-sheet-retry"
          @click="emit('retry')"
        >
          {{ t("workspace.sidebar.retry") }}
        </button>
      </div>

      <div v-else-if="detail" class="mgcs-detail" data-testid="mobile-git-sheet-body">
        <dl class="mgcs-meta">
          <div class="mgcs-meta-row">
            <dt>{{ t("workspace.gitGraph.detailCommitLabel") }}</dt>
            <dd class="mgcs-mono mgcs-break">{{ detail.sha }}</dd>
          </div>
          <div class="mgcs-meta-row">
            <dt>{{ t("workspace.gitGraph.detailAuthorLabel") }}</dt>
            <dd>
              <span>{{ formatPerson(detail.authorName, detail.authorEmail) }}</span>
              <span class="mgcs-meta-time">{{ formatFullDate(detail.authoredAt) }}</span>
            </dd>
          </div>
          <div v-if="showCommitterRow" class="mgcs-meta-row">
            <dt>{{ t("workspace.gitGraph.detailCommitterLabel") }}</dt>
            <dd>
              <span>{{ formatPerson(detail.committerName, detail.committerEmail) }}</span>
              <span class="mgcs-meta-time">{{ formatFullDate(detail.committedAt) }}</span>
            </dd>
          </div>
          <div class="mgcs-meta-row">
            <dt>{{ t("workspace.gitGraph.detailParentsLabel") }}</dt>
            <dd class="mgcs-parents">
              <span
                v-if="detail.parents.length === 0"
                class="mgcs-root-pill"
                data-testid="mobile-git-sheet-root"
              >
                {{ t("workspace.gitGraph.rootCommitNoParent") }}
              </span>
              <template v-else>
                <button
                  v-for="parentSha in detail.parents"
                  :key="parentSha"
                  type="button"
                  class="mgcs-parent-btn"
                  :title="parentSha"
                  :data-parent-sha="parentSha"
                  data-testid="mobile-git-sheet-parent-btn"
                  @click="emit('select-parent', parentSha)"
                >
                  {{ parentSha.slice(0, 8) }}
                </button>
              </template>
            </dd>
          </div>
        </dl>

        <p
          v-if="parentOutOfViewHint"
          class="mgcs-parent-hint"
          data-testid="mobile-git-sheet-parent-hint"
        >
          {{ t("workspace.gitGraph.parentNotInLoadedList") }}
        </p>

        <pre
          v-if="detail.body.trim()"
          class="mgcs-commit-body"
          data-testid="mobile-git-sheet-commit-body"
          >{{ detail.body }}</pre>

        <div
          v-if="detail.parents.length > 1"
          class="mgcs-parent-diff-bar"
          role="group"
          :aria-label="t('workspace.gitGraph.parentDiffLabel')"
          data-testid="mobile-git-sheet-parent-diff-bar"
        >
          <span class="mgcs-parent-diff-label">{{ t("workspace.gitGraph.parentDiffLabel") }}</span>
          <div class="mgcs-parent-diff-tabs">
            <button
              v-for="(parentSha, idx) in detail.parents"
              :key="`${idx}-${parentSha}`"
              type="button"
              class="mgcs-parent-diff-tab"
              :class="{ 'is-active': activeParentIndex === idx }"
              :aria-pressed="activeParentIndex === idx"
              :data-parent-index="idx"
              data-testid="mobile-git-sheet-parent-diff-tab"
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
          :files="detail.files"
          :total-files="detail.totalFiles"
          :truncated="detail.truncated"
          :stats="detail.stats"
          mode="commit"
          :show-context-menu="false"
          :can-view-snapshot="false"
          :can-view-file-history="false"
          :mobile="true"
          @select-file="onSelectFile"
        />
      </div>
    </div>
  </AppSheet>
</template>

<script setup lang="ts">
  import { AlertCircle, Check, Copy, FolderGit2, LoaderCircle } from "@lucide/vue";
  import { computed, getCurrentScope, onScopeDispose, ref } from "vue";

  import AppSheet from "@/components/AppSheet.vue";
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
  import WorkspaceGitChangedFiles from "./WorkspaceGitChangedFiles.vue";
  import { useWorkspaceText } from "./workspaceI18n";

  const props = withDefaults(
    defineProps<{
      open: boolean;
      active?: boolean;
      detail: WorkspaceGitCommitDetailResponse | null;
      loading: boolean;
      error: unknown;
      selectedSha: string | null;
      selectedCommitSummary?: WorkspaceGitCommit | null;
      selectedParentIndex?: number;
      parentOutOfViewHint?: boolean;
    }>(),
    {
      active: true,
      selectedCommitSummary: null,
      selectedParentIndex: 0,
      parentOutOfViewHint: false,
    },
  );

  const emit = defineEmits<{
    (e: "close"): void;
    (e: "retry"): void;
    (e: "select-parent", sha: string): void;
    (e: "select-parent-index", index: number): void;
    (
      e: "open-commit-diff",
      payload: {
        file: WorkspaceGitCommitFile;
        parentIndex: number;
        parentSha: string | null;
      },
    ): void;
  }>();

  const t = useWorkspaceText();
  const copiedSha = ref<string | null>(null);
  let copyTimer: ReturnType<typeof setTimeout> | null = null;

  const sheetOpen = computed(() => props.active && props.open);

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
  const displayedRefs = computed(
    () => props.detail?.refs ?? props.selectedCommitSummary?.refs ?? [],
  );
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

  function refBadgeClass(item: WorkspaceGitCommitRef): Record<string, boolean> {
    return {
      "is-local": item.kind === "local",
      "is-remote": item.kind === "remote",
      "is-tag": item.kind === "tag",
      "is-head": item.isHead,
    };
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

  function onSheetClose(): void {
    if (props.active && props.open) {
      emit("close");
    }
  }

  function onSelectFile(file: GitChangedFileLike): void {
    const detail = props.detail;
    const parentIndex = activeParentIndex.value;
    const parentSha =
      detail?.parentSha ??
      (detail && parentIndex >= 0 && parentIndex < detail.parents.length
        ? (detail.parents[parentIndex] ?? null)
        : null);
    emit("open-commit-diff", {
      file: {
        path: file.path,
        oldPath: file.oldPath ?? null,
        status: file.status,
        insertions: file.insertions,
        deletions: file.deletions,
        isBinary: Boolean(file.isBinary),
      },
      parentIndex,
      parentSha,
    });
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
      // Clipboard unavailable in restricted context.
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

  defineExpose({
    sheetOpen,
    copiedSha,
    copyFullSha,
    onSelectFile,
    onSheetClose,
  });
</script>

<style scoped>
  .mgcs-container {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding-bottom: 8px;
  }

  .mgcs-summary {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .mgcs-subject {
    margin: 0;
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: 1.45;
    font-weight: 600;
    word-break: break-word;
  }

  .mgcs-sha-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .mgcs-short-sha,
  .mgcs-mono {
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
  }

  .mgcs-short-sha {
    padding: 3px 8px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--muted) / 0.55);
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .mgcs-copy-sha-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 36px;
    padding: 0 12px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .mgcs-copy-sha-btn:active {
    background: hsl(var(--muted));
  }

  .mgcs-copy-sha-btn.is-copied {
    border-color: hsl(var(--success) / 0.45);
    background: hsl(var(--success) / 0.12);
    color: hsl(var(--success));
  }

  .mgcs-refs {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .mgcs-ref-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    max-width: 100%;
    padding: 2px 7px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    font-size: var(--font-size-micro);
    line-height: 1.35;
    font-weight: 500;
    overflow: hidden;
  }

  .mgcs-ref-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .mgcs-ref-pill.is-local {
    border-color: hsl(var(--primary) / 0.3);
    background: hsl(var(--primary) / 0.12);
    color: hsl(var(--primary));
  }

  .mgcs-ref-pill.is-remote {
    border-color: hsl(var(--success) / 0.32);
    background: hsl(var(--success) / 0.12);
    color: hsl(var(--success));
  }

  .mgcs-ref-pill.is-tag {
    border-color: hsl(var(--warning) / 0.32);
    background: hsl(var(--warning) / 0.12);
    color: hsl(var(--warning));
  }

  .mgcs-ref-pill.is-head {
    border-color: hsl(var(--primary));
    background: hsl(var(--primary));
    color: hsl(var(--primary-foreground));
  }

  .mgcs-wt-badge {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    flex-shrink: 0;
    max-width: 112px;
    padding: 0 4px;
    border-radius: 3px;
    background: hsl(var(--background) / 0.78);
    color: hsl(var(--foreground));
    font-size: var(--font-size-micro);
    line-height: 1.25;
    overflow: hidden;
  }

  .mgcs-wt-badge > span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .mgcs-state {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 28px 16px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    text-align: center;
  }

  .mgcs-state.is-error {
    color: hsl(var(--destructive));
  }

  .mgcs-retry-btn {
    min-height: 36px;
    padding: 0 14px;
    border: 1px solid hsl(var(--destructive) / 0.35);
    border-radius: var(--radius-sm);
    background: hsl(var(--card));
    color: hsl(var(--destructive));
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .mgcs-detail {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .mgcs-meta {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin: 0;
    padding: 10px 12px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--background) / 0.45);
    font-size: var(--font-size-caption);
    line-height: 1.45;
  }

  .mgcs-meta-row {
    display: grid;
    grid-template-columns: 64px minmax(0, 1fr);
    gap: 8px;
    align-items: baseline;
  }

  .mgcs-meta-row dt {
    color: hsl(var(--muted-foreground));
    font-weight: 500;
  }

  .mgcs-meta-row dd {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin: 0;
    min-width: 0;
    color: hsl(var(--foreground));
  }

  .mgcs-break {
    word-break: break-all;
  }

  .mgcs-meta-time {
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    font-variant-numeric: tabular-nums;
  }

  .mgcs-parents {
    flex-direction: row !important;
    align-items: center;
    gap: 6px !important;
    flex-wrap: wrap;
  }

  .mgcs-root-pill {
    display: inline-flex;
    align-items: center;
    padding: 2px 8px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--muted) / 0.6);
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    font-weight: 500;
  }

  .mgcs-parent-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-height: 34px;
    padding: 0 10px;
    border: 1px solid hsl(var(--primary) / 0.35);
    border-radius: var(--radius-sm);
    background: hsl(var(--primary) / 0.08);
    color: hsl(var(--primary));
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .mgcs-parent-btn:active {
    background: hsl(var(--primary) / 0.18);
  }

  .mgcs-parent-hint {
    margin: 0;
    padding: 8px 10px;
    border: 1px solid hsl(var(--warning) / 0.25);
    border-radius: var(--radius-sm);
    background: hsl(var(--warning) / 0.08);
    color: hsl(var(--warning));
    font-size: var(--font-size-caption);
    line-height: 1.4;
  }

  .mgcs-commit-body {
    margin: 0;
    padding: 10px 12px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--background) / 0.45);
    color: hsl(var(--foreground));
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
    font-size: var(--font-size-caption);
    line-height: 1.5;
    white-space: pre-wrap;
    word-break: break-word;
  }

  .mgcs-parent-diff-bar {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .mgcs-parent-diff-label {
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .mgcs-parent-diff-tabs {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .mgcs-parent-diff-tab {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-height: 36px;
    padding: 0 12px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--card));
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .mgcs-parent-diff-tab.is-active {
    border-color: hsl(var(--primary) / 0.45);
    background: hsl(var(--primary) / 0.12);
    color: hsl(var(--primary));
  }

  .mgcs-spin {
    animation: mgcs-spin 800ms linear infinite;
  }

  @keyframes mgcs-spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
