<template>
  <AppDialog
    :open="open"
    :title="title"
    :busy="busy"
    content-class="ws-git-action-dialog"
    @close="emit('close')"
    @update:open="(value) => emit('update:open', value)"
  >
    <div class="ws-git-dialog-body" data-testid="ws-git-action-dialog">
      <p class="ws-git-dialog-desc">{{ description }}</p>

      <label v-if="checkboxLabel" class="ws-git-dialog-checkbox-row">
        <input
          type="checkbox"
          class="ws-git-dialog-checkbox"
          :checked="checkboxChecked"
          :disabled="busy"
          data-testid="ws-git-dialog-checkbox"
          @change="onCheckboxChange"
        />
        <span>{{ checkboxLabel }}</span>
      </label>

      <label v-if="remoteOptions.length > 1" class="ws-git-dialog-remote-field">
        <span class="ws-git-dialog-remote-label">
          {{ remoteLabel || t("workspace.gitGraph.remoteSelectLabel") }}
        </span>
        <select
          class="ws-git-dialog-select"
          :value="selectedRemote"
          :disabled="busy"
          data-testid="ws-git-dialog-remote-select"
          @change="onRemoteChange"
        >
          <option v-for="remote in remoteOptions" :key="remote.name" :value="remote.name">
            {{ remote.name }}
          </option>
        </select>
      </label>

      <div
        v-if="busyAgents.length > 0"
        class="ws-git-dialog-callout is-warning"
        data-testid="ws-git-dialog-busy-agents"
      >
        <div class="ws-git-dialog-callout-title">
          <AlertTriangle :size="14" aria-hidden="true" />
          <span>{{ t("workspace.gitGraph.busyAgentsTitle") }}</span>
        </div>
        <ul class="ws-git-dialog-list">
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

      <div
        v-if="conflictedFiles.length > 0"
        class="ws-git-dialog-callout is-error"
        data-testid="ws-git-dialog-conflicts"
      >
        <div class="ws-git-dialog-callout-title">
          <AlertCircle :size="14" aria-hidden="true" />
          <span>{{ t("workspace.gitGraph.syncConflictedFiles") }}</span>
        </div>
        <ul class="ws-git-dialog-list is-mono">
          <li v-for="file in conflictedFiles" :key="file">{{ file }}</li>
        </ul>
      </div>

      <details
        v-if="gitStderr"
        class="ws-git-dialog-details"
        :open="expandErrorByDefault"
        data-testid="ws-git-dialog-stderr-wrap"
      >
        <summary class="ws-git-dialog-summary">
          {{ t("workspace.gitGraph.syncErrorDetails") }}
        </summary>
        <pre class="ws-git-dialog-stderr" data-testid="ws-git-dialog-stderr">{{ gitStderr }}</pre>
      </details>

      <p v-if="requestId" class="ws-git-dialog-req-id" data-testid="ws-git-dialog-request-id">
        {{ t("workspace.gitGraph.syncRequestId", { id: requestId }) }}
      </p>

      <footer class="ws-git-dialog-footer">
        <button
          type="button"
          class="ws-git-dialog-btn"
          :disabled="busy"
          data-testid="ws-git-dialog-cancel"
          @click="emit('close')"
        >
          {{ cancelText }}
        </button>

        <button
          v-if="confirmLabel"
          type="button"
          class="ws-git-dialog-btn"
          :class="confirmTone === 'destructive' ? 'is-destructive' : 'is-primary'"
          :disabled="busy"
          data-testid="ws-git-dialog-confirm"
          @click="emit('confirm')"
        >
          <LoaderCircle v-if="busy" class="ws-git-dialog-spin" :size="13" aria-hidden="true" />
          <span>{{ confirmLabel }}</span>
        </button>
      </footer>
    </div>
  </AppDialog>
</template>

