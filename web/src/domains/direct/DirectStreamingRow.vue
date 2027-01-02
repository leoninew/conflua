<template>
  <article
    v-if="activeTurn"
    class="message direct-streaming-row"
    :class="{ 'is-compact': compact }"
    data-testid="direct-streaming-row"
    :aria-label="t('direct.streaming')"
  >
    <div class="message-body">
      <div class="message-main">
        <div class="message-heading direct-streaming-heading">
          <div class="message-heading-main direct-streaming-author">
            <AppIcon
              :name="runtimeIconName(activeTurn.runtime)"
              class="direct-streaming-runtime-icon"
            />
            <span class="direct-streaming-runtime-name">
              {{ runtimeDisplayName(activeTurn.runtime, t) }}
            </span>
            <span v-if="activeTurn.model" class="direct-streaming-model" :title="activeTurn.model">
              · {{ activeTurn.model }}
            </span>
          </div>
          <div class="message-heading-meta direct-streaming-meta">
            <span class="sr-only" role="status">
              {{ t(interrupting ? "direct.stopping" : "direct.streaming") }}
            </span>
            <AppButton
              type="button"
              variant="secondary"
              class="direct-stop-button"
              data-testid="direct-stop-button"
              :disabled="interrupting"
              :title="
                interrupting
                  ? t('direct.stopping')
                  : `${t('direct.streaming')} · ${t('direct.stop')}`
              "
              :aria-label="
                interrupting
                  ? t('direct.stopping')
                  : `${t('direct.streaming')} · ${t('direct.stop')}`
              "
              @click="emit('interrupt')"
            >
              <template #icon>
                <span class="direct-stop-indicator" aria-hidden="true">
                  <AppSpinner
                    class="direct-stop-spinner"
                    :class="{ 'is-idle-only': !interrupting }"
                  />
                  <AppIcon v-if="!interrupting" name="stop" class="direct-stop-glyph" />
                </span>
              </template>
              <span class="direct-stop-label">
                {{ t(interrupting ? "direct.stopping" : "direct.stop") }}
              </span>
            </AppButton>
          </div>
        </div>

        <div v-if="activeTurn.steps.length > 0" class="direct-steps-box">
          <div class="direct-steps-header">
            <button
              type="button"
              class="direct-steps-toggle"
              data-testid="direct-steps-toggle"
              :aria-expanded="stepsExpanded"
              :aria-label="t(stepsExpanded ? 'direct.stepsCollapse' : 'direct.stepsExpand')"
              @click="stepsExpanded = !stepsExpanded"
            >
              <AppIcon :name="stepIconName(summaryStep.kind)" class="direct-steps-toggle-icon" />
              <span class="direct-steps-summary">{{ stepsHeaderLabel }}</span>
              <span class="direct-steps-count">
                {{ t("direct.stepsSummary", { count: activeTurn.steps.length }) }}
              </span>
              <AppIcon
                :name="stepsExpanded ? 'chevron-down' : 'chevron'"
                class="direct-steps-chevron"
              />
            </button>
            <button
              v-if="activeTurn.sessionId"
              type="button"
              class="direct-steps-activity-link"
              data-testid="direct-open-activity"
              @click="emit('openActivity', activeTurn.sessionId)"
            >
              {{ t("direct.openActivity") }}
            </button>
          </div>

          <ul v-if="stepsExpanded" class="direct-steps-list" data-testid="direct-steps-list">
            <li
              v-for="step in activeTurn.steps"
              :key="step.itemId"
              class="direct-step-item"
              :data-status="step.status"
            >
              <div class="direct-step-row">
                <AppIcon :name="stepIconName(step.kind)" class="direct-step-icon" />
                <span class="direct-step-kind">{{ t(`direct.stepKinds.${step.kind}`) }}</span>
                <span class="direct-step-title">{{ stepLabel(step) }}</span>
                <span
                  v-if="step.durationMs !== undefined && step.durationMs !== null"
                  class="direct-step-duration"
                >
                  {{ formatDuration(step.durationMs) }}
                </span>
                <span class="direct-step-status" :data-tone="stepStatusTone(step.status)">
                  <AppSpinner v-if="step.status === 'running'" />
                  <AppIcon
                    v-else-if="step.status === 'completed'"
                    name="check-circle"
                    class="direct-step-status-icon"
                  />
                  <AppIcon v-else name="x-circle" class="direct-step-status-icon" />
                </span>
              </div>
              <p v-if="step.error" class="direct-step-error">{{ step.error }}</p>
              <pre v-else-if="step.detail" class="direct-step-detail">{{ step.detail }}</pre>
              <ul v-if="step.planEntries?.length" class="direct-step-plan">
                <li v-for="(entry, index) in step.planEntries" :key="index">
                  <span :data-plan-status="entry.status">{{ entry.text }}</span>
                </li>
              </ul>
            </li>
          </ul>
        </div>

        <div class="direct-streaming-content">
          <!-- eslint-disable-next-line vue/no-v-html -->
          <div v-if="renderedHtml" class="message-content" v-html="renderedHtml" />
          <span class="direct-streaming-cursor" aria-hidden="true" />
        </div>
      </div>
    </div>
  </article>

  <div
    v-else-if="showOutcomeBanner && lastOutcome"
    class="direct-outcome-banner"
    :class="`is-${lastOutcome.status}`"
    data-testid="direct-outcome-banner"
    role="status"
  >
    <AppIcon
      :name="lastOutcome.status === 'failed' ? 'alert-circle' : 'stop'"
      class="direct-outcome-icon"
    />
    <div class="direct-outcome-body">
      <span class="direct-outcome-title">
        {{ t(lastOutcome.status === "failed" ? "direct.turnFailed" : "direct.turnCancelled") }}
      </span>
      <span v-if="lastOutcome.error" class="direct-outcome-detail">{{ lastOutcome.error }}</span>
    </div>
    <div class="direct-outcome-actions">
      <AppButton
        v-if="canRetry && lastOutcome.status === 'failed'"
        type="button"
        variant="secondary"
        data-testid="direct-retry-button"
        @click="emit('retry')"
      >
        {{ t("direct.retry") }}
      </AppButton>
      <button
        type="button"
        class="icon-button"
        :aria-label="t('direct.dismiss')"
        @click="emit('dismissOutcome')"
      >
        <AppIcon name="close" />
      </button>
    </div>
  </div>
