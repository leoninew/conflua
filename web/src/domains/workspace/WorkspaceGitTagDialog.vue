<template>
  <AppDialog
    :open="open"
    :title="t('workspace.gitGraph.tagDialogTitle')"
    :busy="busy"
    content-class="ws-git-tag-dialog"
    :initial-focus="initialFocusSelector"
    @close="emit('close')"
    @update:open="(value) => emit('update:open', value)"
  >
    <form
      ref="formRef"
      class="ws-git-tag-form"
      data-testid="ws-gg-tag-dialog"
      @submit.prevent="onSubmit"
    >
      <div class="ws-git-tag-meta">
        <span class="ws-git-tag-meta-label">
          {{ t("workspace.gitGraph.tagDialogTargetLabel") }}
        </span>
        <code class="ws-git-tag-target-sha" :title="targetSha">{{ targetShortSha }}</code>
      </div>

      <div
        v-if="busyAgents.length > 0"
        class="ws-git-tag-callout is-warning"
        data-testid="ws-gg-tag-busy-agents"
      >
        <div class="ws-git-tag-callout-title">
          <AlertTriangle :size="14" aria-hidden="true" />
          <span>{{ t("workspace.gitGraph.busyAgentsTitle") }}</span>
        </div>
        <ul class="ws-git-tag-list">
          <li v-for="agent in busyAgents" :key="`${agent.channelId}\0${agent.memberId}`">
            {{
              t("workspace.gitGraph.busyAgentItem", {
                name: agent.name,
                channel: agent.channelName,
              })
            }}
          </li>
        </ul>
      </div>

      <label class="ws-git-tag-field">
        <span class="ws-git-tag-label">
          <span>{{ t("workspace.gitGraph.tagDialogNameLabel") }}</span>
          <span class="ws-git-tag-required" aria-hidden="true">*</span>
        </span>
        <input
          v-model="tagName"
          type="text"
          class="ws-git-tag-input"
          :class="{ 'is-invalid': Boolean(displayedNameError) }"
          :disabled="busy"
          :placeholder="t('workspace.gitGraph.tagDialogNamePlaceholder')"
          :aria-invalid="Boolean(displayedNameError)"
          :aria-describedby="displayedNameError ? nameErrorId : undefined"
          data-field="tagName"
          data-testid="ws-gg-tag-name-input"
          autocomplete="off"
          spellcheck="false"
          @input="nameTouched = true"
        />
        <span
          v-if="displayedNameError"
          :id="nameErrorId"
          class="ws-git-tag-error"
          role="alert"
          data-testid="ws-gg-tag-name-error"
        >
          {{ displayedNameError }}
        </span>
      </label>

      <div class="ws-git-tag-field">
        <span class="ws-git-tag-label">{{ t("workspace.gitGraph.tagDialogTypeLabel") }}</span>
        <div class="ws-git-tag-type-group" role="radiogroup">
          <button
            type="button"
            class="ws-git-tag-type-btn"
            :class="{ 'is-active': !annotated }"
            role="radio"
            :aria-checked="!annotated"
            :disabled="busy"
            data-testid="ws-gg-tag-type-lightweight"
            @click="onSelectType(false)"
          >
            {{ t("workspace.gitGraph.tagDialogTypeLightweight") }}
          </button>
          <button
            type="button"
            class="ws-git-tag-type-btn"
            :class="{ 'is-active': annotated }"
            role="radio"
            :aria-checked="annotated"
            :disabled="busy"
            data-testid="ws-gg-tag-type-annotated"
            @click="onSelectType(true)"
          >
            {{ t("workspace.gitGraph.tagDialogTypeAnnotated") }}
          </button>
        </div>
      </div>

      <label v-if="annotated" class="ws-git-tag-field">
        <span class="ws-git-tag-label">
          <span>{{ t("workspace.gitGraph.tagDialogMessageLabel") }}</span>
          <span class="ws-git-tag-required" aria-hidden="true">*</span>
        </span>
        <textarea
          v-model="tagMessage"
          rows="3"
          class="ws-git-tag-textarea"
          :class="{ 'is-invalid': Boolean(displayedMessageError) }"
          :disabled="busy"
          :placeholder="t('workspace.gitGraph.tagDialogMessagePlaceholder')"
          :aria-invalid="Boolean(displayedMessageError)"
          :aria-describedby="displayedMessageError ? messageErrorId : undefined"
          data-field="tagMessage"
          data-testid="ws-gg-tag-message-input"
          @input="messageTouched = true"
        />
        <span
          v-if="displayedMessageError"
          :id="messageErrorId"
          class="ws-git-tag-error"
          role="alert"
          data-testid="ws-gg-tag-message-error"
        >
          {{ displayedMessageError }}
        </span>
      </label>

      <label class="ws-git-tag-checkbox-row" :class="{ 'is-disabled': remotes.length === 0 }">
        <input
          v-model="pushAfterCreate"
          type="checkbox"
          class="ws-git-tag-checkbox"
          :disabled="busy || remotes.length === 0"
          data-testid="ws-gg-tag-push-checkbox"
        />
        <span>{{ t("workspace.gitGraph.tagDialogPushAfterCreate") }}</span>
      </label>

      <label v-if="pushAfterCreate && remotes.length > 1" class="ws-git-tag-field">
        <span class="ws-git-tag-label">{{ t("workspace.gitGraph.tagDialogRemoteLabel") }}</span>
        <select
          v-model="selectedRemote"
          class="ws-git-tag-select"
          :disabled="busy"
          data-field="tagRemote"
          data-testid="ws-gg-tag-remote-select"
        >
          <option v-for="remote in remotes" :key="remote.name" :value="remote.name">
            {{ remote.name }}
          </option>
        </select>
      </label>

      <div
        v-if="serverError"
        class="ws-git-tag-callout is-error"
        role="alert"
        data-testid="ws-gg-tag-server-error"
      >
        <div class="ws-git-tag-callout-title">
          <AlertCircle :size="14" aria-hidden="true" />
          <span>{{ serverError }}</span>
        </div>
        <details v-if="serverErrorStderr" class="ws-git-tag-details" open>
          <summary class="ws-git-tag-summary">
            {{ t("workspace.gitGraph.syncErrorDetails") }}
          </summary>
          <pre class="ws-git-tag-stderr">{{ serverErrorStderr }}</pre>
        </details>
        <p v-if="serverErrorRequestId" class="ws-git-tag-req-id">
          {{ t("workspace.gitGraph.syncRequestId", { id: serverErrorRequestId }) }}
        </p>
      </div>

      <footer class="ws-git-tag-footer">
        <button
          type="button"
          class="ws-git-tag-btn"
          :disabled="busy"
          data-testid="ws-gg-tag-cancel"
          @click="emit('close')"
        >
          {{ t("workspace.gitGraph.syncCancel") }}
        </button>
        <button
          type="button"
          class="ws-git-tag-btn is-primary"
          :disabled="busy"
          data-testid="ws-gg-tag-submit"
          @click="onSubmit"
        >
          <LoaderCircle v-if="busy" class="ws-git-tag-spin" :size="13" aria-hidden="true" />
          <span>{{ t("workspace.gitGraph.tagDialogConfirm") }}</span>
        </button>
      </footer>
    </form>
  </AppDialog>
