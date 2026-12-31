<template>
  <section class="activity-turn-block" :data-status="turn.status">
    <header class="activity-turn-header">
      <span class="activity-turn-icon" aria-hidden="true">
        <AppIcon name="user" />
      </span>
      <div class="activity-turn-prompt-wrap">
        <button
          v-if="hasExpandablePrompt"
          type="button"
          class="activity-turn-prompt-button"
          :aria-expanded="promptExpanded"
          :title="
            promptExpanded
              ? t('terminal.activity.promptCollapse')
              : t('terminal.activity.promptExpand')
          "
          @click="promptExpanded = !promptExpanded"
        >
          <span class="activity-turn-prompt" :class="{ 'is-expanded': promptExpanded }">
            {{ promptExpanded ? turn.prompt : promptPreview }}
          </span>
        </button>
        <span v-else class="activity-turn-prompt">
          {{ promptPreview || t("terminal.activity.turnFallbackTitle") }}
        </span>
        <span v-if="turn.hasImages" class="status-badge activity-chip">
          {{ t("terminal.activity.turnImages") }}
        </span>
      </div>

      <div class="activity-turn-meta">
        <span v-if="durationLabel" class="activity-turn-duration">{{ durationLabel }}</span>
        <span
          class="status-badge activity-turn-status"
          :data-status="turn.status"
          :data-tone="turnStatusTone"
        >
          {{ t(`terminal.activity.turnStatus.${turn.status}`) }}
        </span>
      </div>
    </header>

    <div v-if="visibleItems.length > 0" class="activity-turn-items">
      <template v-for="item in visibleItems" :key="item.id">
        <ActivityReasoningRow
          v-if="item.kind === 'reasoning'"
          :item="item"
          :expanded="isItemExpanded(item)"
          @toggle="$emit('toggleItem', item)"
        />
        <ActivityStepRow
          v-else-if="item.kind === 'step'"
          :item="item"
          :expanded="isItemExpanded(item)"
          @toggle="$emit('toggleItem', item)"
        />
        <ActivityPlanCard
          v-else-if="item.kind === 'plan'"
          :item="item"
          :expanded="isItemExpanded(item)"
          @toggle="$emit('toggleItem', item)"
        />
        <ActivityAssistantBlock
          v-else-if="item.kind === 'assistant'"
          :item="item"
          :runtime="runtime"
        />
        <div v-else-if="item.kind === 'error'" class="activity-error-row" role="alert">
          <span class="activity-error-icon">
            <AppIcon name="alert-circle" />
          </span>
          <span class="activity-error-text">{{ item.message }}</span>
          <span v-if="item.willRetry" class="status-badge activity-chip">
            {{ t("terminal.activity.errorRetrying") }}
          </span>
        </div>
      </template>
    </div>

    <div v-if="showTurnErrorBanner" class="activity-error-row" role="alert">
      <span class="activity-error-icon">
        <AppIcon name="alert-circle" />
      </span>
      <span class="activity-error-text">{{ turn.error }}</span>
    </div>
  </section>
</template>

<script setup lang="ts">
  import { computed, ref } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import ActivityAssistantBlock from "@/domains/room/terminal/ActivityAssistantBlock.vue";
  import ActivityPlanCard from "@/domains/room/terminal/ActivityPlanCard.vue";
  import ActivityReasoningRow from "@/domains/room/terminal/ActivityReasoningRow.vue";
  import ActivityStepRow from "@/domains/room/terminal/ActivityStepRow.vue";
  import {
    filterTurnItems,
    type ActivityFilterMode,
    type ActivityItem,
    type ActivityTurn,
  } from "@/services/memberTerminal";
  import type { AgentRuntime } from "@/services/roomApi";

  const props = defineProps<{
    turn: ActivityTurn;
    runtime?: AgentRuntime;
    filterMode: ActivityFilterMode;
    isItemExpanded: (item: ActivityItem) => boolean;
  }>();

  defineEmits<{
    toggleItem: [item: ActivityItem];
  }>();

  const { t } = useI18n();
  const promptExpanded = ref(false);

  const visibleItems = computed(() => filterTurnItems(props.turn, props.filterMode));

  const turnStatusTone = computed(() => {
    switch (props.turn.status) {
      case "running":
        return "info";
      case "completed":
        return "success";
      case "failed":
        return "danger";
      case "cancelled":
        return "warning";
      default:
        return undefined;
    }
  });

  const promptPreview = computed(() => {
    const raw = props.turn.prompt?.trim();
    if (!raw) {
      return "";
    }
    const firstLine = raw.split(/\r?\n/, 1)[0]?.trim() ?? raw;
    return firstLine.length > 100 ? `${firstLine.slice(0, 100)}…` : firstLine;
  });

  const hasExpandablePrompt = computed(() => {
    const raw = props.turn.prompt?.trim();
    if (!raw) {
      return false;
    }
    return raw.includes("\n") || raw.length > 100;
  });

  const durationLabel = computed(() => {
    const ms = props.turn.durationMs;
    if (ms === undefined || !Number.isFinite(ms)) {
      return "";
    }
    if (ms < 1000) {
      return `${Math.round(ms)}ms`;
    }
    return `${(ms / 1000).toFixed(1)}s`;
  });

  const showTurnErrorBanner = computed(() => {
    if (!props.turn.error) {
      return false;
    }
    return !props.turn.items.some(
      (item) => item.kind === "error" && item.message === props.turn.error,
    );
  });
</script>