</template>

<script setup lang="ts">
  import { computed, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppSpinner from "@/components/AppSpinner.vue";
  import {
    runtimeDisplayName,
    runtimeIconName,
    stepIconName,
    stepStatusTone,
  } from "@/domains/direct/directModelSelection";
  import { renderMessage } from "@/domains/room/messageMarkdown";
  import type { DirectActiveTurnSnapshot, DirectStepSummary } from "@/services/directChatApi";
  import { renderConfluaMcpSummary } from "@/services/terminal/confluaMcpSummary";
  import type { DirectTurnOutcome } from "@/stores/directChat";

  const props = defineProps<{
    activeTurn?: DirectActiveTurnSnapshot | null;
    lastOutcome?: DirectTurnOutcome | null;
    canRetry?: boolean;
    interrupting?: boolean;
    compact?: boolean;
  }>();

  const emit = defineEmits<{
    interrupt: [];
    retry: [];
    dismissOutcome: [];
    openActivity: [sessionId: string];
  }>();

  const { t } = useI18n();
  const stepsExpanded = ref(false);

  watch(
    () => props.activeTurn?.turnId,
    () => {
      stepsExpanded.value = false;
    },
  );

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
      return `${ms}ms`;
    }
    return `${(ms / 1000).toFixed(1)}s`;
  }

  const summaryStep = computed<DirectStepSummary>(() => {
    const steps = props.activeTurn?.steps ?? [];
    const running = [...steps].reverse().find((step) => step.status === "running");
    return running ?? steps[steps.length - 1]!;
  });

  const stepsHeaderLabel = computed(() => {
    const step = summaryStep.value;
    if (!step) {
      return "";
    }
    const label = stepLabel(step);
    return step.status === "running" ? t("direct.stepsRunning", { title: label }) : label;
  });

  const renderedHtml = computed(() => {
    const content = props.activeTurn?.content ?? "";
    if (!content) {
      return "";
    }
    return renderMessage(content, [], {
      copyCodeLabel: t("timeline.copyCode"),
      copyCodeAriaLabel: t("timeline.copyCode"),
      imageFailureText: t("timeline.imageFailed"),
    }).html;
  });

  const showOutcomeBanner = computed(() => {
    const outcome = props.lastOutcome;
    if (!outcome || outcome.messageId) {
      return false;
    }
    return outcome.status === "failed" || outcome.status === "cancelled";
  });

  defineExpose({
    stepsExpanded,
  });
</script>

