<template>
  <div v-if="steps.length > 0" class="message-steps-pill" data-testid="message-steps-pill">
    <div class="message-steps-header">
      <button
        type="button"
        class="message-steps-toggle"
        data-testid="direct-steps-toggle"
        :aria-expanded="expanded"
        :aria-label="t(expanded ? 'direct.stepsCollapse' : 'direct.stepsExpand')"
        @click.stop="expanded = !expanded"
      >
        <AppSpinner
          v-if="streaming && summaryStep.status === 'running'"
          class="message-steps-spinner"
        />
        <AppIcon v-else :name="stepIconName(summaryStep.kind)" class="message-steps-toggle-icon" />
        <span class="message-steps-summary">{{ stepsHeaderLabel }}</span>
        <span class="message-steps-count">
          {{ t("direct.stepsSummary", { count: steps.length }) }}
        </span>
        <span v-if="formattedTotalDuration" class="message-steps-duration">
          · {{ formattedTotalDuration }}
        </span>
        <AppIcon :name="expanded ? 'chevron-down' : 'chevron'" class="message-steps-chevron" />
      </button>
      <button
        v-if="canOpenFullActivity"
        type="button"
        class="message-steps-activity-link"
        data-testid="message-steps-open-activity"
        @click.stop="emit('openActivity')"
      >
        {{ t("direct.openActivity") }}
      </button>
    </div>

    <ul v-if="expanded" class="message-steps-list" data-testid="direct-steps-list">
      <li
        v-for="step in steps"
        :key="step.itemId"
        class="message-step-item"
        :data-status="step.status"
      >
        <div class="message-step-row">
          <AppIcon :name="stepIconName(step.kind)" class="message-step-icon" />
          <span class="message-step-kind">{{ t(`direct.stepKinds.${step.kind}`) }}</span>
          <span class="message-step-title">{{ stepLabel(step) }}</span>
          <span
            v-if="step.durationMs !== undefined && step.durationMs !== null"
            class="message-step-duration"
          >
            {{ formatDuration(step.durationMs) }}
          </span>
          <span class="message-step-status" :data-tone="stepStatusTone(step.status)">
            <AppSpinner v-if="step.status === 'running'" />
            <AppIcon
              v-else-if="step.status === 'completed'"
              name="check-circle"
              class="message-step-status-icon"
            />
            <AppIcon v-else name="x-circle" class="message-step-status-icon" />
          </span>
        </div>
        <p v-if="step.error" class="message-step-error">{{ step.error }}</p>
        <pre v-else-if="step.detail" class="message-step-detail">{{ step.detail }}</pre>
        <ul v-if="step.planEntries?.length" class="message-step-plan">
          <li v-for="(entry, index) in step.planEntries" :key="index">
            <span :data-plan-status="entry.status">{{ entry.text }}</span>
          </li>
        </ul>
      </li>
    </ul>
  </div>
</template>

<script setup lang="ts">
  import { computed } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import AppSpinner from "@/components/AppSpinner.vue";
  import { stepIconName, stepStatusTone } from "@/domains/direct/directModelSelection";
  import type { DirectStepSummary } from "@/services/roomApi";
  import { renderConfluaMcpSummary } from "@/services/terminal/confluaMcpSummary";

  const props = withDefaults(
    defineProps<{
      steps: readonly DirectStepSummary[];
      streaming?: boolean;
      durationMs?: number | null;
      canOpenFullActivity?: boolean;
    }>(),
    {
      streaming: false,
      durationMs: null,
      canOpenFullActivity: false,
    },
  );

  const expanded = defineModel<boolean>("expanded", { default: false });

  const emit = defineEmits<{
    openActivity: [];
  }>();

  const { t } = useI18n();

  function stepLabel(step: DirectStepSummary): string {
    if (step.confluaSummary) {
      const rendered = renderConfluaMcpSummary(step.confluaSummary, (key, params) =>
        params ? t(key, params) : t(key),
      );
      if (rendered.summaryText) {
        return rendered.summaryText;
      }
    }
    return step.title || t(`direct.stepKinds.${step.kind}`);
  }

  function formatDuration(ms: number): string {
    if (ms < 1000) {
      return `${Math.round(ms)}ms`;
    }
    return `${(ms / 1000).toFixed(1)}s`;
  }

  const summaryStep = computed<DirectStepSummary>(() => {
    const running = [...props.steps].reverse().find((step) => step.status === "running");
    return running ?? props.steps[props.steps.length - 1]!;
  });

  const stepsHeaderLabel = computed(() => {
    const step = summaryStep.value;
    if (!step) {
      return "";
    }
    const label = stepLabel(step);
    return step.status === "running" ? t("direct.stepsRunning", { title: label }) : label;
  });

  const formattedTotalDuration = computed(() => {
    if (
      props.durationMs === undefined ||
      props.durationMs === null ||
      !Number.isFinite(props.durationMs) ||
      props.durationMs < 0
    ) {
      return "";
    }
    return formatDuration(props.durationMs);
  });
</script>

<style scoped>
  .message-steps-pill {
    margin: 6px 0 8px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--muted) / 0.35);
    overflow: hidden;
  }
  .message-steps-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 4px 8px;
  }
  .message-steps-toggle {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex: 1 1 auto;
    min-width: 0;
    padding: 2px 0;
    border: 0;
    background: transparent;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    text-align: left;
    cursor: pointer;
  }
  .message-steps-toggle:hover {
    color: hsl(var(--foreground));
  }
  .message-steps-spinner,
  .message-steps-toggle-icon,
  .message-steps-chevron {
    flex: none;
    width: 13px;
    height: 13px;
  }
  .message-steps-summary {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .message-steps-count,
  .message-steps-duration {
    flex: none;
    opacity: 0.78;
    white-space: nowrap;
  }
  .message-steps-activity-link {
    flex: none;
    border: 0;
    background: transparent;
    color: hsl(var(--primary));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    cursor: pointer;
    white-space: nowrap;
  }
  .message-steps-activity-link:hover {
    text-decoration: underline;
  }
  .message-steps-list {
    display: grid;
    gap: 6px;
    margin: 0;
    padding: 6px 10px 8px;
    border-top: 1px solid hsl(var(--border));
    list-style: none;
  }
  .message-step-item {
    display: grid;
    gap: 3px;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .message-step-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .message-step-icon,
  .message-step-status-icon {
    flex: none;
    width: 13px;
    height: 13px;
  }
  .message-step-kind {
    flex: none;
    color: hsl(var(--muted-foreground));
  }
  .message-step-title {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--foreground));
  }
  .message-step-duration {
    flex: none;
    color: hsl(var(--muted-foreground));
    white-space: nowrap;
  }
  .message-step-status[data-tone="success"] {
    color: hsl(var(--success));
  }
  .message-step-status[data-tone="danger"] {
    color: hsl(var(--destructive));
  }
  .message-step-detail {
    margin: 0;
    padding: 4px 6px;
    border-radius: 4px;
    background: hsl(var(--background) / 0.7);
    color: hsl(var(--muted-foreground));
    white-space: pre-wrap;
    word-break: break-word;
    max-height: 140px;
    overflow-y: auto;
  }
  .message-step-error {
    margin: 0;
    color: hsl(var(--destructive));
  }
  .message-step-plan {
    margin: 0;
    padding-left: 16px;
    color: hsl(var(--muted-foreground));
  }
</style>