<script setup lang="ts">
  import { AlertCircle, AlertTriangle, LoaderCircle } from "@lucide/vue";
  import { computed } from "vue";

  import AppDialog from "@/components/AppDialog.vue";
  import type { WorkspaceBusyAgent, WorkspaceGitRemote } from "@/services/workspaceFilesApi";
  import { useWorkspaceText } from "./workspaceI18n";

  const props = withDefaults(
    defineProps<{
      open: boolean;
      title: string;
      description: string;
      confirmLabel?: string;
      cancelLabel?: string;
      confirmTone?: "primary" | "destructive";
      busy?: boolean;
      busyAgents?: readonly WorkspaceBusyAgent[];
      gitStderr?: string;
      conflictedFiles?: readonly string[];
      requestId?: string;
      expandErrorByDefault?: boolean;
      checkboxLabel?: string;
      checkboxChecked?: boolean;
      remoteOptions?: readonly WorkspaceGitRemote[];
      selectedRemote?: string;
      remoteLabel?: string;
    }>(),
    {
      confirmLabel: "",
      cancelLabel: "",
      confirmTone: "primary",
      busy: false,
      busyAgents: () => [],
      gitStderr: "",
      conflictedFiles: () => [],
      requestId: "",
      expandErrorByDefault: false,
      checkboxLabel: "",
      checkboxChecked: false,
      remoteOptions: () => [],
      selectedRemote: "",
      remoteLabel: "",
    },
  );

  const emit = defineEmits<{
    close: [];
    confirm: [];
    "update:open": [open: boolean];
    "update:checkboxChecked": [checked: boolean];
    "update:selectedRemote": [remote: string];
  }>();

  function onCheckboxChange(event: Event): void {
    const checked = Boolean((event.target as HTMLInputElement | null)?.checked);
    emit("update:checkboxChecked", checked);
  }

  function onRemoteChange(event: Event): void {
    const value = (event.target as HTMLSelectElement | null)?.value ?? "";
    emit("update:selectedRemote", value);
  }

  const t = useWorkspaceText();

  const cancelText = computed(() => {
    if (props.cancelLabel) {
      return props.cancelLabel;
    }
    return props.confirmLabel
      ? t("workspace.gitGraph.syncCancel")
      : t("workspace.gitGraph.syncClose");
  });
</script>

<style scoped>
  :global(.ws-git-action-dialog) {
    width: min(520px, calc(100vw - 32px));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
  }

  .ws-git-dialog-body {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 0 20px 20px;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .ws-git-dialog-desc {
    margin: 0;
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
  }

  .ws-git-dialog-checkbox-row {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    cursor: pointer;
    user-select: none;
  }

  .ws-git-dialog-checkbox {
    width: 14px;
    height: 14px;
    accent-color: hsl(var(--primary-button));
  }

  .ws-git-dialog-remote-field {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .ws-git-dialog-remote-label {
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .ws-git-dialog-select {
    height: 32px;
    padding: 0 10px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--background));
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
  }

  .ws-git-dialog-select:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -1px;
  }

  .ws-git-dialog-callout {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px 12px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
  }

  .ws-git-dialog-callout.is-warning {
    border-color: hsl(var(--warning) / 0.35);
    background: hsl(var(--warning) / 0.08);
    color: hsl(var(--warning));
  }

  .ws-git-dialog-callout.is-error {
    border-color: hsl(var(--destructive) / 0.35);
    background: hsl(var(--destructive) / 0.08);
    color: hsl(var(--destructive));
  }

  .ws-git-dialog-callout-title {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .ws-git-dialog-list {
    margin: 0;
    padding-left: 18px;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: 1.5;
  }

  .ws-git-dialog-list.is-mono {
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
    word-break: break-all;
  }

  .ws-git-dialog-details {
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--background) / 0.65);
    overflow: hidden;
  }

  .ws-git-dialog-summary {
    padding: 6px 10px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    font-weight: 500;
    cursor: pointer;
    user-select: none;
  }

  .ws-git-dialog-summary:hover {
    color: hsl(var(--foreground));
  }

  .ws-git-dialog-stderr {
    margin: 0;
    max-height: 220px;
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

  .ws-git-dialog-req-id {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
    font-size: var(--font-size-micro);
  }

  .ws-git-dialog-footer {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
    padding-top: 4px;
  }

  .ws-git-dialog-btn {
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

  .ws-git-dialog-btn:hover:not(:disabled) {
    background: hsl(var(--muted));
  }

  .ws-git-dialog-btn.is-primary {
    border-color: hsl(var(--primary-button));
    background: hsl(var(--primary-button));
    color: hsl(var(--primary-foreground));
  }

  .ws-git-dialog-btn.is-primary:hover:not(:disabled) {
    opacity: 0.92;
  }

  .ws-git-dialog-btn.is-destructive {
    border-color: hsl(var(--destructive));
    background: hsl(var(--destructive));
    color: hsl(var(--destructive-foreground));
  }

  .ws-git-dialog-btn.is-destructive:hover:not(:disabled) {
    opacity: 0.92;
  }

  .ws-git-dialog-btn:disabled {
    opacity: 0.5;
  }

  .ws-git-dialog-spin {
    animation: ws-git-dialog-spin 800ms linear infinite;
  }

  @keyframes ws-git-dialog-spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
