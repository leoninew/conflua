<template>
  <div class="ws-changes-container">
    <div
      v-if="workspace.changesLoading.value && workspace.rootChanges.value.length === 0"
      class="ws-changes-state"
    >
      <LoaderCircle class="ws-spin" :size="15" aria-hidden="true" />
      <span>{{ t("workspace.sidebar.changesLoading") }}</span>
    </div>

    <div v-else-if="workspace.changesError.value" class="ws-changes-state is-error">
      <AlertCircle :size="16" aria-hidden="true" />
      <span>{{ t("workspace.sidebar.changesError") }}</span>
      <button type="button" class="ws-retry-btn" @click="workspace.loadChanges()">
        {{ t("workspace.sidebar.retry") }}
      </button>
    </div>

    <div v-else-if="workspace.rootChanges.value.length === 0" class="ws-changes-empty">
      <span class="ws-changes-empty-icon">
        <CheckCircle2 :size="18" aria-hidden="true" />
      </span>
      <div class="ws-changes-empty-copy">
        <p class="ws-changes-empty-title">{{ t("workspace.sidebar.changesEmptyTitle") }}</p>
        <p class="ws-changes-empty-hint">{{ t("workspace.sidebar.changesEmptyHint") }}</p>
      </div>
    </div>

    <ul v-else class="ws-changes-roots">
      <li v-for="group in workspace.rootChanges.value" :key="group.rootId" class="ws-changes-group">
        <button
          type="button"
          class="ws-group-header"
          :aria-expanded="isExpanded(group.rootId)"
          @click="workspace.toggleChangeRoot(group.rootId)"
          @contextmenu="onChangeRootContextMenu($event, group)"
          @keydown="onChangeRootContextMenuKeydown($event, group)"
        >
          <ChevronRight
            class="ws-chevron"
            :class="{ 'is-open': isExpanded(group.rootId) }"
            :size="14"
            aria-hidden="true"
          />
          <span class="ws-group-label">{{ group.rootLabel }}</span>
          <span
            class="status-badge status-badge-sm ws-group-badge"
            :data-kind="group.kind"
            :data-tone="group.kind === 'worktree' ? 'info' : undefined"
          >
            {{
              group.kind === "main"
                ? t("workspace.sidebar.rootMainBadge")
                : t("workspace.sidebar.rootWorktreeBadge")
            }}
          </span>
          <span class="ws-group-count">{{ group.files.length }}</span>
        </button>

        <div v-if="group.isGitRepo" class="ws-group-meta">
          <span v-if="group.branch" class="ws-group-branch">
            <GitBranch :size="12" aria-hidden="true" />
            <span class="ws-group-branch-text">{{ group.branch }}</span>
          </span>
          <span
            v-if="summary(group).insertions > 0 || summary(group).deletions > 0"
            class="ws-group-stats"
          >
            <span v-if="summary(group).insertions > 0" class="ws-stat-add">
              +{{ summary(group).insertions }}
            </span>
            <span v-if="summary(group).deletions > 0" class="ws-stat-del">
              -{{ summary(group).deletions }}
            </span>
          </span>
        </div>

        <template v-if="isExpanded(group.rootId)">
          <div v-if="!group.isGitRepo" class="ws-non-git-card">
            <GitBranch :size="16" aria-hidden="true" />
            <p class="ws-non-git-title">{{ t("workspace.sidebar.nonGitRepoTitle") }}</p>
            <p class="ws-non-git-hint">{{ t("workspace.sidebar.nonGitRepoHint") }}</p>
          </div>

          <template v-else>
            <div class="ws-commit-box">
              <textarea
                class="ws-commit-input"
                rows="2"
                :value="commitMessage(group.rootId)"
                :disabled="isRootBusy(group.rootId)"
                :placeholder="
                  amendLoadingRoots.has(group.rootId)
                    ? t('workspace.changes.amendLoading')
                    : t('workspace.changes.commitPlaceholder')
                "
                :aria-label="t('workspace.changes.commitPlaceholder')"
                data-testid="ws-changes-commit-input"
                @input="onCommitInput($event, group.rootId)"
                @keydown="onCommitKeydown($event, group)"
              />
              <label
                class="ws-amend-row"
                :class="{ 'is-disabled': !group.headSha || isRootBusy(group.rootId) }"
                :title="!group.headSha ? t('workspace.changes.amendNoHeadHint') : undefined"
              >
                <input
                  type="checkbox"
                  class="ws-amend-checkbox"
                  :checked="isAmend(group.rootId)"
                  :disabled="!group.headSha || isRootBusy(group.rootId)"
                  data-testid="ws-changes-amend-checkbox"
                  @change="onToggleAmend($event, group)"
                />
                <span>{{ t("workspace.changes.amendLabel") }}</span>
                <LoaderCircle
                  v-if="amendLoadingRoots.has(group.rootId)"
                  class="ws-spin ws-amend-spinner"
                  :size="11"
                  aria-hidden="true"
                />
              </label>
              <button
                type="button"
                class="ws-commit-btn"
                :disabled="!canCommit(group)"
                data-testid="ws-changes-commit-btn"
                @click="onRequestCommit(group)"
              >
                <LoaderCircle
                  v-if="isRootBusy(group.rootId)"
                  class="ws-spin"
                  :size="12"
                  aria-hidden="true"
                />
                <span>
                  {{
                    isAmend(group.rootId)
                      ? sections(group).staged.length > 0
                        ? t("workspace.changes.amendCommitWithCount", {
                            count: sections(group).staged.length,
                          })
                        : t("workspace.changes.amendCommit")
                      : sections(group).staged.length > 0
                        ? t("workspace.changes.commitWithCount", {
                            count: sections(group).staged.length,
                          })
                        : t("workspace.changes.commit")
                  }}
                </span>
              </button>
            </div>

            <div
              v-if="group.files.length === 0"
              class="ws-changes-empty"
              data-testid="ws-changes-clean-root"
            >
              <span class="ws-changes-empty-icon">
                <CheckCircle2 :size="18" aria-hidden="true" />
              </span>
              <div class="ws-changes-empty-copy">
                <p class="ws-changes-empty-title">{{ t("workspace.sidebar.changesEmptyTitle") }}</p>
                <p class="ws-changes-empty-hint">{{ t("workspace.sidebar.changesEmptyHint") }}</p>
              </div>
            </div>

            <div
              v-if="sections(group).conflicted.length > 0"
              class="ws-change-section"
              data-testid="ws-changes-section-conflicted"
            >
              <div class="ws-section-header is-conflicted">
                <AlertTriangle :size="12" aria-hidden="true" />
                <span class="ws-section-title">{{ t("workspace.changes.sectionConflicted") }}</span>
                <span class="ws-section-count">{{ sections(group).conflicted.length }}</span>
                <button
                  type="button"
                  class="ws-section-action-btn"
                  :disabled="isRootBusy(group.rootId)"
                  :title="t('workspace.changes.stageAll')"
                  :aria-label="t('workspace.changes.stageAll')"
                  data-testid="ws-changes-stage-conflicted-all"
                  @click.stop="onRequestStageConflictedAll(group)"
                >
                  <Plus :size="12" aria-hidden="true" />
                </button>
              </div>
              <ul class="ws-change-files">
                <li
                  v-for="file in sections(group).conflicted"
                  :key="`${group.rootId}:conflicted:${file.path}`"
                  class="ws-change-item"
                >
                  <div
                    class="ws-change-row"
                    :class="{ 'is-selected': isSelected(group.rootId, file.path) }"
                    @contextmenu="onChangeFileContextMenu($event, group, file)"
                  >
                    <button
                      type="button"
                      class="ws-change-main"
                      :title="file.path"
                      @click="emit('open-diff', { rootId: group.rootId, path: file.path })"
                      @keydown="onChangeFileContextMenuKeydown($event, group, file)"
                    >
                      <span class="ws-change-status" data-tone="deleted">!</span>
                      <span class="ws-change-copy">
                        <span class="ws-change-name">{{ fileBaseName(file.path) }}</span>
                        <span class="ws-change-dir">
                          {{
                            fileParentDir(file.path) || t("workspace.sidebar.rootDirectoryLabel")
                          }}
                        </span>
                      </span>
                      <span class="ws-conflict-pill">{{
                        t("workspace.changes.conflictBadge")
                      }}</span>
                    </button>
                    <div class="ws-change-actions">
                      <button
                        type="button"
                        class="ws-row-action-btn"
                        :disabled="isRootBusy(group.rootId)"
                        :title="t('workspace.changes.stageFile', { name: fileBaseName(file.path) })"
                        :aria-label="
                          t('workspace.changes.stageFile', { name: fileBaseName(file.path) })
                        "
                        data-testid="ws-changes-stage-conflicted-file"
                        @click.stop="onRequestStageFile(group, file)"
                      >
                        <Plus :size="12" aria-hidden="true" />
                      </button>
                    </div>
                  </div>
                </li>
              </ul>
            </div>

            <div
              v-if="sections(group).staged.length > 0"
              class="ws-change-section"
              data-testid="ws-changes-section-staged"
            >
              <div class="ws-section-header">
                <span class="ws-section-title">{{ t("workspace.changes.sectionStaged") }}</span>
                <span class="ws-section-count">{{ sections(group).staged.length }}</span>
                <button
                  type="button"
                  class="ws-section-action-btn"
                  :disabled="isRootBusy(group.rootId)"
                  :title="t('workspace.changes.unstageAll')"
                  :aria-label="t('workspace.changes.unstageAll')"
                  data-testid="ws-changes-unstage-all"
                  @click.stop="onRequestUnstageAll(group)"
                >
                  <Minus :size="12" aria-hidden="true" />
                </button>
              </div>
              <ul class="ws-change-files">
                <li
                  v-for="file in sections(group).staged"
                  :key="`${group.rootId}:staged:${file.path}`"
                  class="ws-change-item"
                >
                  <div
                    class="ws-change-row"
                    :class="{ 'is-selected': isSelected(group.rootId, file.path) }"
                    @contextmenu="onChangeFileContextMenu($event, group, file)"
                  >
                    <button
                      type="button"
                      class="ws-change-main"
                      :title="file.path"
                      @click="emit('open-diff', { rootId: group.rootId, path: file.path })"
                      @keydown="onChangeFileContextMenuKeydown($event, group, file)"
                    >
                      <span
                        class="ws-change-status"
                        :data-tone="statusTone(file.indexStatus || file.status)"
                      >
                        {{ formatStatusLetter(file.indexStatus || file.status) }}
                      </span>
                      <span class="ws-change-copy">
                        <span class="ws-change-name">{{ fileBaseName(file.path) }}</span>
                        <span class="ws-change-dir">
                          {{
                            fileParentDir(file.path) || t("workspace.sidebar.rootDirectoryLabel")
                          }}
                        </span>
                      </span>
                      <span class="ws-change-stats">
                        <span
                          v-if="typeof file.insertions === 'number' && file.insertions > 0"
                          class="ws-stat-add"
                        >
                          +{{ file.insertions }}
                        </span>
                        <span
                          v-if="typeof file.deletions === 'number' && file.deletions > 0"
                          class="ws-stat-del"
                        >
                          -{{ file.deletions }}
                        </span>
                      </span>
                    </button>
                    <div class="ws-change-actions">
                      <button
                        type="button"
                        class="ws-row-action-btn"
                        :disabled="isRootBusy(group.rootId)"
                        :title="
                          t('workspace.changes.unstageFile', { name: fileBaseName(file.path) })
                        "
                        :aria-label="
                          t('workspace.changes.unstageFile', { name: fileBaseName(file.path) })
                        "
                        data-testid="ws-changes-unstage-file"
                        @click.stop="onRequestUnstageFile(group, file)"
                      >
                        <Minus :size="12" aria-hidden="true" />
                      </button>
                    </div>
                  </div>
                </li>
              </ul>
            </div>

            <div
              v-if="sections(group).changes.length > 0"
              class="ws-change-section"
              data-testid="ws-changes-section-changes"
            >
              <div class="ws-section-header">
                <span class="ws-section-title">{{ t("workspace.changes.sectionChanges") }}</span>
                <span class="ws-section-count">{{ sections(group).changes.length }}</span>
                <button
                  type="button"
                  class="ws-section-action-btn"
                  :disabled="isRootBusy(group.rootId)"
                  :title="t('workspace.changes.stageAll')"
                  :aria-label="t('workspace.changes.stageAll')"
                  data-testid="ws-changes-stage-all"
                  @click.stop="onRequestStageAll(group)"
                >
                  <Plus :size="12" aria-hidden="true" />
                </button>
              </div>
              <ul class="ws-change-files">
                <li
                  v-for="file in sections(group).changes"
                  :key="`${group.rootId}:changes:${file.path}`"
                  class="ws-change-item"
                >
                  <div
                    class="ws-change-row"
                    :class="{ 'is-selected': isSelected(group.rootId, file.path) }"
                    @contextmenu="onChangeFileContextMenu($event, group, file)"
                  >
                    <button
                      type="button"
                      class="ws-change-main"
                      :title="file.path"
                      @click="emit('open-diff', { rootId: group.rootId, path: file.path })"
                      @keydown="onChangeFileContextMenuKeydown($event, group, file)"
                    >
                      <span
                        class="ws-change-status"
                        :data-tone="statusTone(file.worktreeStatus || file.status)"
                      >
                        {{ formatStatusLetter(file.worktreeStatus || file.status) }}
                      </span>
                      <span class="ws-change-copy">
                        <span class="ws-change-name">{{ fileBaseName(file.path) }}</span>
                        <span class="ws-change-dir">
                          {{
                            fileParentDir(file.path) || t("workspace.sidebar.rootDirectoryLabel")
                          }}
                        </span>
                      </span>
                      <span class="ws-change-stats">
                        <span
                          v-if="typeof file.insertions === 'number' && file.insertions > 0"
                          class="ws-stat-add"
                        >
                          +{{ file.insertions }}
                        </span>
                        <span
                          v-if="typeof file.deletions === 'number' && file.deletions > 0"
                          class="ws-stat-del"
                        >
                          -{{ file.deletions }}
                        </span>
                      </span>
                    </button>
                    <div class="ws-change-actions">
                      <button
                        type="button"
                        class="ws-row-action-btn is-danger"
                        :disabled="isRootBusy(group.rootId)"
                        :title="
                          t('workspace.changes.discardFile', { name: fileBaseName(file.path) })
                        "
                        :aria-label="
                          t('workspace.changes.discardFile', { name: fileBaseName(file.path) })
                        "
                        data-testid="ws-changes-discard-file"
                        @click.stop="onRequestDiscardFile(group, file)"
                      >
                        <Undo2 :size="12" aria-hidden="true" />
                      </button>
                      <button
                        type="button"
                        class="ws-row-action-btn"
                        :disabled="isRootBusy(group.rootId)"
                        :title="t('workspace.changes.stageFile', { name: fileBaseName(file.path) })"
                        :aria-label="
                          t('workspace.changes.stageFile', { name: fileBaseName(file.path) })
                        "
                        data-testid="ws-changes-stage-file"
                        @click.stop="onRequestStageFile(group, file)"
                      >
                        <Plus :size="12" aria-hidden="true" />
                      </button>
                    </div>
                  </div>
                </li>
              </ul>
            </div>

            <div v-if="group.truncated" class="ws-group-truncated">
              {{ t("workspace.sidebar.changesTruncated") }}
            </div>
          </template>
        </template>
      </li>
    </ul>

    <WorkspaceGitActionConfirmDialog
      :open="actionDialog.open"
      :title="actionDialog.title"
      :description="actionDialog.description"
      :confirm-label="actionDialog.confirmLabel"
      :confirm-tone="actionDialog.confirmTone"
      :busy="isAnyDialogRootBusy"
      :busy-agents="actionDialog.busyAgents"
      :git-stderr="actionDialog.gitStderr"
      :conflicted-files="actionDialog.conflictedFiles"
      :request-id="actionDialog.requestId"
      :expand-error-by-default="actionDialog.expandErrorByDefault"
      @close="closeDialog"
      @confirm="onConfirmDialog"
    />
  </div>
