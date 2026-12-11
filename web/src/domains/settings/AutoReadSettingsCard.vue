<template>
  <SettingsCard :title="t('settings.autoReadTitle')" :section-id="sectionId">
    <div class="auto-read-setting">
      <label :for="switchId" class="auto-read-toggle">
        <SwitchRoot
          :id="switchId"
          v-model="enabled"
          class="app-switch"
          :aria-label="t('settings.autoReadEnable')"
        >
          <SwitchThumb class="app-switch-thumb" />
        </SwitchRoot>
        <span class="auto-read-label">{{ t("settings.autoReadEnable") }}</span>
      </label>
      <p class="auto-read-hint">{{ t("settings.autoReadHint") }}</p>
    </div>
  </SettingsCard>
</template>

<script setup lang="ts">
  import { SwitchRoot, SwitchThumb } from "reka-ui";
  import { computed, useId } from "vue";
  import { useI18n } from "vue-i18n";

  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import { useSpeechPlayback } from "@/services/speechPlayback";

  defineProps<{ sectionId: string }>();

  const { t } = useI18n();
  const speech = useSpeechPlayback();
  const switchId = useId();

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
  .auto-read-toggle {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    width: fit-content;
    max-width: 100%;
    min-height: 32px;
    cursor: pointer;
    user-select: none;
  }
  .auto-read-label {
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
  }
  .auto-read-hint {
    margin: 0;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    color: hsl(var(--muted-foreground));
  }
</style>
