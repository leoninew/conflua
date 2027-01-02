<template>
  <aside
    class="ws-gg-detail"
    :class="`is-layout-${layout}`"
    data-testid="ws-gg-detail-panel"
    :aria-label="t('workspace.gitGraph.detailCommitLabel')"
  >
    <header class="ws-gg-detail-header">
      <div class="ws-gg-detail-header-main">
        <span class="ws-gg-detail-subject" :title="displaySubject">
          {{ displaySubject }}
        </span>
        <span
          v-for="refItem in detail?.refs ?? []"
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

      <div class="ws-gg-detail-header-actions">
        <button
          v-if="displaySha"
          type="button"
          class="ws-gg-detail-sha-btn"
          :class="{ 'is-copied': copiedSha === displaySha }"
          :title="
            copiedSha === displaySha
              ? t('workspace.gitGraph.copiedSha', { sha: displayShortSha })
              : t('workspace.gitGraph.copySha', { sha: displaySha })
          "
          :aria-label="
            copiedSha === displaySha
              ? t('workspace.gitGraph.copiedSha', { sha: displayShortSha })
              : t('workspace.gitGraph.copySha', { sha: displaySha })
          "
          data-testid="ws-gg-detail-copy-sha"
          @click="copyFullSha(displaySha)"
        >
          <span class="ws-gg-detail-mono">{{ displayShortSha }}</span>
          <Check v-if="copiedSha === displaySha" :size="11" aria-hidden="true" />
          <Copy v-else :size="11" aria-hidden="true" />
        </button>

        <button
          v-if="canQuoteToChat && displayShortSha"
          type="button"
          class="ws-gg-detail-icon-btn"
          :title="t('workspace.gitGraph.quoteCommitTooltip')"
          :aria-label="t('workspace.gitGraph.quoteCommitTooltip')"
          data-testid="ws-git-detail-quote-commit"
          @click="onQuoteCommit"
        >
          <MessageSquareQuote :size="13" aria-hidden="true" />
        </button>

        <button
          v-if="showLayoutToggle"
          type="button"
          class="ws-gg-detail-icon-btn"
          :title="
            layout === 'right'
              ? t('workspace.gitGraph.detailLayoutSwitchBottom')
              : t('workspace.gitGraph.detailLayoutSwitchRight')
          "
          :aria-label="
            layout === 'right'
              ? t('workspace.gitGraph.detailLayoutSwitchBottom')
              : t('workspace.gitGraph.detailLayoutSwitchRight')
          "
          data-testid="ws-gg-detail-layout-toggle"
          @click="emit('toggle-layout')"
        >
          <Rows2 v-if="layout === 'right'" :size="13" aria-hidden="true" />
          <Columns2 v-else :size="13" aria-hidden="true" />
        </button>

        <button
          type="button"
          class="ws-gg-detail-icon-btn"
          :title="t('workspace.gitGraph.detailClose')"
          :aria-label="t('workspace.gitGraph.detailClose')"
          data-testid="ws-gg-detail-close"
          @click="emit('close')"
        >
          <X :size="14" aria-hidden="true" />
        </button>
      </div>
    </header>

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
            <dt>{{ t("workspace.gitGraph.detailCommitLabel") }}</dt>
            <dd class="ws-gg-detail-mono ws-gg-detail-break">{{ detail.sha }}</dd>
          </div>
          <div class="ws-gg-detail-meta-row">
            <dt>{{ t("workspace.gitGraph.detailAuthorLabel") }}</dt>
            <dd>
              <span>{{ formatPerson(detail.authorName, detail.authorEmail) }}</span>
              <span class="ws-gg-detail-sep">·</span>
              <span class="ws-gg-detail-muted">{{ formatFullDate(detail.authoredAt) }}</span>
            </dd>
          </div>
          <div v-if="showCommitterRow" class="ws-gg-detail-meta-row">
            <dt>{{ t("workspace.gitGraph.detailCommitterLabel") }}</dt>
            <dd>
              <span>{{ formatPerson(detail.committerName, detail.committerEmail) }}</span>
              <span class="ws-gg-detail-sep">·</span>
              <span class="ws-gg-detail-muted">{{ formatFullDate(detail.committedAt) }}</span>
            </dd>
          </div>
          <div class="ws-gg-detail-meta-row">
            <dt>{{ t("workspace.gitGraph.detailParentsLabel") }}</dt>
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
                  class="ws-gg-parent-btn"
                  :title="parentSha"
                  data-testid="ws-gg-parent-sha"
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
          class="ws-gg-parent-hint"
          data-testid="ws-gg-parent-out-of-view"
        >
          {{ t("workspace.gitGraph.parentNotInLoadedList") }}
        </p>

        <pre v-if="detail.body.trim()" class="ws-gg-detail-body" data-testid="ws-gg-detail-body">{{
          detail.body
        }}</pre>
      </section>

      <section class="ws-gg-detail-files-col">
        <div
          v-if="detail.parents.length > 1"
          class="ws-gg-parent-diff-bar"
          role="group"
          :aria-label="t('workspace.gitGraph.parentDiffLabel')"
          data-testid="ws-gg-parent-diff-bar"
        >
          <span class="ws-gg-parent-diff-label">{{ t("workspace.gitGraph.parentDiffLabel") }}</span>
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
          :files="detail.files"
          :total-files="detail.totalFiles"
          :truncated="detail.truncated"
          :stats="detail.stats"
          mode="commit"
          @select-file="onSelectCommitFile"
          @view-snapshot="onViewSnapshot"
          @view-working-file="onViewWorkingFile"
          @view-file-history="onViewFileHistory"
        />
      </section>
    </div>
  </aside>
