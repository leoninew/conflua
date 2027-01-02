<template>
  <div
    v-if="items.length > 0"
    class="inline-activity-panel"
    :class="{ 'is-streaming': streaming }"
    data-testid="inline-activity-panel"
    @click.stop
  >
    <div class="activity-turn-items" data-testid="direct-steps-list">
      <template v-for="item in items" :key="item.id">
        <ActivityReasoningRow
          v-if="item.kind === 'reasoning'"
          :item="item"
          :expanded="isItemExpanded(item)"
          @toggle="toggleItemExpanded(item)"
        />
        <ActivityStepRow
          v-else-if="item.kind === 'step'"
          :item="item"
          :expanded="isItemExpanded(item)"
          @toggle="toggleItemExpanded(item)"
        />
        <ActivityPlanCard
          v-else-if="item.kind === 'plan'"
          :item="item"
          :expanded="isItemExpanded(item)"
          @toggle="toggleItemExpanded(item)"
        />
      </template>
    </div>
  </div>
</template>

<script setup lang="ts">
  import { computed, ref, watch } from "vue";

  import "../member-activity.css";
  import ActivityPlanCard from "@/domains/room/terminal/ActivityPlanCard.vue";
  import ActivityReasoningRow from "@/domains/room/terminal/ActivityReasoningRow.vue";
  import ActivityStepRow from "@/domains/room/terminal/ActivityStepRow.vue";
  import {
    defaultInlineActivityItemExpanded,
    directStepsToActivityItems,
  } from "@/domains/room/terminal/directStepsToActivityItems";
  import type { ActivityItem } from "@/services/memberTerminal";
  import type { DirectStepSummary } from "@/services/roomApi";

  const props = withDefaults(
    defineProps<{
      steps: readonly DirectStepSummary[];
      turnId?: string | null;
      streaming?: boolean;
    }>(),
    {
      turnId: null,
      streaming: false,
    },
  );

  const items = computed(() => directStepsToActivityItems(props.steps, props.turnId));
  const expandedOverrides = ref<Map<string, boolean>>(new Map());

  watch(
    () => props.turnId,
    () => {
      expandedOverrides.value = new Map();
    },
  );

  function isItemExpanded(item: ActivityItem): boolean {
    const override = expandedOverrides.value.get(item.id);
    if (override !== undefined) {
      return override;
    }
    return defaultInlineActivityItemExpanded(item);
  }

  function toggleItemExpanded(item: ActivityItem): void {
    const next = new Map(expandedOverrides.value);
    next.set(item.id, !isItemExpanded(item));
    expandedOverrides.value = next;
  }

  defineExpose({
    isItemExpanded,
    toggleItemExpanded,
  });
</script>
