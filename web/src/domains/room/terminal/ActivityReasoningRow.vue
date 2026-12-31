<template>
  <div class="activity-reasoning-row" :class="{ 'is-running': item.status === 'running' }">
    <button
      type="button"
      class="activity-row-trigger activity-reasoning-trigger"
      :aria-expanded="expanded"
      @click="$emit('toggle')"
    >
      <span class="activity-row-icon" :class="{ 'is-spinning': item.status === 'running' }">
        <AppIcon :name="item.status === 'running' ? 'loader' : 'brain'" />
      </span>
      <span class="activity-reasoning-label">
        {{
          item.status === "running"
            ? t("terminal.activity.reasoningRunning")
            : expanded
              ? t("terminal.activity.reasoningCollapse")
              : t("terminal.activity.reasoningCompleted")
        }}
      </span>
      <span class="activity-row-chevron" :class="{ 'is-expanded': expanded }">
        <AppIcon name="chevron" />
      </span>
    </button>
    <div v-if="expanded && renderedHtml" class="activity-reasoning-body">
      <!-- eslint-disable-next-line vue/no-v-html -->
      <div class="activity-markdown markdown-surface is-reasoning" v-html="renderedHtml" />
    </div>
  </div>
</template>

<script setup lang="ts">
  import { computed } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import { renderActivityMarkdown } from "@/domains/room/terminal/activityMarkdown";
  import type { ActivityReasoningItem } from "@/services/memberTerminal";

  const props = defineProps<{
    item: ActivityReasoningItem;
    expanded: boolean;
  }>();

  defineEmits<{
    toggle: [];
  }>();

  const { t } = useI18n();

  const renderedHtml = computed(() =>
    props.expanded ? renderActivityMarkdown(props.item.text) : "",
  );
</script>
