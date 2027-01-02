<template>
  <div
    v-if="steps.length > 0"
    class="message-steps-pill"
    :class="streaming ? 'is-streaming' : 'is-footer'"
    data-testid="message-steps-pill"
  >
    <div v-if="streaming" class="message-steps-header">
      <button
        type="button"
        class="message-steps-toggle"
        data-testid="direct-steps-toggle"
        :aria-expanded="expanded"
        :aria-label="t(expanded ? 'direct.stepsCollapse' : 'direct.stepsExpand')"
        @click.stop="expanded = !expanded"
      >
        <AppSpinner v-if="summaryStep.status === 'running'" class="message-steps-spinner" />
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
    </div>

    <div v-else class="message-footer-bar">
      <button
        type="button"
        class="message-steps-toggle is-compact"
        data-testid="direct-steps-toggle"
        :aria-expanded="expanded"
        :aria-label="t(expanded ? 'direct.stepsCollapse' : 'direct.stepsExpand')"
        @click.stop="expanded = !expanded"
      >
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
      <slot name="footer-end" />
    </div>

    <ul v-if="expanded" class="message-steps-list" data-testid="direct-steps-list" @click.stop>
      <li
        v-for="step in steps"
        :key="step.itemId"
        class="message-step-item"
        :data-status="step.status"
      >
        <div class="message-step-row">
          <AppIcon :name="stepIconName(step.kind)" class="message-step-icon" />
          <span
            v-if="stepLabel(step) !== t(`direct.stepKinds.${step.kind}`)"
            class="message-step-kind"
          >
            {{ t(`direct.stepKinds.${step.kind}`) }}
          </span>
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
        <div
          v-else-if="step.detail && step.kind === 'reasoning'"
          class="message-step-reasoning"
          data-step-kind="reasoning"
        >
          {{ step.detail }}
        </div>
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
    if (step.kind === "reasoning" && (!step.title || step.title === "思考")) {
      return t("direct.stepKinds.reasoning");
    }
    if (step.kind === "plan" && (!step.title || step.title === "执行计划")) {
      return t("direct.stepKinds.plan");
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
  .message-steps-pill.is-streaming {
    margin: 6px 0 8px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--muted) / 0.35);
    overflow: hidden;
  }
  .message-steps-pill.is-footer {
    display: flex;
    flex-direction: column;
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
    transition:
      color 120ms,
      background-color 120ms,
      border-color 120ms;
  }
  .message-steps-toggle.is-compact {
    flex: none;
    gap: 4px;
    padding: 2px 8px;
    border: 1px solid transparent;
    border-radius: 999px;
  }
  .message-steps-toggle:hover {
    color: hsl(var(--foreground));
  }
  .message-steps-toggle.is-compact:hover,
  .message-steps-toggle.is-compact[aria-expanded="true"] {
    border-color: hsl(var(--border));
    background: hsl(var(--muted) / 0.5);
    color: hsl(var(--foreground));
  }
  .message-steps-toggle:focus-visible,
  .message-steps-activity-link:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 2px;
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
    opacity: 0.82;
    white-space: nowrap;
  }
  .message-steps-activity-link {
    display: inline-flex;
    align-items: center;
    flex: none;
    padding: 2px 6px;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: hsl(var(--primary));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    cursor: pointer;
    white-space: nowrap;
    transition: background-color 120ms;
  }
  .message-steps-activity-link:hover {
    background: hsl(var(--primary) / 0.08);
    text-decoration: underline;
  }
  .message-steps-list {
    display: grid;
    gap: 6px;
    margin: 0;
    padding: 6px 10px 8px;
    list-style: none;
  }
  .message-steps-pill.is-streaming .message-steps-list {
    border-top: 1px solid hsl(var(--border));
  }
  .message-steps-pill.is-footer .message-steps-list {
    margin-top: 6px;
    padding: 8px 10px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--muted) / 0.32);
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
  .message-step-reasoning {
    margin: 2px 0 0;
    padding: 6px 10px;
    border-left: 2px solid hsl(var(--border));
    border-radius: 0 4px 4px 0;
    background: hsl(var(--background) / 0.5);
    color: hsl(var(--muted-foreground));
    font-family: inherit;
    font-size: var(--font-size-caption);
    line-height: 1.55;
    white-space: pre-wrap;
    word-break: break-word;
    max-height: 180px;
    overflow-y: auto;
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
  @media (prefers-reduced-motion: reduce) {
    .message-steps-toggle,
    .message-steps-activity-link {
      transition: none;
    }
  }
</style>
