<template>
  <SettingsCard :title="t('settings.autoReadTitle')" :section-id="sectionId">
    <div class="auto-read-setting">
      <AppCheckbox v-model="enabled" class="auto-read-checkbox">
        {{ t("settings.autoReadEnable") }}
      </AppCheckbox>
      <p class="auto-read-hint">{{ t("settings.autoReadHint") }}</p>
    </div>
  </SettingsCard>
</template>

<script setup lang="ts">
  import { computed } from "vue";
  import { useI18n } from "vue-i18n";

  import AppCheckbox from "@/components/AppCheckbox.vue";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import { useSpeechPlayback } from "@/services/speechPlayback";

  defineProps<{ sectionId: string }>();

  const { t } = useI18n();
  const speech = useSpeechPlayback();

  const enabled = computed<boolean>({
    get: () => speech.autoReadEnabled.value,
    set: (next) => {
      speech.setAutoReadEnabled(next);
    },
  });
</script>

<style scoped>
  .auto-read-setting {
    display: grid;
    gap: 8px;
  }
  .auto-read-checkbox {
    width: fit-content;
    max-width: 100%;
    padding: 4px 0;
  }
  .auto-read-hint {
    margin: 0;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    color: hsl(var(--muted-foreground));
  }
</style>
