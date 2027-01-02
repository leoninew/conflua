<template>
  <aside
    class="ws-gg-conflict-banner"
    role="alert"
    aria-live="polite"
    data-testid="ws-gg-conflict-banner"
  >
    <div class="ws-gg-conflict-header">
      <div class="ws-gg-conflict-heading">
        <AlertTriangle class="ws-gg-conflict-icon" :size="15" aria-hidden="true" />
        <span class="ws-gg-conflict-title" data-testid="ws-gg-conflict-title">
          {{ bannerTitle }}
        </span>
        <span
          v-if="conflictedFiles.length > 0"
          class="ws-gg-conflict-count"
          data-testid="ws-gg-conflict-count"
        >
          {{
            t("workspace.gitGraph.conflictCount", {
              count: conflictedFiles.length,
            })
          }}
        </span>
      </div>

      <div class="ws-gg-conflict-actions">
        <button
          v-if="inProgressOp !== null"
          type="button"
          class="ws-gg-conflict-btn is-primary"
          :disabled="busy || conflictedFiles.length > 0"
          :title="
            conflictedFiles.length > 0
              ? t('workspace.gitGraph.conflictContinueDisabledHint')
              : t('workspace.gitGraph.conflictContinue')
          "
          data-testid="ws-gg-conflict-continue"
          @click="emit('continue')"
        >
          <Play :size="12" aria-hidden="true" />
          <span>{{ t("workspace.gitGraph.conflictContinue") }}</span>
        </button>

        <button
          v-if="inProgressOp !== null"
          type="button"
          class="ws-gg-conflict-btn is-destructive"
          :disabled="busy"
          data-testid="ws-gg-conflict-abort"
          @click="emit('abort')"
        >
          <RotateCcw :size="12" aria-hidden="true" />
          <span>{{ t("workspace.gitGraph.conflictAbort") }}</span>
        </button>

        <button
          v-if="showExternalIdeButton"
          type="button"
          class="ws-gg-conflict-btn"
          :disabled="busy"
          data-testid="ws-gg-conflict-open-external"
          @click="emit('open-external')"
        >
          <ExternalLink :size="12" aria-hidden="true" />
          <span>{{ externalIdeLabel || t("workspace.gitGraph.conflictOpenExternalIde") }}</span>
        </button>
      </div>
    </div>

    <p class="ws-gg-conflict-hint">
      {{
        inProgressOp !== null && conflictedFiles.length === 0
          ? t("workspace.gitGraph.conflictContinueReadyHint")
          : t("workspace.gitGraph.conflictBannerHint")
      }}
    </p>

    <ul
      v-if="conflictedFiles.length > 0"
      class="ws-gg-conflict-files"
      data-testid="ws-gg-conflict-files"
    >
      <li v-for="file in conflictedFiles" :key="file">
        <button
          type="button"
          class="ws-gg-conflict-file-btn"
          :title="t('workspace.gitGraph.conflictOpenFileDiff', { path: file })"
          data-testid="ws-gg-conflict-file"
          @click="emit('open-file', file)"
        >
          <FileDiff :size="12" aria-hidden="true" />
          <span class="ws-gg-conflict-file-path">{{ file }}</span>
        </button>
      </li>
    </ul>
  </aside>
</template>

<script setup lang="ts">
  import { AlertTriangle, ExternalLink, FileDiff, Play, RotateCcw } from "@lucide/vue";
  import { computed } from "vue";

  import type { WorkspaceGitInProgressOp } from "@/services/workspaceFilesApi";
  import { useWorkspaceText } from "./workspaceI18n";

  const props = withDefaults(
    defineProps<{
      inProgressOp: WorkspaceGitInProgressOp | null;
      conflictedFiles: readonly string[];
      showExternalIdeButton?: boolean;
      externalIdeLabel?: string;
      busy?: boolean;
    }>(),
    {
      showExternalIdeButton: false,
      externalIdeLabel: "",
      busy: false,
    },
  );

  const emit = defineEmits<{
    continue: [];
    abort: [];
    "open-external": [];
    "open-file": [path: string];
  }>();

  const t = useWorkspaceText();

  const bannerTitle = computed(() => {
    switch (props.inProgressOp) {
      case "merge":
        return t("workspace.gitGraph.conflictOpMerge");
      case "cherry-pick":
        return t("workspace.gitGraph.conflictOpCherryPick");
      case "rebase":
        return t("workspace.gitGraph.conflictOpRebase");
      case "revert":
        return t("workspace.gitGraph.conflictOpRevert");
      default:
        return t("workspace.gitGraph.conflictOpUnknown");
    }
  });
</script>

<style scoped>
  .ws-gg-conflict-banner {
    display: flex;
    flex-direction: column;
    gap: 6px;
    flex-shrink: 0;
    padding: 8px 12px;
    border-bottom: 1px solid hsl(var(--destructive) / 0.35);
    background: hsl(var(--destructive) / 0.08);
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .ws-gg-conflict-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }

  .ws-gg-conflict-heading {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .ws-gg-conflict-icon {
    flex-shrink: 0;
    color: hsl(var(--destructive));
  }

  .ws-gg-conflict-title {
    color: hsl(var(--destructive));
    font-size: var(--font-size-caption);
    font-weight: 600;
  }

  .ws-gg-conflict-count {
    display: inline-flex;
    align-items: center;
    height: 18px;
    padding: 0 6px;
    border: 1px solid hsl(var(--destructive) / 0.32);
    border-radius: var(--radius-xs);
    background: hsl(var(--destructive) / 0.12);
    color: hsl(var(--destructive));
    font-size: var(--font-size-micro);
    line-height: 1;
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }

  .ws-gg-conflict-actions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .ws-gg-conflict-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 24px;
    padding: 0 8px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: 1;
    font-weight: 500;
    white-space: nowrap;
  }

  .ws-gg-conflict-btn:hover:not(:disabled) {
    background: hsl(var(--muted));
  }

  .ws-gg-conflict-btn:focus-visible,
  .ws-gg-conflict-file-btn:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -1px;
  }

  .ws-gg-conflict-btn.is-primary {
    border-color: hsl(var(--primary-button));
    background: hsl(var(--primary-button));
    color: hsl(var(--primary-foreground));
  }

  .ws-gg-conflict-btn.is-primary:hover:not(:disabled) {
    opacity: 0.92;
  }

  .ws-gg-conflict-btn.is-destructive {
    border-color: hsl(var(--destructive) / 0.5);
    color: hsl(var(--destructive));
  }

  .ws-gg-conflict-btn.is-destructive:hover:not(:disabled) {
    background: hsl(var(--destructive) / 0.12);
  }

  .ws-gg-conflict-btn:disabled {
    opacity: 0.48;
  }

  .ws-gg-conflict-hint {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .ws-gg-conflict-files {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    max-height: 76px;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    list-style: none;
  }

  .ws-gg-conflict-file-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    max-width: 100%;
    height: 22px;
    padding: 0 7px;
    border: 1px solid hsl(var(--destructive) / 0.28);
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
    font-size: var(--font-size-micro);
    line-height: 1;
  }

  .ws-gg-conflict-file-btn:hover {
    border-color: hsl(var(--destructive) / 0.55);
    background: hsl(var(--muted));
  }

  .ws-gg-conflict-file-path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
