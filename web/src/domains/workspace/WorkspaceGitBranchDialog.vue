<template>
  <AppDialog
    :open="open"
    :title="dialogTitle"
    :busy="busy"
    content-class="ws-git-branch-dialog"
    :initial-focus="initialFocusSelector"
    @close="emit('close')"
    @update:open="(value) => emit('update:open', value)"
  >
    <form class="ws-git-branch-form" data-testid="ws-gg-branch-dialog" @submit.prevent="onSubmit">
      <div class="ws-git-branch-meta">
        <span class="ws-git-branch-meta-label">
          {{ metaLabel }}
        </span>
        <code class="ws-git-branch-start-sha" :title="startPoint">{{ startPointLabel }}</code>
      </div>

      <div
        v-if="busyAgents.length > 0"
        class="ws-git-branch-callout is-warning"
        data-testid="ws-gg-branch-busy-agents"
      >
        <div class="ws-git-branch-callout-title">
          <AlertTriangle :size="14" aria-hidden="true" />
          <span>{{ t("workspace.gitGraph.busyAgentsTitle") }}</span>
        </div>
        <ul class="ws-git-branch-list">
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

      <label class="ws-git-branch-field">
        <span class="ws-git-branch-label">
          <span>{{ inputLabel }}</span>
          <span class="ws-git-branch-required" aria-hidden="true">*</span>
        </span>
        <input
          ref="inputRef"
          v-model="branchName"
          type="text"
          class="ws-git-branch-input"
          :class="{ 'is-invalid': Boolean(displayedError) }"
          :disabled="busy"
          :placeholder="t('workspace.gitGraph.createBranchNamePlaceholder')"
          :aria-invalid="Boolean(displayedError)"
          :aria-describedby="displayedError ? errorId : undefined"
          data-field="branchName"
          data-testid="ws-gg-branch-name-input"
          autocomplete="off"
          spellcheck="false"
        />
        <span
          v-if="displayedError"
          :id="errorId"
          class="ws-git-branch-error"
          role="alert"
          data-testid="ws-gg-branch-name-error"
        >
          {{ displayedError }}
        </span>
      </label>

      <label v-if="mode === 'create'" class="ws-git-branch-checkbox-row">
        <input
          v-model="checkoutAfterCreate"
          type="checkbox"
          class="ws-git-branch-checkbox"
          :disabled="busy"
          data-testid="ws-gg-branch-checkout-checkbox"
        />
        <span>{{ t("workspace.gitGraph.createBranchCheckout") }}</span>
      </label>

      <div
        v-if="serverError"
        class="ws-git-branch-callout is-error"
        role="alert"
        data-testid="ws-gg-branch-server-error"
      >
        <div class="ws-git-branch-callout-title">
          <AlertCircle :size="14" aria-hidden="true" />
          <span>{{ serverError }}</span>
        </div>
        <details v-if="serverErrorStderr" class="ws-git-branch-details" open>
          <summary class="ws-git-branch-summary">
            {{ t("workspace.gitGraph.syncErrorDetails") }}
          </summary>
          <pre class="ws-git-branch-stderr">{{ serverErrorStderr }}</pre>
        </details>
        <p v-if="serverErrorRequestId" class="ws-git-branch-req-id">
          {{ t("workspace.gitGraph.syncRequestId", { id: serverErrorRequestId }) }}
        </p>
      </div>

      <footer class="ws-git-branch-footer">
        <button
          type="button"
          class="ws-git-branch-btn"
          :disabled="busy"
          data-testid="ws-gg-branch-cancel"
          @click="emit('close')"
        >
          {{ t("workspace.gitGraph.syncCancel") }}
        </button>
        <button
          type="button"
          class="ws-git-branch-btn is-primary"
          :disabled="busy"
          data-testid="ws-gg-branch-submit"
          @click="onSubmit"
        >
          <LoaderCircle v-if="busy" class="ws-git-branch-spin" :size="13" aria-hidden="true" />
          <span>{{ submitLabel }}</span>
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
  import type { WorkspaceBusyAgent } from "@/services/workspaceFilesApi";
  import { useWorkspaceText } from "./workspaceI18n";

  export type WorkspaceGitBranchDialogMode = "create" | "rename" | "stash-branch";

  const props = withDefaults(
    defineProps<{
      open: boolean;
      mode?: WorkspaceGitBranchDialogMode;
      startPoint: string;
      startPointLabel: string;
      initialName?: string;
      busy?: boolean;
      busyAgents?: readonly WorkspaceBusyAgent[];
      serverError?: string;
      serverErrorStderr?: string;
      serverErrorRequestId?: string;
    }>(),
    {
      mode: "create",
      initialName: "",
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
    submit: [payload: { name: string; checkout: boolean }];
  }>();

  const t = useWorkspaceText();
  const initialFocusSelector = '[data-field="branchName"]';
  const errorId = "ws-gg-branch-name-error";
  const branchName = ref(props.initialName);
  const checkoutAfterCreate = ref(true);
  const touched = ref(false);
  const inputRef = ref<HTMLInputElement | null>(null);

  const dialogTitle = computed(() => {
    if (props.mode === "rename") {
      return t("workspace.gitGraph.renameBranchTitle");
    }
    if (props.mode === "stash-branch") {
      return t("workspace.gitGraph.stashBranchDialogTitle");
    }
    return t("workspace.gitGraph.createBranchTitle");
  });

  const metaLabel = computed(() => {
    if (props.mode === "rename") {
      return t("workspace.gitGraph.renameBranchCurrentLabel");
    }
    if (props.mode === "stash-branch") {
      return t("workspace.gitGraph.stashBranchSourceLabel");
    }
    return t("workspace.gitGraph.createBranchStartPoint");
  });

  const inputLabel = computed(() =>
    props.mode === "rename"
      ? t("workspace.gitGraph.renameBranchNewLabel")
      : t("workspace.gitGraph.createBranchNameLabel"),
  );

  const submitLabel = computed(() => {
    if (props.mode === "rename") {
      return t("workspace.gitGraph.renameBranchConfirm");
    }
    if (props.mode === "stash-branch") {
      return t("workspace.gitGraph.stashBranchConfirm");
    }
    return t("workspace.gitGraph.createBranchConfirm");
  });

  const validationError = computed(() => {
    const trimmed = branchName.value.trim();
    if (!trimmed) {
      return t("workspace.gitGraph.createBranchNameRequired");
    }
    if (trimmed === "HEAD" || trimmed.startsWith("refs/") || validateWorktreeBaseBranch(trimmed)) {
      return t("workspace.gitGraph.createBranchNameInvalid");
    }
    if (props.mode === "rename" && trimmed === props.initialName.trim()) {
      return t("workspace.gitGraph.renameBranchSameError");
    }
    return "";
  });

  const displayedError = computed(() => {
    if (!touched.value && !branchName.value.trim()) {
      return "";
    }
    if (
      props.mode === "rename" &&
      !touched.value &&
      branchName.value.trim() === props.initialName.trim()
    ) {
      return "";
    }
    return validationError.value;
  });

  watch(
    () => props.open,
    (open) => {
      if (open) {
        branchName.value = props.mode === "rename" ? props.initialName : "";
        checkoutAfterCreate.value = true;
        touched.value = false;
      }
    },
  );

  function onSubmit(): void {
    if (props.busy) {
      return;
    }
    touched.value = true;
    if (validationError.value) {
      inputRef.value?.focus();
      return;
    }
    emit("submit", {
      name: branchName.value.trim(),
      checkout: checkoutAfterCreate.value,
    });
  }

  defineExpose({
    branchName,
    checkoutAfterCreate,
    validationError,
    displayedError,
    onSubmit,
  });
</script>

<style scoped>
  :global(.ws-git-branch-dialog) {
    width: min(460px, calc(100vw - 32px));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
  }

  .ws-git-branch-form {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 0 20px 20px;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .ws-git-branch-meta {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .ws-git-branch-meta-label {
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .ws-git-branch-start-sha {
    padding: 2px 6px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--background));
    color: hsl(var(--foreground));
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
    font-size: var(--font-size-caption);
  }

  .ws-git-branch-field {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .ws-git-branch-label {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .ws-git-branch-required {
    color: hsl(var(--destructive));
  }

  .ws-git-branch-input {
    height: 32px;
    padding: 0 10px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--background));
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
  }

  .ws-git-branch-input:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -1px;
  }

  .ws-git-branch-input.is-invalid {
    border-color: hsl(var(--destructive));
  }

  .ws-git-branch-error {
    color: hsl(var(--destructive));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .ws-git-branch-checkbox-row {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    cursor: pointer;
    user-select: none;
  }

  .ws-git-branch-checkbox {
    width: 14px;
    height: 14px;
    accent-color: hsl(var(--primary-button));
  }

  .ws-git-branch-callout {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px 12px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
  }

  .ws-git-branch-callout.is-warning {
    border-color: hsl(var(--warning) / 0.35);
    background: hsl(var(--warning) / 0.08);
    color: hsl(var(--warning));
  }

  .ws-git-branch-callout.is-error {
    border-color: hsl(var(--destructive) / 0.35);
    background: hsl(var(--destructive) / 0.08);
    color: hsl(var(--destructive));
  }

  .ws-git-branch-callout-title {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .ws-git-branch-list {
    margin: 0;
    padding-left: 18px;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: 1.5;
  }

  .ws-git-branch-details {
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--background) / 0.65);
    overflow: hidden;
  }

  .ws-git-branch-summary {
    padding: 5px 8px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    font-weight: 500;
    cursor: pointer;
    user-select: none;
  }

  .ws-git-branch-stderr {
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

  .ws-git-branch-req-id {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
    font-size: var(--font-size-micro);
  }

  .ws-git-branch-footer {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
    padding-top: 4px;
  }

  .ws-git-branch-btn {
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

  .ws-git-branch-btn:hover:not(:disabled) {
    background: hsl(var(--muted));
  }

  .ws-git-branch-btn.is-primary {
    border-color: hsl(var(--primary-button));
    background: hsl(var(--primary-button));
    color: hsl(var(--primary-foreground));
  }

  .ws-git-branch-btn.is-primary:hover:not(:disabled) {
    opacity: 0.92;
  }

  .ws-git-branch-btn:disabled {
    opacity: 0.5;
  }

  .ws-git-branch-spin {
    animation: ws-git-branch-spin 800ms linear infinite;
  }

  @keyframes ws-git-branch-spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
