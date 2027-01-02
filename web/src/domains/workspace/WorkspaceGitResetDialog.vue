<template>
  <AppDialog
    :open="open"
    :title="t('workspace.gitGraph.resetDialogTitle')"
    :busy="busy"
    content-class="ws-git-reset-dialog"
    @close="emit('close')"
    @update:open="(value) => emit('update:open', value)"
  >
    <form class="ws-git-reset-form" data-testid="ws-gg-reset-dialog" @submit.prevent="onSubmit">
      <div class="ws-git-reset-meta-list">
        <div v-if="currentBranch" class="ws-git-reset-meta-row">
          <span class="ws-git-reset-meta-label">
            {{ t("workspace.gitGraph.resetDialogBranchLabel") }}
          </span>
          <code class="ws-git-reset-code">{{ currentBranch }}</code>
        </div>
        <div class="ws-git-reset-meta-row">
          <span class="ws-git-reset-meta-label">
            {{ t("workspace.gitGraph.resetDialogTargetLabel") }}
          </span>
          <code class="ws-git-reset-code" :title="targetSha">{{ targetShortSha }}</code>
          <span v-if="targetSubject" class="ws-git-reset-subject" :title="targetSubject">
            {{ targetSubject }}
          </span>
        </div>
      </div>

      <div
        v-if="busyAgents.length > 0"
        class="ws-git-reset-callout is-warning"
        data-testid="ws-gg-reset-busy-agents"
      >
        <div class="ws-git-reset-callout-title">
          <AlertTriangle :size="14" aria-hidden="true" />
          <span>{{ t("workspace.gitGraph.busyAgentsTitle") }}</span>
        </div>
        <ul class="ws-git-reset-list">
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

      <fieldset class="ws-git-reset-fieldset" :disabled="busy">
        <legend class="ws-git-reset-legend">
          <span>{{ t("workspace.gitGraph.resetDialogModeLabel") }}</span>
          <span class="ws-git-reset-required" aria-hidden="true">*</span>
        </legend>

        <label
          v-for="option in modeOptions"
          :key="option.value"
          class="ws-git-reset-option"
          :class="{
            'is-selected': mode === option.value,
            'is-danger': option.value === 'hard' && mode === 'hard',
          }"
          :data-testid="`ws-gg-reset-mode-${option.value}`"
        >
          <input
            v-model="mode"
            type="radio"
            name="git-reset-mode"
            class="ws-git-reset-radio"
            :value="option.value"
            :data-field="`resetMode-${option.value}`"
          />
          <span class="ws-git-reset-option-copy">
            <span class="ws-git-reset-option-title">{{ option.title }}</span>
            <span class="ws-git-reset-option-desc">{{ option.description }}</span>
          </span>
        </label>
      </fieldset>

      <div
        v-if="mode === 'hard'"
        class="ws-git-reset-callout is-error"
        role="alert"
        data-testid="ws-gg-reset-hard-warning"
      >
        <div class="ws-git-reset-callout-title">
          <AlertTriangle :size="14" aria-hidden="true" />
          <span>{{ t("workspace.gitGraph.resetHardDangerTitle") }}</span>
        </div>
        <p class="ws-git-reset-danger-text">
          {{
            uncommittedCount > 0
              ? t("workspace.gitGraph.resetHardDangerWithChanges", { count: uncommittedCount })
              : t("workspace.gitGraph.resetHardDangerClean")
          }}
        </p>
      </div>

      <div
        v-if="serverError"
        class="ws-git-reset-callout is-error"
        role="alert"
        data-testid="ws-gg-reset-server-error"
      >
        <div class="ws-git-reset-callout-title">
          <AlertCircle :size="14" aria-hidden="true" />
          <span>{{ serverError }}</span>
        </div>
        <details v-if="serverErrorStderr" class="ws-git-reset-details" open>
          <summary class="ws-git-reset-summary">
            {{ t("workspace.gitGraph.syncErrorDetails") }}
          </summary>
          <pre class="ws-git-reset-stderr">{{ serverErrorStderr }}</pre>
        </details>
        <p v-if="serverErrorRequestId" class="ws-git-reset-req-id">
          {{ t("workspace.gitGraph.syncRequestId", { id: serverErrorRequestId }) }}
        </p>
      </div>

      <footer class="ws-git-reset-footer">
        <button
          type="button"
          class="ws-git-reset-btn"
          :disabled="busy"
          data-testid="ws-gg-reset-cancel"
          @click="emit('close')"
        >
          {{ t("workspace.gitGraph.syncCancel") }}
        </button>
        <button
          type="button"
          class="ws-git-reset-btn"
          :class="mode === 'hard' ? 'is-destructive' : 'is-primary'"
          :disabled="busy"
          data-testid="ws-gg-reset-submit"
          @click="onSubmit"
        >
          <LoaderCircle v-if="busy" class="ws-git-reset-spin" :size="13" aria-hidden="true" />
          <span>
            {{
              mode === "hard"
                ? t("workspace.gitGraph.resetDialogConfirmHard")
                : t("workspace.gitGraph.resetDialogConfirm")
            }}
          </span>
        </button>
      </footer>
    </form>
  </AppDialog>
</template>

