<template>
  <AppDialog
    :open="open"
    :title="t('channel.create')"
    :busy="busy"
    initial-focus="#channel-name"
    @close="close"
  >
    <form class="setup-form" novalidate @submit.prevent="submit">
      <div class="setup-form-content">
        <div class="setup-field">
          <label for="channel-name">
            {{ t("channel.name") }}
            <span class="required-mark">*</span>
          </label>
          <AppInput
            id="channel-name"
            v-model="name"
            maxlength="40"
            :disabled="busy || step === 'unknown'"
            :invalid="!!nameError"
            :clear-label="t('channel.clearName')"
            :aria-describedby="nameError ? 'channel-name-error' : undefined"
            autocomplete="off"
          />
          <p v-if="nameError" id="channel-name-error" class="field-error">
            {{ t("validation.name") }}
          </p>
        </div>
        <div class="setup-field">
          <label for="channel-description">{{ t("channel.description") }}</label>
          <AppInput
            id="channel-description"
            v-model="description"
            maxlength="300"
            :disabled="busy || step === 'unknown'"
            :clear-label="t('setup.clearDescription')"
          />
        </div>
        <div class="setup-field">
          <AppCheckbox
            v-model="useWorktree"
            class="channel-worktree-option"
            :disabled="busy || step === 'unknown'"
          >
            {{ t("channel.worktreeOption") }}
          </AppCheckbox>
        </div>
        <template v-if="useWorktree">
          <div class="setup-field">
            <label for="channel-worktree-base-branch">{{ t("channel.worktreeBaseBranch") }}</label>
            <AppInput
              id="channel-worktree-base-branch"
              v-model="baseBranch"
              :list="branchSuggestions.length ? baseBranchListId : undefined"
              :placeholder="t('channel.worktreeBaseBranchPlaceholder')"
              :disabled="busy || step === 'unknown'"
              :invalid="!!baseBranchError"
              :clear-label="t('channel.clearWorktreeBaseBranch')"
              :aria-describedby="baseBranchDescribedBy"
              autocomplete="off"
            />
            <datalist v-if="branchSuggestions.length" :id="baseBranchListId">
              <option v-for="branch in branchSuggestions" :key="branch" :value="branch" />
            </datalist>
            <p v-if="baseBranchError" id="channel-worktree-base-branch-error" class="field-error">
              {{ t(baseBranchError) }}
            </p>
            <p
              v-else-if="worktreeContextLoading"
              id="channel-worktree-base-branch-hint"
              class="channel-preview"
              role="status"
            >
              {{ t("channel.worktreeContextLoading") }}
            </p>
            <p
              v-else-if="worktreeContextNotice"
              id="channel-worktree-base-branch-hint"
              class="channel-preview"
            >
              {{ worktreeContextNotice }}
            </p>
          </div>
          <div class="setup-field">
            <label for="channel-worktree-name">{{ t("channel.worktreeName") }}</label>
            <AppInput
              id="channel-worktree-name"
              v-model="worktreeName"
              :maxlength="WORKTREE_NAME_MAX_LENGTH"
              :placeholder="t('channel.worktreeNamePlaceholder')"
              :disabled="busy || step === 'unknown'"
              :invalid="!!worktreeNameError"
              :clear-label="t('channel.clearWorktreeName')"
              :aria-describedby="
                worktreeNameError
                  ? 'channel-worktree-name-error'
                  : hasWorktreePreview
                    ? 'channel-worktree-preview'
                    : undefined
              "
              autocomplete="off"
            />
            <p v-if="worktreeNameError" id="channel-worktree-name-error" class="field-error">
              {{ t(worktreeNameError) }}
            </p>
            <div
              v-else-if="hasWorktreePreview"
              id="channel-worktree-preview"
              class="channel-preview"
            >
              <p v-if="worktreePreviewPath">
                {{
                  t(
                    worktreeName.trim()
                      ? "channel.worktreePreview"
                      : "channel.worktreeEstimatedPreview",
                    { path: worktreePreviewPath },
                  )
                }}
              </p>
              <p v-if="worktreePreviewBranch">
                {{ t("channel.worktreeBranchPreview", { branch: worktreePreviewBranch }) }}
              </p>
              <p v-if="trimmedBaseBranch">
                {{ t("channel.worktreeBaseBranchPreview", { baseBranch: trimmedBaseBranch }) }}
              </p>
            </div>
          </div>
        </template>
        <p v-if="error" class="field-error" role="alert">
          {{ t(error) }}
        </p>
        <p v-if="step === 'unknown'" class="channel-unknown" role="status">
          {{ t("channel.unknownHint") }}
          <button type="button" class="channel-link" :disabled="busy" @click="lookup()">
            {{ t("channel.lookup") }}
          </button>
        </p>
      </div>
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="busy" @click="close">
          {{ t("common.cancel") }}
        </AppButton>
        <AppButton
          type="submit"
          :loading="busy"
          :loading-label="t('channel.creating')"
          :disabled="step === 'unknown'"
        >
          {{ t("channel.createAction") }}
        </AppButton>
      </footer>
    </form>
  </AppDialog>
