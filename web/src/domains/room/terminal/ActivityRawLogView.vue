<template>
  <div class="activity-raw-view">
    <div v-if="rawLogText" class="activity-raw-toolbar">
      <button
        type="button"
        class="activity-inline-copy"
        :aria-label="isCopied ? t('terminal.activity.copied') : t('terminal.activity.copyAll')"
        @click="copyAll"
      >
        <AppIcon :name="isCopied ? 'check' : 'copy'" />
        <span>{{ isCopied ? t("terminal.activity.copied") : t("terminal.activity.copyAll") }}</span>
      </button>
    </div>
    <pre v-if="rawLogText" class="activity-raw-pre">{{ rawLogText }}</pre>
    <p v-else class="activity-empty-hint">{{ t("terminal.activity.rawEmpty") }}</p>
  </div>
</template>

<script setup lang="ts">
  import { computed } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import { useTimedCopy } from "@/domains/settings/useSettingsCardHelpers";

  const props = defineProps<{
    rawLogText: string;
  }>();

  const { t } = useI18n();
  const { copiedValue, copy } = useTimedCopy();

  const isCopied = computed(() => Boolean(copiedValue.value));

  async function copyAll(): Promise<void> {
    if (!props.rawLogText) {
      return;
    }
    try {
      await copy(props.rawLogText);
    } catch {
      // Ignore clipboard write errors in restricted contexts.
    }
  }
</script>