</template>

<script setup lang="ts">
  import { AlertCircle, AlertTriangle, LoaderCircle } from "@lucide/vue";
  import { computed, ref, watch } from "vue";

  import AppDialog from "@/components/AppDialog.vue";
  import { validateWorktreeBaseBranch } from "@/domains/channel/worktreeName";
  import type { WorkspaceBusyAgent, WorkspaceGitRemote } from "@/services/workspaceFilesApi";
  import { useWorkspaceText } from "./workspaceI18n";

  const props = withDefaults(
    defineProps<{
      open: boolean;
      targetSha: string;
      targetShortSha: string;
      remotes?: readonly WorkspaceGitRemote[];
      busy?: boolean;
      busyAgents?: readonly WorkspaceBusyAgent[];
      serverError?: string;
      serverErrorStderr?: string;
      serverErrorRequestId?: string;
    }>(),
    {
      remotes: () => [],
      busy: false,
      busyAgents: () => [],
      serverError: "",
      serverErrorStderr: "",
      serverErrorRequestId: "",
    },
  );

  const emit = defineEmits<{
    close: [];
    "update:open": [open: boolean];
    submit: [
      payload: {
        name: string;
        annotated: boolean;
        message: string;
        push: boolean;
        remote?: string;
      },
    ];
  }>();

  const t = useWorkspaceText();
  const initialFocusSelector = '[data-field="tagName"]';
  const nameErrorId = "ws-gg-tag-name-error";
  const messageErrorId = "ws-gg-tag-message-error";
  const formRef = ref<HTMLFormElement | null>(null);
  const tagName = ref("");
  const annotated = ref(false);
  const tagMessage = ref("");
  const pushAfterCreate = ref(false);
  const selectedRemote = ref("");
  const nameTouched = ref(false);
  const messageTouched = ref(false);

  function defaultRemoteName(): string {
    const origin = props.remotes.find((item) => item.name === "origin");
    return origin?.name ?? props.remotes[0]?.name ?? "";
  }

  const nameValidationError = computed(() => {
    const trimmed = tagName.value.trim();
    if (!trimmed) {
      return t("workspace.gitGraph.tagDialogNameRequired");
    }
    if (trimmed === "HEAD" || trimmed.startsWith("refs/") || validateWorktreeBaseBranch(trimmed)) {
      return t("workspace.gitGraph.tagDialogNameInvalid");
    }
    return "";
  });

  const messageValidationError = computed(() => {
    if (!annotated.value) {
      return "";
    }
    if (!tagMessage.value.trim()) {
      return t("workspace.gitGraph.tagDialogMessageRequired");
    }
    return "";
  });

  const displayedNameError = computed(() => {
    if (!nameTouched.value && !tagName.value.trim()) {
      return "";
    }
    return nameValidationError.value;
  });

  const displayedMessageError = computed(() => {
    if (!annotated.value || (!messageTouched.value && !tagMessage.value.trim())) {
      return "";
    }
    return messageValidationError.value;
  });

  watch(
    () => props.open,
    (open) => {
      if (open) {
        tagName.value = "";
        annotated.value = false;
        tagMessage.value = "";
        pushAfterCreate.value = false;
        selectedRemote.value = defaultRemoteName();
        nameTouched.value = false;
        messageTouched.value = false;
      }
    },
  );

  watch(
    () => props.remotes,
    () => {
      if (!props.remotes.some((item) => item.name === selectedRemote.value)) {
        selectedRemote.value = defaultRemoteName();
      }
      if (props.remotes.length === 0) {
        pushAfterCreate.value = false;
      }
    },
  );

  function onSelectType(nextAnnotated: boolean): void {
    annotated.value = nextAnnotated;
    if (!nextAnnotated) {
      messageTouched.value = false;
    }
  }

  function focusInvalid(): void {
    const root = formRef.value;
    if (!root || typeof root.querySelector !== "function") {
      return;
    }
    const field = nameValidationError.value
      ? "tagName"
      : messageValidationError.value
        ? "tagMessage"
        : null;
    if (!field) {
      return;
    }
    const el = root.querySelector<HTMLElement>(`[data-field="${field}"]`);
    el?.focus();
  }

  function onSubmit(): void {
    if (props.busy) {
      return;
    }
    nameTouched.value = true;
    if (annotated.value) {
      messageTouched.value = true;
    }
    if (nameValidationError.value || messageValidationError.value) {
      focusInvalid();
      return;
    }
    const push = pushAfterCreate.value && props.remotes.length > 0;
    const remote = push && props.remotes.length > 1 ? selectedRemote.value || undefined : undefined;
    emit("submit", {
      name: tagName.value.trim(),
      annotated: annotated.value,
      message: annotated.value ? tagMessage.value.trim() : "",
      push,
      ...(remote ? { remote } : {}),
    });
  }

  defineExpose({
    tagName,
    annotated,
    tagMessage,
    pushAfterCreate,
    selectedRemote,
    nameValidationError,
    messageValidationError,
    displayedNameError,
    displayedMessageError,
    onSelectType,
    focusInvalid,
    onSubmit,
  });
