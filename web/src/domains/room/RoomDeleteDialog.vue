<template>
  <AppDialog
    :open="target !== undefined"
    :title="t('forms.removeTitle', { kind })"
    :busy="saving"
    @close="$emit('close')"
  >
    <div class="setup-form">
      <p v-if="partialResult" role="status">{{ t(partialStatusKey) }}</p>
      <div
        v-else-if="
          target?.kind === 'room' ||
          target?.kind === 'channel' ||
          (target?.kind === 'group' && groupHasContents) ||
          (target?.kind === 'member' && !memberDeleted)
        "
        class="node-delete-content"
      >
        <p v-if="target.kind === 'group'" :id="groupDeleteDetailsId" class="node-delete-details">
          {{ t("forms.removeGroupConfirm", { name: target.node.name }) }}
        </p>
        <p v-else class="node-delete-details">
          {{ t("forms.removeConfirm", { kind, name: target.node.name }) }}
          <template v-if="target.kind === 'room'">
            {{ t("forms.removeRoom") }}
          </template>
          <template v-else-if="target.kind === 'channel'">
            {{ t(channelDeleteDetailKey) }}
          </template>
        </p>
        <AppCheckbox
          v-if="showGroupContentsCheck"
          v-model="confirmContents"
          class="node-delete-check"
          :disabled="saving"
          :aria-describedby="groupDeleteDetailsId"
        >
          {{ t("forms.confirmGroupContents") }}
        </AppCheckbox>
        <AppCheckbox
          v-if="target.kind === 'room'"
          v-model="closeSession"
          class="node-delete-check"
          :disabled="saving || dialogLocked"
        >
          {{ t("forms.removeRoomCloseSessions") }}
        </AppCheckbox>
        <div v-if="showChannelCloseCheck" class="node-delete-option-group">
          <AppCheckbox
            v-model="closeSession"
            class="node-delete-check"
            :disabled="saving || dialogLocked || lockCloseSessionForWorktree"
            :aria-describedby="lockCloseSessionForWorktree ? closeSessionLockHintId : undefined"
          >
            {{ t("channel.archiveCloseSessions") }}
          </AppCheckbox>
          <p
            v-if="lockCloseSessionForWorktree"
            :id="closeSessionLockHintId"
            class="worktree-option-hint"
          >
            {{ t("channel.removeWorktreeLocksCloseSession") }}
          </p>
        </div>
        <div v-if="isWorktreeChannelTarget" class="worktree-delete-section">
          <div class="worktree-preview-card">
            <p v-if="worktreePreviewLoading" class="worktree-preview-status" role="status">
              {{ t("channel.worktreePreviewLoading") }}
            </p>
            <p v-else-if="worktreePreviewError" class="field-error" role="alert">
              {{ translateMessage(worktreePreviewError) }}
            </p>
            <template v-else-if="worktreePreview">
              <dl class="worktree-preview-meta">
                <dt>{{ t("details.workingPath") }}</dt>
                <dd>{{ worktreePreview.workingPath }}</dd>
                <template v-if="worktreePreview.branch">
                  <dt>{{ t("details.branch") }}</dt>
                  <dd>{{ worktreePreview.branch }}</dd>
                </template>
              </dl>
              <p v-if="!worktreePreview.directoryExists" class="worktree-option-hint">
                {{ t("channel.worktreeDirectoryAlreadyMissing") }}
              </p>
              <p
                v-if="worktreePreview.isDirty && worktreePreview.uncommittedChangesCount > 0"
                class="worktree-warning-hint"
              >
                {{
                  t("channel.worktreeDirtyWarning", {
                    count: worktreePreview.uncommittedChangesCount,
                  })
                }}
              </p>
              <p
                v-if="
                  worktreePreview.directoryExists &&
                  worktreePreview.branch &&
                  !worktreePreview.branchMatchesChannel
                "
                class="worktree-warning-hint"
              >
                {{
                  t("channel.worktreeBranchSwitchedNotice", {
                    current: worktreePreview.currentBranch || t("channel.worktreeDetachedHead"),
                    expected: worktreePreview.branch,
                  })
                }}
              </p>
              <p
                v-if="worktreePreview.branchExists && worktreePreview.branchCheckedOutElsewhere"
                class="worktree-warning-hint"
              >
                {{ t("channel.worktreeBranchInUseNotice") }}
              </p>
              <p
                v-if="
                  worktreePreview.branchExists &&
                  !worktreePreview.isBranchMergedOrUnchanged &&
                  worktreePreview.unmergedCommitCount > 0
                "
                class="worktree-warning-hint"
              >
                {{
                  t("channel.worktreeUnmergedCommitsNotice", {
                    count: worktreePreview.unmergedCommitCount,
                  })
                }}
              </p>
              <p
                v-else-if="
                  worktreePreview.branchExists &&
                  worktreePreview.isBranchMergedOrUnchanged &&
                  worktreePreview.canDeleteBranch
                "
                class="worktree-option-hint"
              >
                {{ t("channel.worktreeBranchMergedNotice") }}
              </p>
            </template>
          </div>
          <div class="node-delete-option-group">
            <AppCheckbox
              v-model="removeWorktree"
              class="node-delete-check"
              :disabled="saving || dialogLocked || !canRemoveWorktree"
              :aria-describedby="removeWorktreeBlockHint ? removeWorktreeBlockHintId : undefined"
            >
              {{ t("channel.removeWorktreeOption") }}
            </AppCheckbox>
            <p
              v-if="removeWorktreeBlockHint"
              :id="removeWorktreeBlockHintId"
              class="worktree-option-hint"
            >
              {{ removeWorktreeBlockHint }}
            </p>
          </div>
          <div v-if="removeWorktree && worktreePreview" class="worktree-branch-options">
            <p v-if="!worktreePreview.branchExists" class="worktree-option-hint">
              {{ t("channel.worktreeBranchAlreadyMissing") }}
            </p>
            <AppCheckbox
              v-else-if="
                worktreePreview.canDeleteBranch && !worktreePreview.requiresForceDeleteBranch
              "
              v-model="deleteBranch"
              class="node-delete-check"
              :disabled="saving || dialogLocked"
            >
              {{
                t("channel.deleteWorktreeBranchOption", {
                  branch: worktreePreview.branch ?? "",
                })
              }}
            </AppCheckbox>
            <template
              v-else-if="
                worktreePreview.canDeleteBranch && worktreePreview.requiresForceDeleteBranch
              "
            >
              <p :id="forceDeleteHintId" class="worktree-warning-hint">
                {{
                  t("channel.worktreeUnmergedBranchHint", {
                    branch: worktreePreview.branch ?? "",
                    count: worktreePreview.unmergedCommitCount,
                  })
                }}
              </p>
              <AppCheckbox
                v-model="forceDeleteConfirmed"
                class="node-delete-check"
                :disabled="saving || dialogLocked"
                :aria-describedby="forceDeleteHintId"
              >
                {{
                  t("channel.forceDeleteWorktreeBranchOption", {
                    branch: worktreePreview.branch ?? "",
                  })
                }}
              </AppCheckbox>
            </template>
            <p v-else class="worktree-option-hint">
              {{
                t(resolveWorktreeBranchBlockReasonKey(worktreePreview.branchBlockReason), {
                  branch: worktreePreview.branch ?? "",
                  current: worktreePreview.currentBranch || t("channel.worktreeDetachedHead"),
                })
              }}
            </p>
          </div>
        </div>
        <AppCheckbox
          v-if="target.kind === 'member' && sessionId"
          v-model="closeSession"
          class="node-delete-check"
          :disabled="saving || dialogLocked"
        >
          {{ t("forms.closeSession") }}
        </AppCheckbox>
      </div>
      <p v-else-if="!memberDeleted">
        {{ t("forms.removeConfirm", { kind, name: target?.node.name ?? "" }) }}
      </p>
      <p v-else role="status">{{ t("notice.memberDeleted") }}</p>
      <p v-if="closeSession && checking" role="status">{{ t("common.loading") }}</p>
      <p v-if="closeSession && checkError" class="field-error" role="alert">
        {{ translateMessage(checkError) }}
      </p>
      <div v-if="(memberDeleted || closeSession) && blockingBindings.length" class="text-sm">
        <p>{{ t("forms.sessionBindings") }}</p>
        <ul class="grid max-h-32 gap-1 overflow-y-auto break-all">
          <li
            v-for="binding in blockingBindings"
            :key="`${binding.roomId}:${binding.channelId}:${binding.memberId}`"
          >
            {{ t("forms.sessionBinding", binding) }}
          </li>
        </ul>
      </div>
      <p v-if="error" class="field-error" role="alert">
        {{ translateMessage(error) }}
      </p>
      <SessionLookup
        v-if="recoverySessionId"
        :key="recoverySessionId"
        :session-id="recoverySessionId"
      />
      <ul
        v-if="partialResult && partialResult.sessionCloseFailures.length"
        class="grid max-h-48 gap-3 overflow-y-auto text-sm"
      >
        <li v-for="failure in partialResult.sessionCloseFailures" :key="failure.sessionId">
          <SessionLookup :session-id="failure.sessionId" />
          <p v-if="failure.bindings.length">{{ t("forms.sessionBindings") }}</p>
          <p v-else-if="failure.status === 'unknown'">{{ t("errors.sessionCloseUnknown") }}</p>
          <p v-else>{{ t("errors.sessionCloseFailed") }}</p>
          <ul v-if="failure.bindings.length" class="break-all">
            <li
              v-for="binding in failure.bindings"
              :key="`${binding.roomId}:${binding.channelId}:${binding.memberId}`"
            >
              {{ t("forms.sessionBinding", binding) }}
            </li>
          </ul>
        </li>
      </ul>
      <div v-if="worktreeCleanupFailure" class="worktree-cleanup-failure text-sm">
        <p class="worktree-cleanup-failure-title">
          {{
            t(
              worktreeCleanupFailure.stage === "branch"
                ? "channel.worktreeCleanupBranchFailedTitle"
                : "channel.worktreeCleanupDirFailedTitle",
            )
          }}
        </p>
        <p>{{ t(resolveWorktreeCleanupFailureKey(worktreeCleanupFailure.code)) }}</p>
        <p v-if="worktreeCleanupFailure.path" class="break-all">
          {{ t("channel.worktreeCleanupPath", { path: worktreeCleanupFailure.path }) }}
        </p>
        <p v-if="worktreeCleanupFailure.branch" class="break-all">
          {{ t("channel.worktreeCleanupBranch", { branch: worktreeCleanupFailure.branch }) }}
        </p>
      </div>
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="saving" @click="$emit('close')">{{
          t(dialogLocked ? "common.close" : "common.cancel")
        }}</AppButton>
        <AppButton
          v-if="!dialogLocked"
          class="delete-confirm"
          :loading="saving"
          :loading-label="t('forms.deleting')"
          :disabled="confirmBlocked"
          @click="confirmDelete"
        >
          {{ confirmLabel }}
        </AppButton>
      </footer>
    </div>
  </AppDialog>
