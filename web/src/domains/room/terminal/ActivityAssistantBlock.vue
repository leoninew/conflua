<template>
  <article class="activity-assistant-block" :class="{ 'is-streaming': item.status === 'running' }">
    <div class="activity-assistant-header">
      <span class="activity-assistant-label">
        <AppIcon :name="assistantIcon" />
        <span>{{ assistantLabel }}</span>
        <span v-if="item.status === 'running'" class="activity-pulse-dot" aria-hidden="true" />
      </span>
      <button
        v-if="item.text.trim().length > 0"
        type="button"
        class="activity-inline-copy"
        :aria-label="isCopied ? t('terminal.activity.copied') : t('terminal.activity.copy')"
        :title="isCopied ? t('terminal.activity.copied') : t('terminal.activity.copy')"
        @click="copyMarkdown"
      >
        <AppIcon :name="isCopied ? 'check' : 'copy'" />
        <span>{{ isCopied ? t("terminal.activity.copied") : t("terminal.activity.copy") }}</span>
      </button>
    </div>
    <!-- eslint-disable-next-line vue/no-v-html -->
    <div class="activity-markdown" v-html="renderedHtml" />
  </article>
</template>

<script setup lang="ts">
  import { computed } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import { renderActivityMarkdown } from "@/domains/room/terminal/activityMarkdown";
  import { useTimedCopy } from "@/domains/settings/useSettingsCardHelpers";
  import type { ActivityAssistantItem } from "@/services/memberTerminal";
  import type { AgentRuntime } from "@/services/roomApi";
  import { isAgentRuntime, RUNTIME_REGISTRY } from "@/services/runtimeRegistry";

  const props = defineProps<{
    item: ActivityAssistantItem;
    runtime?: AgentRuntime;
  }>();

  const { t } = useI18n();
  const { copiedValue, copy } = useTimedCopy();

  const assistantIcon = computed(() =>
    isAgentRuntime(props.runtime) ? RUNTIME_REGISTRY[props.runtime].icon : "bot",
  );
  const assistantLabel = computed(() =>
    isAgentRuntime(props.runtime)
      ? t(RUNTIME_REGISTRY[props.runtime].labelKey)
      : t("terminal.activity.assistantLabel"),
  );
  const renderedHtml = computed(() => renderActivityMarkdown(props.item.text));
  const isCopied = computed(() => Boolean(copiedValue.value));

  async function copyMarkdown(): Promise<void> {
    if (!props.item.text) {
      return;
    }
    try {
      await copy(props.item.text);
    } catch {
      // Ignore clipboard write errors in restricted contexts.
    }
  }
</script>
