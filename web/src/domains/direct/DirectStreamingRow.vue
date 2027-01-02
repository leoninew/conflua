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

        <MessageStepsPill
          v-if="activeTurn.steps.length > 0"
          :expanded="stepsExpanded"
          :steps="activeTurn.steps"
          streaming
          @update:expanded="handleStepsExpandedUpdate"
        />

        <div v-if="showThinkingPlaceholder || renderedHtml" class="direct-streaming-content">
          <div
            v-if="showThinkingPlaceholder"
            class="direct-streaming-thinking"
            data-testid="direct-streaming-thinking"
            role="status"
          >
            <AppSpinner class="direct-streaming-thinking-spinner" />
            <span>{{ t("direct.thinking") }}</span>
          </div>
          <template v-else>
            <!-- eslint-disable-next-line vue/no-v-html -->
            <div class="message-content" v-html="renderedHtml" />
            <span class="direct-streaming-cursor" aria-hidden="true" />
          </template>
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
  import { runtimeDisplayName, runtimeIconName } from "@/domains/direct/directModelSelection";
  import { renderMessage } from "@/domains/room/messageMarkdown";
  import MessageStepsPill from "@/domains/room/MessageStepsPill.vue";
  import type { DirectActiveTurnSnapshot } from "@/services/directChatApi";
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
  }>();

  function shouldAutoExpandSteps(turn: DirectActiveTurnSnapshot | null | undefined): boolean {
    if (!turn) {
      return false;
    }
    return turn.steps.length > 0 && !turn.content.trim();
  }

  const { t } = useI18n();
  const userToggledSteps = ref(false);
  const stepsExpanded = ref(shouldAutoExpandSteps(props.activeTurn));

  watch(
    () => props.activeTurn?.turnId,
    () => {
      userToggledSteps.value = false;
      stepsExpanded.value = shouldAutoExpandSteps(props.activeTurn);
    },
  );

  watch(
    () => [props.activeTurn?.steps.length ?? 0, Boolean(props.activeTurn?.content.trim())] as const,
    ([stepCount, hasContent]) => {
      if (userToggledSteps.value) {
        return;
      }
      if (stepCount > 0 && !hasContent) {
        stepsExpanded.value = true;
      } else if (hasContent) {
        stepsExpanded.value = false;
      }
    },
  );

  function handleStepsExpandedUpdate(next: boolean): void {
    userToggledSteps.value = true;
    stepsExpanded.value = next;
  }

  const renderedHtml = computed(() => {
    const content = props.activeTurn?.content ?? "";
    if (!content.trim()) {
      return "";
    }
    return renderMessage(content, [], {
      copyCodeLabel: t("timeline.copyCode"),
      copyCodeAriaLabel: t("timeline.copyCode"),
      imageFailureText: t("timeline.imageFailed"),
    }).html;
  });

  const showThinkingPlaceholder = computed(
    () => Boolean(props.activeTurn) && props.activeTurn!.steps.length === 0 && !renderedHtml.value,
  );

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
  .direct-streaming-content {
    display: block;
    min-height: 20px;
  }
  .direct-streaming-thinking {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .direct-streaming-thinking-spinner {
    flex: none;
    width: 13px;
    height: 13px;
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
