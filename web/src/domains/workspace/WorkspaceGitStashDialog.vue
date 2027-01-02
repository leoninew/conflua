<template>
  <AppDialog
    :open="open"
    :title="t('workspace.gitGraph.stashDialogTitle')"
    :busy="busy"
    content-class="ws-git-stash-dialog"
    :initial-focus="initialFocusSelector"
    @close="emit('close')"
    @update:open="(value) => emit('update:open', value)"
  >
    <form class="ws-git-stash-form" data-testid="ws-gg-stash-dialog" @submit.prevent="onSubmit">
      <div v-if="uncommittedCount > 0" class="ws-git-stash-meta">
        <span class="ws-git-stash-meta-badge">
          {{ t("workspace.gitGraph.uncommittedChanges", { count: uncommittedCount }) }}
        </span>
      </div>

      <div
        v-if="busyAgents.length > 0"
        class="ws-git-stash-callout is-warning"
        data-testid="ws-gg-stash-busy-agents"
      >
        <div class="ws-git-stash-callout-title">
          <AlertTriangle :size="14" aria-hidden="true" />
          <span>{{ t("workspace.gitGraph.busyAgentsTitle") }}</span>
        </div>
        <ul class="ws-git-stash-list">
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

      <label class="ws-git-stash-field">
        <span class="ws-git-stash-label">{{ t("workspace.gitGraph.stashMessageLabel") }}</span>
        <input
          ref="messageInputRef"
          v-model="message"
          type="text"
          class="ws-git-stash-input"
          :disabled="busy"
          :placeholder="t('workspace.gitGraph.stashMessagePlaceholder')"
          data-field="stashMessage"
          data-testid="ws-gg-stash-message-input"
          autocomplete="off"
        />
      </label>

      <label class="ws-git-stash-checkbox-row">
        <input
          v-model="includeUntracked"
          type="checkbox"
          class="ws-git-stash-checkbox"
          :disabled="busy"
          data-testid="ws-gg-stash-untracked-checkbox"
        />
        <span>{{ t("workspace.gitGraph.stashIncludeUntracked") }}</span>
      </label>

      <div
        v-if="serverError"
        class="ws-git-stash-callout is-error"
        role="alert"
        data-testid="ws-gg-stash-server-error"
      >
        <div class="ws-git-stash-callout-title">
          <AlertCircle :size="14" aria-hidden="true" />
          <span>{{ serverError }}</span>
        </div>
        <details v-if="serverErrorStderr" class="ws-git-stash-details" open>
          <summary class="ws-git-stash-summary">
            {{ t("workspace.gitGraph.syncErrorDetails") }}
          </summary>
          <pre class="ws-git-stash-stderr">{{ serverErrorStderr }}</pre>
        </details>
        <p v-if="serverErrorRequestId" class="ws-git-stash-req-id">
          {{ t("workspace.gitGraph.syncRequestId", { id: serverErrorRequestId }) }}
        </p>
      </div>

      <footer class="ws-git-stash-footer">
        <button
          type="button"
          class="ws-git-stash-btn"
          :disabled="busy"
          data-testid="ws-gg-stash-cancel"
          @click="emit('close')"
        >
          {{ t("workspace.gitGraph.syncCancel") }}
        </button>
        <button
          type="button"
          class="ws-git-stash-btn is-primary"
          :disabled="busy"
          data-testid="ws-gg-stash-submit"
          @click="onSubmit"
        >
          <LoaderCircle v-if="busy" class="ws-git-stash-spin" :size="13" aria-hidden="true" />
          <span>{{ t("workspace.gitGraph.stashDialogConfirm") }}</span>
        </button>
      </footer>
    </form>
  </AppDialog>
</template>

<script setup lang="ts">
  import { AlertCircle, AlertTriangle, LoaderCircle } from "@lucide/vue";
  import { ref, watch } from "vue";

  import AppDialog from "@/components/AppDialog.vue";
  import type { WorkspaceBusyAgent } from "@/services/workspaceFilesApi";
  import { useWorkspaceText } from "./workspaceI18n";

  const props = withDefaults(
    defineProps<{
      open: boolean;
      uncommittedCount?: number;
      busy?: boolean;
      busyAgents?: readonly WorkspaceBusyAgent[];
      serverError?: string;
      serverErrorStderr?: string;
      serverErrorRequestId?: string;
    }>(),
    {
      uncommittedCount: 0,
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
    submit: [payload: { message: string; includeUntracked: boolean }];
  }>();

  const t = useWorkspaceText();
  const initialFocusSelector = '[data-field="stashMessage"]';
  const message = ref("");
  const includeUntracked = ref(false);
  const messageInputRef = ref<HTMLInputElement | null>(null);

  watch(
    () => props.open,
    (open) => {
      if (open) {
        message.value = "";
        includeUntracked.value = false;
      }
    },
  );

  function onSubmit(): void {
    if (props.busy) {
      return;
    }
    emit("submit", {
      message: message.value.trim(),
      includeUntracked: includeUntracked.value,
    });
  }

  defineExpose({
    message,
    includeUntracked,
    onSubmit,
  });
</script>

<style scoped>
  :global(.ws-git-stash-dialog) {
    width: min(460px, calc(100vw - 32px));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
  }

  .ws-git-stash-form {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 0 20px 20px;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .ws-git-stash-meta {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .ws-git-stash-meta-badge {
    display: inline-flex;
    align-items: center;
    padding: 2px 8px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--muted) / 0.5);
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .ws-git-stash-field {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .ws-git-stash-label {
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .ws-git-stash-input {
    height: 32px;
    padding: 0 10px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--background));
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
  }

  .ws-git-stash-input:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -1px;
  }

  .ws-git-stash-checkbox-row {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    cursor: pointer;
    user-select: none;
  }

  .ws-git-stash-checkbox {
    width: 14px;
    height: 14px;
    accent-color: hsl(var(--primary-button));
  }

  .ws-git-stash-callout {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px 12px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
  }

  .ws-git-stash-callout.is-warning {
    border-color: hsl(var(--warning) / 0.35);
    background: hsl(var(--warning) / 0.08);
    color: hsl(var(--warning));
  }

  .ws-git-stash-callout.is-error {
    border-color: hsl(var(--destructive) / 0.35);
    background: hsl(var(--destructive) / 0.08);
    color: hsl(var(--destructive));
  }

  .ws-git-stash-callout-title {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .ws-git-stash-list {
    margin: 0;
    padding-left: 18px;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: 1.5;
  }

  .ws-git-stash-details {
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--background) / 0.65);
    overflow: hidden;
  }

  .ws-git-stash-summary {
    padding: 5px 8px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    font-weight: 500;
    cursor: pointer;
    user-select: none;
  }

  .ws-git-stash-stderr {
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

  .ws-git-stash-req-id {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
    font-size: var(--font-size-micro);
  }

  .ws-git-stash-footer {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
    padding-top: 4px;
  }

  .ws-git-stash-btn {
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

  .ws-git-stash-btn:hover:not(:disabled) {
    background: hsl(var(--muted));
  }

  .ws-git-stash-btn.is-primary {
    border-color: hsl(var(--primary-button));
    background: hsl(var(--primary-button));
    color: hsl(var(--primary-foreground));
  }

  .ws-git-stash-btn.is-primary:hover:not(:disabled) {
    opacity: 0.92;
  }

  .ws-git-stash-btn:disabled {
    opacity: 0.5;
  }

  .ws-git-stash-spin {
    animation: ws-git-stash-spin 800ms linear infinite;
  }

  @keyframes ws-git-stash-spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