<style scoped>
  .direct-streaming-row {
    border-left: 2px solid hsl(var(--primary) / 0.45);
  }
  .direct-streaming-heading {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: nowrap;
    min-width: 0;
  }
  .direct-streaming-author {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex: 1 1 auto;
    min-width: 0;
  }
  .direct-streaming-runtime-icon {
    flex: none;
    width: 15px;
    height: 15px;
    color: hsl(var(--primary));
  }
  .direct-streaming-runtime-name {
    flex: none;
    font-weight: 600;
    color: hsl(var(--foreground));
    white-space: nowrap;
  }
  .direct-streaming-model {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .direct-streaming-meta {
    display: inline-flex;
    align-items: center;
    flex: none;
  }
  .direct-stop-button {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex: none;
    min-height: 26px;
    padding: 2px 10px;
    border-radius: 999px;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    white-space: nowrap;
    transition:
      border-color 140ms ease,
      background-color 140ms ease,
      color 140ms ease;
  }
  .direct-stop-indicator {
    position: relative;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 14px;
    height: 14px;
  }
  .direct-stop-spinner,
  .direct-stop-glyph {
    position: absolute;
    inset: 0;
    width: 14px;
    height: 14px;
  }
  .direct-stop-spinner {
    transition: opacity 140ms ease;
  }
  .direct-stop-glyph {
    opacity: 0;
    transform: scale(0.8);
    transition:
      opacity 140ms ease,
      transform 140ms ease;
  }
  .direct-stop-button:not(:disabled):hover,
  .direct-stop-button:not(:disabled):focus-visible {
    border-color: hsl(var(--destructive) / 0.45);
    background: hsl(var(--destructive) / 0.08);
    color: hsl(var(--destructive));
  }
  .direct-stop-button:not(:disabled):hover .direct-stop-spinner.is-idle-only,
  .direct-stop-button:not(:disabled):focus-visible .direct-stop-spinner.is-idle-only {
    opacity: 0;
  }
  .direct-stop-button:not(:disabled):hover .direct-stop-glyph,
  .direct-stop-button:not(:disabled):focus-visible .direct-stop-glyph {
    opacity: 1;
    transform: scale(1);
  }
  .direct-stop-label {
    white-space: nowrap;
  }
  .direct-steps-box {
    margin: 6px 0 8px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--muted) / 0.35);
    overflow: hidden;
  }
  .direct-steps-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 4px 8px;
  }
  .direct-steps-toggle {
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
  .direct-steps-toggle:hover {
    color: hsl(var(--foreground));
  }
  .direct-steps-toggle-icon,
  .direct-steps-chevron {
    flex: none;
    width: 13px;
    height: 13px;
  }
  .direct-steps-summary {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .direct-steps-count {
    flex: none;
    opacity: 0.75;
  }
  .direct-steps-activity-link {
    flex: none;
    border: 0;
    background: transparent;
    color: hsl(var(--primary));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    cursor: pointer;
  }
  .direct-steps-list {
    display: grid;
    gap: 6px;
    margin: 0;
    padding: 6px 10px 8px;
    border-top: 1px solid hsl(var(--border));
    list-style: none;
  }
  .direct-step-item {
    display: grid;
    gap: 3px;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .direct-step-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .direct-step-icon,
  .direct-step-status-icon {
    flex: none;
    width: 13px;
    height: 13px;
  }
  .direct-step-kind {
    flex: none;
    color: hsl(var(--muted-foreground));
  }
  .direct-step-title {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--foreground));
  }
  .direct-step-duration {
    flex: none;
    color: hsl(var(--muted-foreground));
  }
  .direct-step-status[data-tone="success"] {
    color: hsl(var(--success));
  }
  .direct-step-status[data-tone="danger"] {
    color: hsl(var(--destructive));
  }
  .direct-step-detail {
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
  .direct-step-error {
    margin: 0;
    color: hsl(var(--destructive));
  }
  .direct-step-plan {
    margin: 0;
    padding-left: 16px;
    color: hsl(var(--muted-foreground));
  }
  .direct-streaming-content {
    display: block;
    min-height: 20px;
  }
  .direct-streaming-cursor {
    display: inline-block;
    width: 6px;
    height: 14px;
    margin-left: 2px;
    vertical-align: text-bottom;
    background: hsl(var(--primary));
    animation: direct-cursor-blink 1s steps(2, start) infinite;
  }
  @keyframes direct-cursor-blink {
    to {
      opacity: 0;
    }
  }
  .direct-outcome-banner {
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 8px 16px;
    padding: 8px 12px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--muted) / 0.4);
  }
  .direct-outcome-banner.is-failed {
    border-color: hsl(var(--destructive) / 0.45);
    background: hsl(var(--destructive) / 0.08);
  }
  .direct-outcome-icon {
    flex: none;
    width: 16px;
    height: 16px;
    color: hsl(var(--muted-foreground));
  }
  .direct-outcome-banner.is-failed .direct-outcome-icon {
    color: hsl(var(--destructive));
  }
  .direct-outcome-body {
    display: grid;
    gap: 2px;
    flex: 1 1 auto;
    min-width: 0;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .direct-outcome-title {
    font-weight: 500;
    color: hsl(var(--foreground));
  }
  .direct-outcome-detail {
    color: hsl(var(--muted-foreground));
    word-break: break-word;
  }
  .direct-outcome-actions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex: none;
  }
  @media (prefers-reduced-motion: reduce) {
    .direct-streaming-cursor {
      animation: none;
    }
    .direct-stop-button,
    .direct-stop-spinner,
    .direct-stop-glyph {
      transition: none;
    }
  }
</style>