</template>

<script setup lang="ts">
  import {
    AlertCircle,
    AlertTriangle,
    CheckCircle2,
    ChevronRight,
    GitBranch,
    LoaderCircle,
    Minus,
    Plus,
    Undo2,
  } from "@lucide/vue";
  import { computed, getCurrentScope, onScopeDispose, reactive, ref, watch } from "vue";

  import { ApiClientError } from "@/services/api";
  import { openContextMenuFromEvent, openContextMenuFromKeyboard } from "@/services/contextMenu";
  import {
    fetchWorkspaceGitCommitDetail,
    postWorkspaceGitCommit,
    postWorkspaceGitDiscard,
    postWorkspaceGitStage,
    postWorkspaceGitUnstage,
  } from "@/services/workspaceFilesApi";
  import type {
    WorkspaceBusyAgent,
    WorkspaceChangedFile,
    WorkspaceRootChanges,
  } from "@/services/workspaceFilesApi";
  import { isWorkspaceRequestCanceledError } from "./resolveWorkspaceFileLink";
  import type {
    WorkspaceExternalOpenPayload,
    WorkspaceMultiRootStore,
  } from "./useWorkspaceMultiRoot";
  import {
    buildWorkspaceChangeFileContextMenuItems,
    buildWorkspaceChangeRootContextMenuItems,
    copyWorkspaceText,
    isDeletedChangeStatus,
    workspaceFileDisplayName,
    workspaceNormalizedPath,
    type WorkspaceLocalTargetPayload,
  } from "./workspaceContextMenu";
  import WorkspaceGitActionConfirmDialog from "./WorkspaceGitActionConfirmDialog.vue";
  import { useWorkspaceText } from "./workspaceI18n";
  import {
    fileBaseName,
    fileParentDir,
    formatStatusLetter,
    normalizeRelativePath,
    statusTone,
    summarizeRootChanges,
  } from "./workspacePaths";

  const props = withDefaults(
    defineProps<{
      workspace: WorkspaceMultiRootStore;
      showExternalIdeButton?: boolean;
      canOpenLocalActions?: boolean;
      canQuoteToChat?: boolean;
      externalIdeLabel?: string;
    }>(),
    {
      showExternalIdeButton: false,
      canOpenLocalActions: undefined,
      canQuoteToChat: true,
      externalIdeLabel: "",
    },
  );

  const emit = defineEmits<{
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

  const commitMessages = reactive<Record<string, string>>({});
  const amendRoots = reactive<Record<string, boolean>>({});
  const amendLoadingRoots = reactive(new Set<string>());
  const busyRootIds = reactive(new Set<string>());
  const amendPrefillControllers = new Map<string, AbortController>();

  type ChangeActionKind = "stage" | "unstage" | "discard" | "commit";
  type ActionDialogState = {
    open: boolean;
    rootId: string;
    title: string;
    description: string;
    confirmLabel: string;
    confirmTone: "primary" | "destructive";
    busyAgents: WorkspaceBusyAgent[];
    gitStderr: string;
    conflictedFiles: string[];
    requestId: string;
    expandErrorByDefault: boolean;
    onConfirm: (() => Promise<void>) | null;
  };

  function emptyDialogState(): ActionDialogState {
    return {
      open: false,
      rootId: "",
      title: "",
      description: "",
      confirmLabel: "",
      confirmTone: "primary",
      busyAgents: [],
      gitStderr: "",
      conflictedFiles: [],
      requestId: "",
      expandErrorByDefault: false,
      onConfirm: null,
    };
  }

  const actionDialog = ref<ActionDialogState>(emptyDialogState());

  const isAnyDialogRootBusy = computed(
    () => Boolean(actionDialog.value.rootId) && busyRootIds.has(actionDialog.value.rootId),
  );

  function sections(group: WorkspaceRootChanges): {
    conflicted: WorkspaceChangedFile[];
    staged: WorkspaceChangedFile[];
    changes: WorkspaceChangedFile[];
  } {
    const conflicted: WorkspaceChangedFile[] = [];
    const staged: WorkspaceChangedFile[] = [];
    const changes: WorkspaceChangedFile[] = [];
    for (const file of group.files) {
      if (file.conflicted === true) {
        conflicted.push(file);
        continue;
      }
      if (file.staged === true) {
        staged.push(file);
      }
      if (file.unstaged === true || !file.staged) {
        changes.push(file);
      }
    }
    return { conflicted, staged, changes };
  }

  function isExpanded(rootId: string): boolean {
    return props.workspace.expandedChangeRootIds.has(rootId);
  }

  function isRootBusy(rootId: string): boolean {
    return busyRootIds.has(rootId);
  }

  function summary(group: WorkspaceRootChanges) {
    return summarizeRootChanges(group);
  }

  function commitMessage(rootId: string): string {
    return commitMessages[rootId] ?? "";
  }

  function isAmend(rootId: string): boolean {
    return Boolean(amendRoots[rootId]);
  }

  function abortAmendPrefill(rootId?: string): void {
    if (rootId !== undefined) {
      const existing = amendPrefillControllers.get(rootId);
      if (existing) {
        existing.abort();
        amendPrefillControllers.delete(rootId);
      }
      amendLoadingRoots.delete(rootId);
      return;
    }
    for (const controller of amendPrefillControllers.values()) {
      controller.abort();
    }
    amendPrefillControllers.clear();
    amendLoadingRoots.clear();
  }

  async function setAmend(group: WorkspaceRootChanges, enabled: boolean): Promise<void> {
    if (enabled && !group.headSha) {
      amendRoots[group.rootId] = false;
      return;
    }
    amendRoots[group.rootId] = enabled;
    if (!enabled) {
      abortAmendPrefill(group.rootId);
      return;
    }
    const roomId = props.workspace.roomId.value;
    if (!roomId || !group.headSha || commitMessage(group.rootId).trim().length > 0) {
      return;
    }
    abortAmendPrefill(group.rootId);
    const controller = new AbortController();
    amendPrefillControllers.set(group.rootId, controller);
    amendLoadingRoots.add(group.rootId);
    try {
      const detail = await fetchWorkspaceGitCommitDetail(roomId, {
        rootId: group.rootId,
        sha: group.headSha,
        signal: controller.signal,
      });
      if (
        controller.signal.aborted ||
        props.workspace.roomId.value !== roomId ||
        !amendRoots[group.rootId] ||
        commitMessage(group.rootId).trim().length > 0
      ) {
        return;
      }
      const fullMessage = detail.body.trim()
        ? `${detail.subject}\n\n${detail.body}`
        : detail.subject;
      commitMessages[group.rootId] = fullMessage;
    } catch {
      // Prefill is best-effort; user can still type message manually.
    } finally {
      if (amendPrefillControllers.get(group.rootId) === controller) {
        amendPrefillControllers.delete(group.rootId);
        amendLoadingRoots.delete(group.rootId);
      }
    }
  }

  function onToggleAmend(event: Event, group: WorkspaceRootChanges): void {
    const checked = Boolean((event.target as HTMLInputElement | null)?.checked);
    void setAmend(group, checked);
  }

  function canCommit(group: WorkspaceRootChanges): boolean {
    if (isRootBusy(group.rootId)) {
      return false;
    }
    const grouped = sections(group);
    if (grouped.conflicted.length > 0 || commitMessage(group.rootId).trim().length === 0) {
      return false;
    }
    if (isAmend(group.rootId)) {
      return Boolean(group.headSha);
    }
    return grouped.staged.length > 0;
  }

  function isSelected(rootId: string, path: string): boolean {
    const active = props.workspace.activeTab.value;
    return Boolean(
      active && active.viewKind === "diff" && active.rootId === rootId && active.path === path,
    );
  }

  function actionLabel(kind: ChangeActionKind): string {
    if (kind === "stage") {
      return t("workspace.changes.actionStage");
    }
    if (kind === "unstage") {
      return t("workspace.changes.actionUnstage");
    }
    if (kind === "discard") {
      return t("workspace.changes.discardConfirmAction");
    }
    return t("workspace.changes.actionCommit");
  }

  function closeDialog(): void {
    actionDialog.value = emptyDialogState();
  }

  async function onConfirmDialog(): Promise<void> {
    const callback = actionDialog.value.onConfirm;
    closeDialog();
    if (callback) {
      await callback();
    }
  }

  function openErrorDialog(rootId: string, kind: ChangeActionKind, error: unknown): void {
    const title = t("workspace.changes.actionFailedTitle", { action: actionLabel(kind) });
    if (error instanceof ApiClientError) {
      const description =
        error.code === "workspace_git_nothing_to_commit"
          ? t("workspace.changes.nothingToCommit")
          : error.code === "workspace_git_conflict"
            ? t("workspace.gitGraph.syncConflictDescription")
            : error.code === "workspace_git_detached_head"
              ? t("workspace.gitGraph.syncDetachedHeadDescription")
              : error.code === "workspace_git_dirty_worktree"
                ? t("workspace.gitGraph.syncDirtyWorktreeDescription")
                : t("workspace.gitGraph.syncFallbackDescription");
      actionDialog.value = {
        open: true,
        rootId,
        title,
        description,
        confirmLabel: "",
        confirmTone: "primary",
        busyAgents: [],
        gitStderr: error.gitStderr ?? "",
        conflictedFiles: error.conflictedFiles ?? [],
        requestId: error.requestId ?? "",
        expandErrorByDefault: Boolean(error.gitStderr || error.conflictedFiles?.length),
        onConfirm: null,
      };
      return;
    }

    actionDialog.value = {
      open: true,
      rootId,
      title,
      description: t("workspace.gitGraph.syncFallbackDescription"),
      confirmLabel: "",
      confirmTone: "primary",
      busyAgents: [],
      gitStderr: "",
      conflictedFiles: [],
      requestId: "",
      expandErrorByDefault: false,
      onConfirm: null,
    };
  }

  async function refreshOpenDiffTabs(rootId: string, paths?: readonly string[]): Promise<void> {
    const targetPaths = paths ? new Set(paths.map((item) => normalizeRelativePath(item))) : null;
    const tasks: Promise<void>[] = [];
    for (const tab of props.workspace.tabs.value) {
      if (tab.viewKind !== "diff" || tab.rootId !== rootId) {
        continue;
      }
      if (!targetPaths || targetPaths.has(normalizeRelativePath(tab.path))) {
        tasks.push(props.workspace.refreshTab(tab.key));
      }
    }
    if (tasks.length > 0) {
      await Promise.all(tasks);
    }
  }

  async function executeRootWrite(
    rootId: string,
    kind: ChangeActionKind,
    task: (roomId: string) => Promise<void>,
    options: { refreshDiffPaths?: readonly string[]; notifyGraph?: boolean } = {},
  ): Promise<void> {
    const roomId = props.workspace.roomId.value;
    if (!roomId || busyRootIds.has(rootId)) {
      return;
    }
    busyRootIds.add(rootId);
    try {
      await task(roomId);
      if (props.workspace.roomId.value !== roomId) {
        return;
      }
      await Promise.all([
        props.workspace.loadChanges(),
        refreshOpenDiffTabs(rootId, options.refreshDiffPaths),
      ]);
      if (options.notifyGraph) {
        props.workspace.notifyGitGraphChanged();
      }
    } catch (error) {
      if (isWorkspaceRequestCanceledError(error) || props.workspace.roomId.value !== roomId) {
        return;
      }
      if (error instanceof ApiClientError && error.code === "workspace_git_conflict") {
        await props.workspace.loadChanges();
      }
      openErrorDialog(rootId, kind, error);
    } finally {
      if (props.workspace.roomId.value === roomId) {
        busyRootIds.delete(rootId);
      }
    }
  }

  function confirmIfBusyThenRun(
    group: WorkspaceRootChanges,
    kind: ChangeActionKind,
    run: () => Promise<void>,
  ): void {
    const busyAgents = group.busyAgents ?? [];
    if (busyAgents.length > 0) {
      actionDialog.value = {
        open: true,
        rootId: group.rootId,
        title: t("workspace.gitGraph.busyAgentsTitle"),
        description: t("workspace.gitGraph.busyAgentsDescription", {
          action: actionLabel(kind),
        }),
        confirmLabel: t("workspace.gitGraph.syncConfirm"),
        confirmTone: "primary",
        busyAgents,
        gitStderr: "",
        conflictedFiles: [],
        requestId: "",
        expandErrorByDefault: false,
        onConfirm: run,
      };
      return;
    }
    void run();
  }

  function onRequestStageFile(group: WorkspaceRootChanges, file: WorkspaceChangedFile): void {
    if (isRootBusy(group.rootId)) {
      return;
    }
    confirmIfBusyThenRun(group, "stage", () =>
      executeRootWrite(
        group.rootId,
        "stage",
        async (roomId) => {
          await postWorkspaceGitStage(roomId, { rootId: group.rootId, paths: [file.path] });
        },
        { refreshDiffPaths: [file.path] },
      ),
    );
  }

  function onRequestStageAll(group: WorkspaceRootChanges): void {
    if (isRootBusy(group.rootId)) {
      return;
    }
    confirmIfBusyThenRun(group, "stage", () =>
      executeRootWrite(group.rootId, "stage", async (roomId) => {
        await postWorkspaceGitStage(roomId, { rootId: group.rootId, all: true });
      }),
    );
  }

  function onRequestStageConflictedAll(group: WorkspaceRootChanges): void {
    if (isRootBusy(group.rootId)) {
      return;
    }
    const paths = sections(group).conflicted.map((file) => file.path);
    if (paths.length === 0) {
      return;
    }
    confirmIfBusyThenRun(group, "stage", () =>
      executeRootWrite(
        group.rootId,
        "stage",
        async (roomId) => {
          await postWorkspaceGitStage(roomId, { rootId: group.rootId, paths });
        },
        { refreshDiffPaths: paths },
      ),
    );
  }

  function onRequestUnstageFile(group: WorkspaceRootChanges, file: WorkspaceChangedFile): void {
    if (isRootBusy(group.rootId)) {
      return;
    }
    confirmIfBusyThenRun(group, "unstage", () =>
      executeRootWrite(
        group.rootId,
        "unstage",
        async (roomId) => {
          await postWorkspaceGitUnstage(roomId, { rootId: group.rootId, paths: [file.path] });
        },
        { refreshDiffPaths: [file.path] },
      ),
    );
  }

  function onRequestUnstageAll(group: WorkspaceRootChanges): void {
    if (isRootBusy(group.rootId)) {
      return;
    }
    confirmIfBusyThenRun(group, "unstage", () =>
      executeRootWrite(group.rootId, "unstage", async (roomId) => {
        await postWorkspaceGitUnstage(roomId, { rootId: group.rootId, all: true });
      }),
    );
  }

  function onRequestDiscardFile(group: WorkspaceRootChanges, file: WorkspaceChangedFile): void {
    if (isRootBusy(group.rootId)) {
      return;
    }
    actionDialog.value = {
      open: true,
      rootId: group.rootId,
      title: t("workspace.changes.discardConfirmTitle"),
      description: t("workspace.changes.discardConfirmDescription", { path: file.path }),
      confirmLabel: t("workspace.changes.discardConfirmAction"),
      confirmTone: "destructive",
      busyAgents: group.busyAgents ?? [],
      gitStderr: "",
      conflictedFiles: [],
      requestId: "",
      expandErrorByDefault: false,
      onConfirm: () =>
        executeRootWrite(
          group.rootId,
          "discard",
          async (roomId) => {
            await postWorkspaceGitDiscard(roomId, { rootId: group.rootId, paths: [file.path] });
          },
          { refreshDiffPaths: [file.path] },
        ),
    };
  }

  function onCommitInput(event: Event, rootId: string): void {
    commitMessages[rootId] = (event.target as HTMLTextAreaElement | null)?.value ?? "";
  }

  function onCommitKeydown(event: KeyboardEvent, group: WorkspaceRootChanges): void {
    if ((event.ctrlKey || event.metaKey) && event.key === "Enter") {
      event.preventDefault();
      onRequestCommit(group);
    }
  }

  function onRequestCommit(group: WorkspaceRootChanges): void {
    if (!canCommit(group)) {
      return;
    }
    const message = commitMessage(group.rootId);
    const amend = isAmend(group.rootId);
    confirmIfBusyThenRun(group, "commit", () =>
      executeRootWrite(
        group.rootId,
        "commit",
        async (roomId) => {
          await postWorkspaceGitCommit(roomId, {
            rootId: group.rootId,
            message,
            ...(amend ? { amend: true } : {}),
          });
          if (props.workspace.roomId.value === roomId) {
            commitMessages[group.rootId] = "";
            amendRoots[group.rootId] = false;
            abortAmendPrefill(group.rootId);
          }
        },
        { notifyGraph: true },
      ),
    );
  }

  function buildChangeRootMenuOptions(group: WorkspaceRootChanges) {
    return {
      ariaLabel: group.rootLabel,
      items: buildWorkspaceChangeRootContextMenuItems({
        canOpenLocalActions: effectiveCanOpenLocalActions.value,
        externalIdeLabel: props.externalIdeLabel,
        translate: t,
        onRefreshChanges: () => props.workspace.loadChanges(),
        onOpenExternalIde: () =>
          emit("open-external-root", {
            rootId: group.rootId,
            channelId: group.channelId ?? null,
          }),
        onOpenInExplorer: () =>
          emit("open-explorer", {
            rootId: group.rootId,
            channelId: group.channelId ?? null,
            relativePath: null,
          }),
        onOpenInTerminal: () =>
          emit("open-terminal", {
            rootId: group.rootId,
            channelId: group.channelId ?? null,
            relativePath: null,
          }),
      }),
    };
  }

  function onChangeRootContextMenu(event: MouseEvent, group: WorkspaceRootChanges): void {
    openContextMenuFromEvent(event, buildChangeRootMenuOptions(group));
  }

  function onChangeRootContextMenuKeydown(event: KeyboardEvent, group: WorkspaceRootChanges): void {
    openContextMenuFromKeyboard(event, buildChangeRootMenuOptions(group));
  }

  function buildChangeFileMenuOptions(group: WorkspaceRootChanges, file: WorkspaceChangedFile) {
    const normalized = workspaceNormalizedPath(file.path);
    const isDeleted = isDeletedChangeStatus(file.status);
    return {
      ariaLabel: workspaceFileDisplayName(normalized),
      items: buildWorkspaceChangeFileContextMenuItems({
        status: file.status,
        canQuoteToChat: props.canQuoteToChat,
        canOpenLocalActions: effectiveCanOpenLocalActions.value,
        externalIdeLabel: props.externalIdeLabel,
        translate: t,
        onOpenDiff: () => emit("open-diff", { rootId: group.rootId, path: file.path }),
        onViewSourceFile: () => {
          if (!isDeleted) {
            props.workspace.openFile(group.rootId, file.path, { viewKind: "source" });
          }
        },
        onViewFileHistory: group.isGitRepo
          ? () => props.workspace.openGitGraphForPath(group.rootId, normalized)
          : undefined,
        onCopyRelativePath: () => copyWorkspaceText(normalized),
        onQuotePath: () => emit("quote-path", normalized),
        onOpenExternalIde: () => {
          if (!isDeleted) {
            emit("open-external", {
              rootId: group.rootId,
              channelId: group.channelId ?? null,
              path: normalized,
            });
          }
        },
        onRevealInExplorer: () => {
          if (!isDeleted) {
            emit("open-explorer", {
              rootId: group.rootId,
              channelId: group.channelId ?? null,
              relativePath: normalized,
            });
          }
        },
      }),
    };
  }

  function onChangeFileContextMenu(
    event: MouseEvent,
    group: WorkspaceRootChanges,
    file: WorkspaceChangedFile,
  ): void {
    openContextMenuFromEvent(event, buildChangeFileMenuOptions(group, file));
  }

  function onChangeFileContextMenuKeydown(
    event: KeyboardEvent,
    group: WorkspaceRootChanges,
    file: WorkspaceChangedFile,
  ): void {
    openContextMenuFromKeyboard(event, buildChangeFileMenuOptions(group, file));
  }

  watch(
    () => props.workspace.roomId.value,
    () => {
      closeDialog();
      abortAmendPrefill();
      busyRootIds.clear();
      for (const key of Object.keys(commitMessages)) {
        delete commitMessages[key];
      }
      for (const key of Object.keys(amendRoots)) {
        delete amendRoots[key];
      }
    },
  );

  if (getCurrentScope()) {
    onScopeDispose(() => {
      abortAmendPrefill();
    });
  }

  defineExpose({
    onRequestStageFile,
    onRequestStageAll,
    onRequestStageConflictedAll,
    onRequestUnstageFile,
    onRequestUnstageAll,
    onRequestDiscardFile,
    onRequestCommit,
    onConfirmDialog,
    onChangeRootContextMenu,
    onChangeFileContextMenu,
    setAmend,
    canCommit,
    commitMessages,
    amendRoots,
  });
</script>

<style scoped>
  .ws-changes-container {
    display: flex;
    flex-direction: column;
    min-width: 0;
    padding: 0 6px 12px;
  }

  .ws-changes-state {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 24px 12px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    text-align: center;
  }

  .ws-changes-state.is-error {
    color: hsl(var(--destructive));
  }

  .ws-retry-btn {
    padding: 4px 10px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
  }

  .ws-changes-empty {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    margin: 8px 2px;
    padding: 12px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--muted) / 0.35);
  }

  .ws-changes-empty-icon {
    flex-shrink: 0;
    color: hsl(var(--success));
    margin-top: 1px;
  }

  .ws-changes-empty-copy {
    min-width: 0;
  }

  .ws-changes-empty-title {
    margin: 0;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 600;
  }

  .ws-changes-empty-hint {
    margin: 2px 0 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .ws-changes-roots {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .ws-changes-group {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .ws-group-header {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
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
  }

  .ws-group-header:hover {
    background: hsl(var(--foreground) / 0.04);
  }

  .ws-chevron {
    flex-shrink: 0;
    color: hsl(var(--muted-foreground));
    transition: transform 140ms ease;
  }

  .ws-chevron.is-open {
    transform: rotate(90deg);
  }

  .ws-group-label {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ws-group-count {
    flex-shrink: 0;
    min-width: 20px;
    padding: 1px 6px;
    border-radius: var(--radius-xs);
    background: hsl(var(--primary) / 0.1);
    color: hsl(var(--primary));
    font-size: var(--font-size-micro);
    line-height: 1.4;
    font-weight: 600;
    text-align: center;
    font-variant-numeric: tabular-nums;
  }

  .ws-group-meta {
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

  .ws-group-branch {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
  }

  .ws-group-branch-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ws-group-stats,
  .ws-change-stats {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
    font-size: var(--font-size-micro);
    line-height: 1.2;
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }

  .ws-stat-add {
    color: hsl(var(--success));
  }

  .ws-stat-del {
    color: hsl(var(--destructive));
  }

  .ws-non-git-card {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    margin: 4px 6px;
    padding: 12px 10px;
    border: 1px dashed hsl(var(--border));
    border-radius: var(--radius-sm);
    color: hsl(var(--muted-foreground));
    text-align: center;
  }

  .ws-non-git-title {
    margin: 0;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 500;
  }

  .ws-non-git-hint {
    margin: 0;
    font-size: var(--font-size-micro);
    line-height: var(--line-height-micro);
  }

  .ws-commit-box {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin: 4px 4px 8px;
  }

  .ws-commit-input {
    width: 100%;
    min-height: 48px;
    padding: 6px 8px;
    border: 1px solid hsl(var(--input));
    border-radius: var(--radius-xs);
    background: hsl(var(--background) / 0.55);
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: 1.45;
    resize: vertical;
  }

  .ws-commit-input::placeholder {
    color: hsl(var(--muted-foreground));
  }

  .ws-commit-input:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -1px;
    background: hsl(var(--card));
  }

  .ws-commit-input:disabled {
    opacity: 0.55;
  }

  .ws-amend-row {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: 1.3;
    cursor: pointer;
    user-select: none;
  }

  .ws-amend-row.is-disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .ws-amend-checkbox {
    width: 13px;
    height: 13px;
    accent-color: hsl(var(--primary-button));
  }

  .ws-amend-spinner {
    color: hsl(var(--primary));
  }

  .ws-commit-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    width: 100%;
    height: 28px;
    padding: 0 10px;
    border: 1px solid hsl(var(--primary-button));
    border-radius: var(--radius-xs);
    background: hsl(var(--primary-button));
    color: hsl(var(--primary-foreground));
    font-size: var(--font-size-caption);
    line-height: 1;
    font-weight: 500;
  }

  .ws-commit-btn:hover:not(:disabled) {
    opacity: 0.92;
  }

  .ws-commit-btn:disabled {
    border-color: hsl(var(--border));
    background: hsl(var(--muted));
    color: hsl(var(--muted-foreground));
    opacity: 0.7;
  }

  .ws-change-section {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin-top: 4px;
  }

  .ws-section-header {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 24px;
    padding: 0 6px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: 1.2;
    font-weight: 500;
  }

  .ws-section-header.is-conflicted {
    color: hsl(var(--destructive));
  }

  .ws-section-title {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ws-section-count {
    flex-shrink: 0;
    padding: 1px 5px;
    border-radius: var(--radius-xs);
    background: hsl(var(--muted));
    color: hsl(var(--muted-foreground));
    font-variant-numeric: tabular-nums;
  }

  .ws-section-action-btn,
  .ws-row-action-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    width: 20px;
    height: 20px;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--muted-foreground));
  }

  .ws-section-action-btn:hover:not(:disabled) {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .ws-row-action-btn {
    transition: color 120ms ease;
  }

  .ws-row-action-btn:hover:not(:disabled) {
    background: transparent;
    color: hsl(var(--foreground));
  }

  .ws-change-row.is-selected .ws-row-action-btn {
    color: hsl(var(--primary) / 0.72);
  }

  .ws-change-row.is-selected .ws-row-action-btn:hover:not(:disabled) {
    background: transparent;
    color: hsl(var(--primary));
  }

  .ws-row-action-btn.is-danger:hover:not(:disabled),
  .ws-change-row.is-selected .ws-row-action-btn.is-danger:hover:not(:disabled) {
    background: transparent;
    color: hsl(var(--destructive));
  }

  .ws-row-action-btn:focus-visible {
    outline: 1px solid hsl(var(--muted-foreground) / 0.7);
    outline-offset: -1px;
  }

  .ws-section-action-btn:disabled,
  .ws-row-action-btn:disabled {
    opacity: 0.4;
  }

  .ws-change-files {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .ws-change-item {
    min-width: 0;
  }

  .ws-change-row {
    display: flex;
    align-items: center;
    gap: 2px;
    width: 100%;
    padding-right: 4px;
    border-radius: var(--radius-xs);
    transition: background-color 120ms ease;
  }

  .ws-change-row:hover {
    background: hsl(var(--foreground) / 0.045);
  }

  .ws-change-row.is-selected {
    border-radius: 0;
    background: var(--selection-background);
    box-shadow: inset 2px 0 0 hsl(var(--primary));
  }

  .ws-change-main {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: 1 1 auto;
    min-width: 0;
    padding: 6px 4px 6px 8px;
    border: 0;
    background: transparent;
    color: hsl(var(--foreground));
    text-align: left;
  }

  .ws-change-actions {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
    opacity: 0.65;
    transition: opacity 120ms ease;
  }

  .ws-change-row:hover .ws-change-actions,
  .ws-change-row:focus-within .ws-change-actions {
    opacity: 1;
  }

  .ws-change-status {
    flex-shrink: 0;
    width: 14px;
    text-align: center;
    font-size: var(--font-size-micro);
    line-height: 1;
    font-weight: 600;
  }

  .ws-change-status[data-tone="modified"] {
    color: hsl(var(--warning));
  }

  .ws-change-status[data-tone="added"],
  .ws-change-status[data-tone="untracked"] {
    color: hsl(var(--success));
  }

  .ws-change-status[data-tone="deleted"] {
    color: hsl(var(--destructive));
  }

  .ws-change-status[data-tone="renamed"] {
    color: hsl(var(--primary));
  }

  .ws-change-copy {
    display: flex;
    flex-direction: column;
    flex: 1 1 auto;
    min-width: 0;
  }

  .ws-change-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-caption);
    line-height: 1.35;
    font-weight: 500;
  }

  .ws-change-dir {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: 1.3;
  }

  .ws-conflict-pill {
    flex-shrink: 0;
    padding: 1px 5px;
    border-radius: var(--radius-xs);
    background: hsl(var(--destructive) / 0.14);
    color: hsl(var(--destructive));
    font-size: var(--font-size-micro);
    font-weight: 500;
  }

  .ws-group-truncated {
    padding: 4px 8px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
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