</script>

<style scoped>
  :global(.ws-git-tag-dialog) {
    width: min(480px, calc(100vw - 32px));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
  }

  .ws-git-tag-form {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 0 20px 20px;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .ws-git-tag-meta {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .ws-git-tag-meta-label {
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .ws-git-tag-target-sha {
    padding: 2px 6px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--background));
    color: hsl(var(--foreground));
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
    font-size: var(--font-size-caption);
  }

  .ws-git-tag-field {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .ws-git-tag-label {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .ws-git-tag-required {
    color: hsl(var(--destructive));
  }

  .ws-git-tag-input,
  .ws-git-tag-select {
    height: 32px;
    padding: 0 10px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--background));
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
  }

  .ws-git-tag-textarea {
    padding: 8px 10px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--background));
    color: hsl(var(--foreground));
    font-family: inherit;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    resize: vertical;
  }

  .ws-git-tag-input:focus-visible,
  .ws-git-tag-textarea:focus-visible,
  .ws-git-tag-select:focus-visible,
  .ws-git-tag-type-btn:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -1px;
  }

  .ws-git-tag-input.is-invalid,
  .ws-git-tag-textarea.is-invalid {
    border-color: hsl(var(--destructive));
  }

  .ws-git-tag-error {
    color: hsl(var(--destructive));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
  }

  .ws-git-tag-type-group {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 6px;
  }

  .ws-git-tag-type-btn {
    height: 30px;
    padding: 0 10px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .ws-git-tag-type-btn:hover:not(:disabled) {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .ws-git-tag-type-btn.is-active {
    border-color: hsl(var(--primary));
    background: hsl(var(--primary) / 0.12);
    color: hsl(var(--primary));
  }

  .ws-git-tag-checkbox-row {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    cursor: pointer;
    user-select: none;
  }

  .ws-git-tag-checkbox-row.is-disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }

  .ws-git-tag-checkbox {
    width: 14px;
    height: 14px;
    accent-color: hsl(var(--primary-button));
  }

  .ws-git-tag-callout {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px 12px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
  }

  .ws-git-tag-callout.is-warning {
    border-color: hsl(var(--warning) / 0.35);
    background: hsl(var(--warning) / 0.08);
    color: hsl(var(--warning));
  }

  .ws-git-tag-callout.is-error {
    border-color: hsl(var(--destructive) / 0.35);
    background: hsl(var(--destructive) / 0.08);
    color: hsl(var(--destructive));
  }

  .ws-git-tag-callout-title {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .ws-git-tag-list {
    margin: 0;
    padding-left: 18px;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: 1.5;
  }

  .ws-git-tag-details {
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--background) / 0.65);
    overflow: hidden;
  }

  .ws-git-tag-summary {
    padding: 5px 8px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    font-weight: 500;
    cursor: pointer;
    user-select: none;
  }

  .ws-git-tag-stderr {
    margin: 0;
    max-height: 140px;
    padding: 8px 10px;
    border-top: 1px solid hsl(var(--border));
    overflow: auto;
    color: hsl(var(--foreground));
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
    font-size: var(--font-size-caption);
    line-height: 1.45;
    white-space: pre-wrap;
    word-break: break-word;
  }

  .ws-git-tag-req-id {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
    font-size: var(--font-size-micro);
  }

  .ws-git-tag-footer {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
    padding-top: 4px;
  }

  .ws-git-tag-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    height: 30px;
    padding: 0 12px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: 1;
    font-weight: 500;
  }

  .ws-git-tag-btn:hover:not(:disabled) {
    background: hsl(var(--muted));
  }

  .ws-git-tag-btn.is-primary {
    border-color: hsl(var(--primary-button));
    background: hsl(var(--primary-button));
    color: hsl(var(--primary-foreground));
  }

  .ws-git-tag-btn.is-primary:hover:not(:disabled) {
    opacity: 0.92;
  }

  .ws-git-tag-btn:disabled {
    opacity: 0.5;
  }

  .ws-git-tag-spin {
    animation: ws-git-tag-spin 800ms linear infinite;
  }

  @keyframes ws-git-tag-spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
