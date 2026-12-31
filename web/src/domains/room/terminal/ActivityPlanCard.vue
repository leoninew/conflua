<template>
  <div class="activity-plan-card">
    <button
      type="button"
      class="activity-row-trigger activity-plan-trigger"
      :aria-expanded="expanded"
      @click="$emit('toggle')"
    >
      <span class="activity-row-icon">
        <AppIcon name="list-checks" />
      </span>
      <span class="activity-plan-title">{{ t("terminal.activity.planTitle") }}</span>
      <span class="status-badge activity-chip activity-plan-progress">
        {{
          t("terminal.activity.planProgress", {
            completed: completedCount,
            total: item.entries.length,
          })
        }}
      </span>
      <span class="activity-row-chevron" :class="{ 'is-expanded': expanded }">
        <AppIcon name="chevron" />
      </span>
    </button>

    <ul v-if="expanded" class="activity-plan-entries">
      <li
        v-for="(entry, index) in item.entries"
        :key="`${index}-${entry.text}`"
        class="activity-plan-entry"
        :data-status="entry.status"
      >
        <span class="activity-plan-entry-icon">
          <AppIcon
            :name="
              entry.status === 'completed'
                ? 'check-circle'
                : entry.status === 'in_progress'
                  ? 'loader'
                  : 'circle'
            "
          />
        </span>
        <span class="activity-plan-entry-text">{{ entry.text }}</span>
      </li>
    </ul>
  </div>
</template>

<script setup lang="ts">
  import { computed } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import type { ActivityPlanItem } from "@/services/memberTerminal";

  const props = defineProps<{
    item: ActivityPlanItem;
    expanded: boolean;
  }>();

  defineEmits<{
    toggle: [];
  }>();

  const { t } = useI18n();

  const completedCount = computed(
    () => props.item.entries.filter((entry) => entry.status === "completed").length,
  );
</script>