</template>

<script setup lang="ts">
  import { translateMessage } from "@/i18n";
  import type { MessageDescriptor } from "@/i18n";
  import { computed, ref, useId, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppCheckbox from "@/components/AppCheckbox.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import SessionLookup from "@/domains/room/SessionLookup.vue";
  import {
    buildDeleteOptions,
    canRemoveWorktreeFromPreview,
    defaultBranchDeleteState,
    defaultCloseSessionState,
    isDeleteConfirmBlocked,
    isDeleteDialogLocked,
    resolveChannelDeleteDetailKey,
    resolveDeleteConfirmLabelKey,
    resolveWorktreeBlockReasonKey,
    resolveWorktreeBranchBlockReasonKey,
    resolveWorktreeCleanupFailureKey,
  } from "@/domains/room/roomDeleteDialog";
  import type { DeleteOptions, DeleteTarget } from "@/domains/room/roomDeleteDialog";
  import { describeApiError } from "@/services/api";
  import type {
    ChannelDeletionPartial,
    GroupRemovalPartial,
    RoomDeletionPartial,
    SessionBinding,
  } from "@/services/api";
  import { fetchWorktreeRemovalPreview } from "@/services/channelApi";
  import type { WorktreeRemovalPreview } from "@/services/channelApi";
  import { fetchSessionBindings } from "@/services/roomApi";

  export type { DeleteOptions, DeleteTarget };

  const props = defineProps<{
    target?: DeleteTarget;
    saving: boolean;
    error: MessageDescriptor | null;
    roomId?: string;
    channelId?: string;
    locked?: boolean;
    memberDeleted?: boolean;
    sessionBindings?: SessionBinding[];
    recoverySessionId?: string;
    groupHasContents?: boolean;
    groupRemovalPartial?: GroupRemovalPartial;
    channelDeletionPartial?: ChannelDeletionPartial;
    roomDeletionPartial?: RoomDeletionPartial;
  }>();
  const emit = defineEmits<{ close: []; confirm: [options: DeleteOptions] }>();
  const { t } = useI18n();
  const closeSession = ref(true);
  const confirmContents = ref(false);
  const removeWorktree = ref(false);
  const deleteBranch = ref(false);
  const forceDeleteBranch = ref(false);
  const groupDeleteDetailsId = useId();
  const closeSessionLockHintId = useId();
  const removeWorktreeBlockHintId = useId();
  const forceDeleteHintId = useId();
  const checking = ref(false);
  const checkError = ref<MessageDescriptor>();
  const previewBindings = ref<SessionBinding[]>([]);
  const previewBindingsSessionId = ref<string | null>(null);
  const worktreePreview = ref<WorktreeRemovalPreview>();
  const worktreePreviewLoading = ref(false);
  const worktreePreviewError = ref<MessageDescriptor>();
  const sessionId = computed(() =>
    props.target?.kind === "member" ? props.target.node.sessionId : null,
  );
  const isWorktreeChannelTarget = computed(
    () => props.target?.kind === "channel" && props.target.node.workspaceKind === "worktree",
  );
  const canRemoveWorktree = computed(() =>
    canRemoveWorktreeFromPreview(
      worktreePreview.value,
      worktreePreviewLoading.value,
      worktreePreviewError.value,
    ),
  );
  const forceDeleteConfirmed = computed({
    get: () => deleteBranch.value && forceDeleteBranch.value,
    set: (checked: boolean) => {
      deleteBranch.value = checked;
      forceDeleteBranch.value = checked;
    },
  });
  const blockingBindings = computed(() => {
    const target = props.target;
    return props.memberDeleted
      ? (props.sessionBindings ?? [])
      : previewBindings.value.filter(
          (binding) =>
            !(
              binding.roomId === props.roomId &&
              binding.channelId === props.channelId &&
              binding.memberId === target?.node.id
            ),
        );
  });

  watch(removeWorktree, (checked) => {
    if (!checked) {
      deleteBranch.value = false;
      forceDeleteBranch.value = false;
      return;
    }
    if (showChannelCloseCheck.value) {
      closeSession.value = true;
    }
    const defaults = defaultBranchDeleteState(worktreePreview.value);
    deleteBranch.value = defaults.deleteBranch;
    forceDeleteBranch.value = defaults.forceDeleteBranch;
  });

  watch(
    () => props.target,
    async (target, _previous, onCleanup) => {
      const worktreeChannelId =
        target?.kind === "channel" && target.node.workspaceKind === "worktree"
          ? target.node.id
          : null;
      const controller = new AbortController();
      onCleanup(() => controller.abort());
      closeSession.value = defaultCloseSessionState(target);
      confirmContents.value = false;
      removeWorktree.value = false;
      deleteBranch.value = false;
      forceDeleteBranch.value = false;
      checking.value = false;
      checkError.value = undefined;
      previewBindings.value = [];
      previewBindingsSessionId.value = null;
      worktreePreview.value = undefined;
      worktreePreviewError.value = undefined;
      worktreePreviewLoading.value = !!worktreeChannelId;
      if (worktreeChannelId) {
        try {
          const preview = await fetchWorktreeRemovalPreview(worktreeChannelId, controller.signal);
          if (
            !controller.signal.aborted &&
            props.target?.kind === "channel" &&
            props.target.node.id === worktreeChannelId
          ) {
            worktreePreview.value = preview;
          }
        } catch (caught) {
          if (
            !controller.signal.aborted &&
            props.target?.kind === "channel" &&
            props.target.node.id === worktreeChannelId
          ) {
            worktreePreviewError.value = describeApiError(caught, "errors.worktreePreviewLoad");
          }
        } finally {
          if (!controller.signal.aborted) {
            worktreePreviewLoading.value = false;
          }
        }
      }
    },
    { immediate: true },
  );

  watch(
    () => [props.target, sessionId.value, closeSession.value] as const,
    async ([, id, shouldClose], _previous, onCleanup) => {
      if (!id || !shouldClose) {
        checking.value = false;
        checkError.value = undefined;
        return;
      }
      if (previewBindingsSessionId.value === id) {
        checking.value = false;
        return;
      }
      const controller = new AbortController();
      onCleanup(() => controller.abort());
      checking.value = true;
      checkError.value = undefined;
      try {
        const bindings = await fetchSessionBindings(id, controller.signal);
        if (!controller.signal.aborted && sessionId.value === id) {
          previewBindings.value = bindings;
          previewBindingsSessionId.value = id;
        }
      } catch (caught) {
        if (!controller.signal.aborted && sessionId.value === id) {
          checkError.value = describeApiError(caught, "errors.sessionBindingsLoad");
        }
      } finally {
        if (!controller.signal.aborted && sessionId.value === id) {
          checking.value = false;
        }
      }
    },
    { immediate: true },
  );
  const kind = computed(() =>
    props.target
      ? t(`forms.kind${props.target.kind[0].toUpperCase()}${props.target.kind.slice(1)}`)
      : "",
  );
  const partialResult = computed(
    () => props.groupRemovalPartial ?? props.channelDeletionPartial ?? props.roomDeletionPartial,
  );
  const worktreeCleanupFailure = computed(
    () => props.channelDeletionPartial?.worktreeCleanupFailure,
  );
  const partialStatusKey = computed(() =>
    props.roomDeletionPartial
      ? "notice.roomDeleted"
      : props.channelDeletionPartial
        ? "notice.channelDeleted"
        : "groups.deleted",
  );
  const showChannelCloseCheck = computed(
    () => props.target?.kind === "channel" && props.target.node.status !== "archived",
  );
  const lockCloseSessionForWorktree = computed(
    () => showChannelCloseCheck.value && isWorktreeChannelTarget.value && removeWorktree.value,
  );
  const channelDeleteDetailKey = computed(() =>
    resolveChannelDeleteDetailKey({
      archived: props.target?.kind === "channel" && props.target.node.status === "archived",
      removeWorktree: isWorktreeChannelTarget.value && removeWorktree.value,
    }),
  );
  const removeWorktreeBlockHint = computed(() => {
    if (!isWorktreeChannelTarget.value || worktreePreviewLoading.value || canRemoveWorktree.value) {
      return undefined;
    }
    if (worktreePreviewError.value) {
      return t("channel.worktreeRemoveDisabledPreviewFailed");
    }
    if (worktreePreview.value?.worktreeBlockReason) {
      return t(resolveWorktreeBlockReasonKey(worktreePreview.value.worktreeBlockReason));
    }
    return undefined;
  });
  const dialogLocked = computed(() =>
    isDeleteDialogLocked({
      locked: props.locked,
      groupRemovalPartial: props.groupRemovalPartial,
      channelDeletionPartial: props.channelDeletionPartial,
      roomDeletionPartial: props.roomDeletionPartial,
    }),
  );
  const showGroupContentsCheck = computed(
    () => props.target?.kind === "group" && Boolean(props.groupHasContents) && !dialogLocked.value,
  );
  const confirmBlocked = computed(() =>
    isDeleteConfirmBlocked({
      target: props.target,
      locked: props.locked,
      groupRemovalPartial: props.groupRemovalPartial,
      channelDeletionPartial: props.channelDeletionPartial,
      roomDeletionPartial: props.roomDeletionPartial,
      groupHasContents: props.groupHasContents,
      confirmContents: confirmContents.value,
      sessionId: sessionId.value,
      closeSession: closeSession.value,
      checking: checking.value,
      checkError: checkError.value,
      blockingBindings: blockingBindings.value,
      removeWorktree: removeWorktree.value,
      worktreePreviewLoading: worktreePreviewLoading.value,
      worktreePreviewError: worktreePreviewError.value,
      worktreePreview: worktreePreview.value,
    }),
  );
  const confirmLabel = computed(() => {
    const key = resolveDeleteConfirmLabelKey(props.target, sessionId.value, closeSession.value);
    return key === "forms.removeTitle" ? t(key, { kind: kind.value }) : t(key);
  });

  function confirmDelete(): void {
    if (confirmBlocked.value) {
      return;
    }
    emit(
      "confirm",
      buildDeleteOptions(props.target, sessionId.value, closeSession.value, {
        removeWorktree: removeWorktree.value,
        deleteBranch: deleteBranch.value,
        forceDeleteBranch: forceDeleteBranch.value,
      }),
    );
  }
</script>

<style scoped>
  .node-delete-content {
    display: grid;
    gap: 14px;
    align-content: start;
    min-height: 0;
    overflow-y: auto;
    padding: 4px;
    margin: -4px;
  }

  .node-delete-details {
    overflow-wrap: anywhere;
  }

  .node-delete-content :deep(.node-delete-check),
  .node-delete-content :deep(.node-delete-check[data-state="checked"]) {
    justify-self: start;
    gap: 8px;
    min-height: 28px;
    padding: 0;
    border-color: transparent;
    background: transparent;
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    text-align: start;
  }

  .node-delete-content :deep(.node-delete-check:focus-visible) {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 2px;
  }

  .node-delete-option-group {
    display: grid;
    gap: 4px;
  }

  .worktree-delete-section {
    display: grid;
    gap: 10px;
  }

  .worktree-preview-card {
    display: grid;
    gap: 6px;
    padding: 10px 12px;
    border: 1px solid hsl(var(--border));
    border-radius: 8px;
    background: hsl(var(--muted) / 0.35);
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .worktree-preview-status {
    color: hsl(var(--muted-foreground));
  }

  .worktree-preview-meta {
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr);
    gap: 4px 10px;
    margin: 0;
  }

  .worktree-preview-meta dt {
    color: hsl(var(--muted-foreground));
  }

  .worktree-preview-meta dd {
    min-width: 0;
    margin: 0;
    overflow-wrap: anywhere;
  }

  .worktree-option-hint {
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    overflow-wrap: anywhere;
  }

  .worktree-warning-hint {
    color: hsl(var(--warning));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    overflow-wrap: anywhere;
  }

  .worktree-branch-options {
    display: grid;
    gap: 6px;
    padding-left: 24px;
  }

  .worktree-cleanup-failure {
    display: grid;
    gap: 4px;
    padding: 10px 12px;
    border: 1px solid hsl(var(--destructive) / 0.35);
    border-radius: 8px;
    background: hsl(var(--destructive) / 0.08);
  }

  .worktree-cleanup-failure-title {
    font-weight: 500;
  }
</style>