</template>

<script setup lang="ts">
  import { computed, ref, useId, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppCheckbox from "@/components/AppCheckbox.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import AppInput from "@/components/AppInput.vue";
  import { useChannelCreation } from "@/domains/channel/useChannelCreation";
  import {
    WORKTREE_NAME_MAX_LENGTH,
    previewSiblingWorktreePath,
    previewWorktreeBranchName,
    validateWorktreeBaseBranch,
    validateWorktreeName,
  } from "@/domains/channel/worktreeName";

  const props = defineProps<{
    open: boolean;
    roomId?: string;
    sourceChannelId?: string;
    workspacePath?: string;
  }>();
  const emit = defineEmits<{
    close: [];
    created: [channelId: string];
  }>();
  const { t } = useI18n();
  const baseBranchListId = useId();
  const creation = useChannelCreation(
    () => props.roomId,
    () => props.sourceChannelId,
  );
  const {
    name,
    description,
    useWorktree,
    worktreeName,
    baseBranch,
    worktreeContext,
    worktreeContextLoading,
    worktreeContextError,
    step,
    channelId,
    error,
    busy,
    reset,
    abortWorktreeContext,
    submit: createChannel,
    lookup: lookupChannel,
  } = creation;
  const submitted = ref(false);
  const nameError = computed(() => submitted.value && !name.value.trim());
  const baseBranchError = computed(() =>
    submitted.value && useWorktree.value ? validateWorktreeBaseBranch(baseBranch.value) : undefined,
  );
  const worktreeNameError = computed(() =>
    submitted.value && useWorktree.value ? validateWorktreeName(worktreeName.value) : undefined,
  );
  const trimmedBaseBranch = computed(() => baseBranch.value.trim());
  const branchSuggestions = computed(() => worktreeContext.value?.branches ?? []);
  const worktreeContextNotice = computed(() => {
    const context = worktreeContext.value;
    if (context?.errorCode === "worktree_repository_root_required") {
      return t("channel.worktreeContextNotRepoRoot");
    }
    if (context?.errorCode === "worktree_git_unavailable") {
      return t("channel.worktreeContextGitUnavailable");
    }
    if (context?.errorCode === "worktree_git_failed") {
      return t("channel.worktreeContextGitFailed");
    }
    if (worktreeContextError.value) {
      return t("channel.worktreeContextLoadFailed");
    }
    if (context && !context.currentBranch && context.headShortCommit) {
      return t("channel.worktreeContextDetachedHead", { commit: context.headShortCommit });
    }
    return undefined;
  });
  const baseBranchDescribedBy = computed(() =>
    baseBranchError.value
      ? "channel-worktree-base-branch-error"
      : worktreeContextLoading.value || worktreeContextNotice.value
        ? "channel-worktree-base-branch-hint"
        : undefined,
  );
  const worktreePreviewPath = computed(() =>
    useWorktree.value
      ? previewSiblingWorktreePath(props.workspacePath, name.value, worktreeName.value)
      : undefined,
  );
  const worktreePreviewBranch = computed(() =>
    useWorktree.value ? previewWorktreeBranchName(name.value, worktreeName.value) : undefined,
  );
  const hasWorktreePreview = computed(
    () =>
      Boolean(worktreePreviewPath.value) ||
      Boolean(worktreePreviewBranch.value) ||
      Boolean(trimmedBaseBranch.value),
  );

  watch(
    () => props.open,
    (open) => {
      if (open) {
        reset();
      } else {
        abortWorktreeContext();
      }
      submitted.value = false;
    },
  );

  function close(): void {
    if (busy.value) {
      return;
    }
    emit("close");
  }

  async function submit(): Promise<void> {
    if (busy.value) {
      return;
    }
    submitted.value = true;
    if (
      !name.value.trim() ||
      (useWorktree.value &&
        (validateWorktreeBaseBranch(baseBranch.value) || validateWorktreeName(worktreeName.value)))
    ) {
      return;
    }
    if (await createChannel()) {
      emit("created", channelId.value!);
    }
  }

  async function lookup(): Promise<void> {
    if (channelId.value && (await lookupChannel(channelId.value))) {
      emit("created", channelId.value);
    }
  }
</script>

<style scoped>
  .channel-worktree-option {
    justify-self: start;
    padding: 6px 8px;
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
  }
  .channel-worktree-option:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 2px;
  }
  .channel-preview {
    display: grid;
    gap: 2px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    word-break: break-all;
  }
  .channel-unknown {
    color: hsl(var(--warning));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .channel-link {
    color: hsl(var(--primary));
    text-decoration: underline;
  }
</style>