</template>

<script setup lang="ts">
  import {
    AlertCircle,
    Check,
    Columns2,
    Copy,
    FolderGit2,
    LoaderCircle,
    MessageSquareQuote,
    Rows2,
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

  const props = withDefaults(
    defineProps<{
      detail: WorkspaceGitCommitDetailResponse | null;
      loading: boolean;
      error: unknown;
      selectedSha: string | null;
      selectedCommitSummary?: WorkspaceGitCommit | null;
      selectedParentIndex?: number;
      parentOutOfViewHint?: boolean;
      layout?: "bottom" | "right";
      showLayoutToggle?: boolean;
      canQuoteToChat?: boolean;
    }>(),
    {
      selectedCommitSummary: null,
      selectedParentIndex: 0,
      parentOutOfViewHint: false,
      layout: "bottom",
      showLayoutToggle: true,
      canQuoteToChat: false,
    },
  );

  const emit = defineEmits<{
    (e: "close"): void;
    (e: "retry"): void;
    (e: "toggle-layout"): void;
    (e: "select-parent", sha: string): void;
    (e: "select-parent-index", index: number): void;
    (e: "open-commit-diff", file: WorkspaceGitCommitFile): void;
    (e: "open-commit-file", file: WorkspaceGitCommitFile): void;
    (e: "open-working-file", file: WorkspaceGitCommitFile): void;
    (e: "view-file-history", file: WorkspaceGitCommitFile): void;
    (e: "quote-commit", text: string): void;
  }>();

  const t = useWorkspaceText();
  const copiedSha = ref<string | null>(null);
  let copyTimer: ReturnType<typeof setTimeout> | null = null;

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
    flex-direction: column;
    flex: 1 1 0;
    width: 100%;
    height: 100%;
    min-width: 0;
    min-height: 0;
    background: hsl(var(--background) / 0.55);
    color: hsl(var(--foreground));
    overflow: hidden;
  }

  .ws-gg-detail-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-shrink: 0;
    min-height: 34px;
    padding: 4px 12px;
    border-bottom: 1px solid hsl(var(--border));
    background: hsl(var(--card));
  }

  .ws-gg-detail-header-main {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    overflow: hidden;
  }

  .ws-gg-detail-subject {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-caption);
    line-height: 1.4;
    font-weight: 600;
  }

  .ws-gg-detail-ref {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
    max-width: 140px;
    padding: 1px 6px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    font-size: var(--font-size-micro);
    line-height: 1.3;
    font-weight: 500;
    white-space: nowrap;
    overflow: hidden;
  }

  .ws-gg-detail-ref.has-worktree {
    max-width: 240px;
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
    padding: 0 4px;
    border-radius: 3px;
    background: hsl(var(--background) / 0.72);
    color: hsl(var(--foreground));
    font-size: var(--font-size-micro);
    line-height: 1.25;
    font-weight: 500;
    overflow: hidden;
  }

  .ws-gg-worktree-badge > span {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .ws-gg-detail-ref.is-local {
    border-color: hsl(var(--primary) / 0.3);
    background: hsl(var(--primary) / 0.12);
    color: hsl(var(--primary));
  }

  .ws-gg-detail-ref.is-remote {
    border-color: hsl(var(--success) / 0.32);
    background: hsl(var(--success) / 0.12);
    color: hsl(var(--success));
  }

  .ws-gg-detail-ref.is-tag {
    border-color: hsl(var(--warning) / 0.32);
    background: hsl(var(--warning) / 0.12);
    color: hsl(var(--warning));
  }

  .ws-gg-detail-ref.is-head {
    border-color: hsl(var(--primary));
    background: hsl(var(--primary));
    color: hsl(var(--primary-foreground));
  }

  .ws-gg-detail-header-actions {
    display: flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .ws-gg-detail-mono {
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
  }

  .ws-gg-detail-sha-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 22px;
    padding: 0 6px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: 1;
  }

  .ws-gg-detail-sha-btn:hover {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .ws-gg-detail-sha-btn.is-copied {
    border-color: hsl(var(--success) / 0.4);
    background: hsl(var(--success) / 0.12);
    color: hsl(var(--success));
  }

  .ws-gg-detail-icon-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    border: 1px solid transparent;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--muted-foreground));
  }

  .ws-gg-detail-icon-btn:hover {
    border-color: hsl(var(--border));
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .ws-gg-detail-state {
    display: flex;
    flex: 1 1 0;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 16px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
  }

  .ws-gg-detail-state.is-error {
    color: hsl(var(--destructive));
  }

  .ws-gg-detail-retry-btn {
    height: 24px;
    padding: 0 10px;
    border: 1px solid hsl(var(--destructive) / 0.35);
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--destructive));
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .ws-gg-detail-content {
    display: grid;
    grid-template-columns: minmax(220px, 1fr) minmax(240px, 1.15fr);
    flex: 1 1 0;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }

  .ws-gg-detail.is-layout-right .ws-gg-detail-content {
    grid-template-columns: 1fr;
    grid-template-rows: minmax(0, auto) minmax(0, 1fr);
  }

  .ws-gg-detail.is-layout-right .ws-gg-detail-meta-col {
    max-height: 42%;
    border-right: 0;
    border-bottom: 1px solid hsl(var(--border));
  }

  @media (max-width: 960px) {
    .ws-gg-detail-content {
      grid-template-columns: 1fr;
      grid-template-rows: minmax(0, auto) minmax(0, 1fr);
    }

    .ws-gg-detail-meta-col {
      max-height: 42%;
      border-right: 0;
      border-bottom: 1px solid hsl(var(--border));
    }
  }

  .ws-gg-detail-meta-col {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 0;
    min-height: 0;
    padding: 10px 12px;
    border-right: 1px solid hsl(var(--border));
    overflow: auto;
  }

  .ws-gg-detail-meta {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin: 0;
    font-size: var(--font-size-caption);
    line-height: 1.45;
  }

  .ws-gg-detail-meta-row {
    display: grid;
    grid-template-columns: 68px minmax(0, 1fr);
    gap: 8px;
    align-items: baseline;
  }

  .ws-gg-detail-meta-row dt {
    color: hsl(var(--muted-foreground));
    font-weight: 500;
    white-space: nowrap;
  }

  .ws-gg-detail-meta-row dd {
    margin: 0;
    min-width: 0;
    color: hsl(var(--foreground));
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
    font-variant-numeric: tabular-nums;
  }

  .ws-gg-detail-parents {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .ws-gg-detail-root-pill {
    display: inline-flex;
    align-items: center;
    padding: 1px 6px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--muted) / 0.6);
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    font-weight: 500;
  }

  .ws-gg-parent-btn {
    padding: 1px 6px;
    border: 1px solid hsl(var(--primary) / 0.3);
    border-radius: var(--radius-xs);
    background: hsl(var(--primary) / 0.08);
    color: hsl(var(--primary));
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
    font-size: var(--font-size-caption);
    line-height: 1.3;
  }

  .ws-gg-parent-btn:hover {
    background: hsl(var(--primary) / 0.16);
  }

  .ws-gg-parent-hint {
    margin: 0;
    padding: 4px 8px;
    border: 1px solid hsl(var(--warning) / 0.25);
    border-radius: var(--radius-xs);
    background: hsl(var(--warning) / 0.08);
    color: hsl(var(--warning));
    font-size: var(--font-size-caption);
    line-height: 1.4;
  }

  .ws-gg-detail-body {
    margin: 0;
    padding: 8px 10px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
    font-size: var(--font-size-caption);
    line-height: 1.5;
    white-space: pre-wrap;
    word-break: break-word;
  }

  .ws-gg-detail-files-col {
    display: flex;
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
    border-bottom: 1px solid hsl(var(--border) / 0.7);
    background: hsl(var(--background) / 0.45);
  }

  .ws-gg-parent-diff-label {
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    font-weight: 500;
    white-space: nowrap;
  }

  .ws-gg-parent-diff-tabs {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-wrap: wrap;
  }

  .ws-gg-parent-diff-tab {
    height: 22px;
    padding: 0 7px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--muted-foreground));
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
    font-size: var(--font-size-micro);
    line-height: 1;
    font-weight: 500;
  }

  .ws-gg-parent-diff-tab:hover {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .ws-gg-parent-diff-tab.is-active {
    border-color: hsl(var(--primary) / 0.45);
    background: hsl(var(--primary) / 0.12);
    color: hsl(var(--primary));
  }

  .ws-gg-parent-btn:focus-visible,
  .ws-gg-parent-diff-tab:focus-visible,
  .ws-gg-detail-sha-btn:focus-visible,
  .ws-gg-detail-icon-btn:focus-visible,
  .ws-gg-detail-retry-btn:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -1px;
  }

  .ws-gg-detail-spin {
    animation: ws-gg-detail-spin 800ms linear infinite;
  }

  @keyframes ws-gg-detail-spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