<script setup lang="ts">
  import { AlertCircle, AlertTriangle, LoaderCircle } from "@lucide/vue";
  import { computed, ref, watch } from "vue";

  import AppDialog from "@/components/AppDialog.vue";
  import type { WorkspaceBusyAgent, WorkspaceGitResetMode } from "@/services/workspaceFilesApi";
  import { useWorkspaceText } from "./workspaceI18n";

  const props = withDefaults(
    defineProps<{
      open: boolean;
      targetSha: string;
      targetShortSha: string;
      targetSubject?: string;
      currentBranch?: string | null;
      uncommittedCount?: number;
      busy?: boolean;
      busyAgents?: readonly WorkspaceBusyAgent[];
      serverError?: string;
      serverErrorStderr?: string;
      serverErrorRequestId?: string;
    }>(),
    {
      targetSubject: "",
      currentBranch: null,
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
    submit: [payload: { mode: WorkspaceGitResetMode }];
  }>();

  const t = useWorkspaceText();
  const mode = ref<WorkspaceGitResetMode>("mixed");

  const modeOptions = computed<
    Array<{ value: WorkspaceGitResetMode; title: string; description: string }>
  >(() => [
    {
      value: "soft",
      title: t("workspace.gitGraph.resetModeSoftTitle"),
      description: t("workspace.gitGraph.resetModeSoftDesc"),
    },
    {
      value: "mixed",
      title: t("workspace.gitGraph.resetModeMixedTitle"),
      description: t("workspace.gitGraph.resetModeMixedDesc"),
    },
    {
      value: "hard",
      title: t("workspace.gitGraph.resetModeHardTitle"),
      description: t("workspace.gitGraph.resetModeHardDesc"),
    },
  ]);

  watch(
    () => props.open,
    (open) => {
      if (open) {
        mode.value = "mixed";
      }
    },
  );

  function onSubmit(): void {
    if (props.busy) {
      return;
    }
    emit("submit", { mode: mode.value });
  }

  defineExpose({
    mode,
    onSubmit,
  });
</script>

<style scoped>
  :global(.ws-git-reset-dialog) {
    width: min(500px, calc(100vw - 32px));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
  }

  .ws-git-reset-form {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 0 20px 20px;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .ws-git-reset-meta-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .ws-git-reset-meta-row {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .ws-git-reset-meta-label {
    flex-shrink: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .ws-git-reset-code {
    flex-shrink: 0;
    padding: 2px 6px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--background));
    color: hsl(var(--foreground));
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
    font-size: var(--font-size-caption);
  }

  .ws-git-reset-subject {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
  }

  .ws-git-reset-fieldset {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin: 0;
    padding: 0;
    border: 0;
  }

  .ws-git-reset-legend {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    margin-bottom: 6px;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .ws-git-reset-required {
    color: hsl(var(--destructive));
  }

  .ws-git-reset-option {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 8px 10px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--background) / 0.5);
    cursor: pointer;
    transition:
      border-color 120ms ease,
      background-color 120ms ease;
  }

  .ws-git-reset-option:hover {
    background: hsl(var(--muted) / 0.5);
  }

  .ws-git-reset-option.is-selected {
    border-color: hsl(var(--primary) / 0.55);
    background: hsl(var(--primary) / 0.08);
  }

  .ws-git-reset-option.is-danger {
    border-color: hsl(var(--destructive) / 0.6);
    background: hsl(var(--destructive) / 0.08);
  }

  .ws-git-reset-radio {
    margin-top: 2px;
    accent-color: hsl(var(--primary-button));
  }

  .ws-git-reset-option.is-danger .ws-git-reset-radio {
    accent-color: hsl(var(--destructive));
  }

  .ws-git-reset-option-copy {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .ws-git-reset-option-title {
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .ws-git-reset-option.is-danger .ws-git-reset-option-title {
    color: hsl(var(--destructive));
  }

  .ws-git-reset-option-desc {
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: 1.45;
    font-weight: 400;
  }

  .ws-git-reset-callout {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px 12px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
  }

  .ws-git-reset-callout.is-warning {
    border-color: hsl(var(--warning) / 0.35);
    background: hsl(var(--warning) / 0.08);
    color: hsl(var(--warning));
  }

  .ws-git-reset-callout.is-error {
    border-color: hsl(var(--destructive) / 0.4);
    background: hsl(var(--destructive) / 0.08);
    color: hsl(var(--destructive));
  }

  .ws-git-reset-callout-title {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: var(--font-size-caption);
    font-weight: 600;
  }

  .ws-git-reset-danger-text {
    margin: 0;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: 1.5;
    font-weight: 400;
  }

  .ws-git-reset-list {
    margin: 0;
    padding-left: 18px;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: 1.5;
  }

  .ws-git-reset-details {
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--background) / 0.65);
    overflow: hidden;
  }

  .ws-git-reset-summary {
    padding: 5px 8px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    font-weight: 500;
    cursor: pointer;
    user-select: none;
  }

  .ws-git-reset-stderr {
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

  .ws-git-reset-req-id {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
    font-size: var(--font-size-micro);
  }

  .ws-git-reset-footer {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
    padding-top: 4px;
  }

  .ws-git-reset-btn {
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

  .ws-git-reset-btn:hover:not(:disabled) {
    background: hsl(var(--muted));
  }

  .ws-git-reset-btn.is-primary {
    border-color: hsl(var(--primary-button));
    background: hsl(var(--primary-button));
    color: hsl(var(--primary-foreground));
  }

  .ws-git-reset-btn.is-primary:hover:not(:disabled) {
    opacity: 0.92;
  }

  .ws-git-reset-btn.is-destructive {
    border-color: hsl(var(--destructive));
    background: hsl(var(--destructive));
    color: hsl(var(--destructive-foreground));
  }

  .ws-git-reset-btn.is-destructive:hover:not(:disabled) {
    opacity: 0.92;
  }

  .ws-git-reset-btn:disabled {
    opacity: 0.5;
  }

  .ws-git-reset-spin {
    animation: ws-git-reset-spin 800ms linear infinite;
  }

  @keyframes ws-git-reset-spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
