<template>
  <SettingsCard :title="t('settings.appearanceTitle')" :section-id="sectionId">
    <RadioGroupRoot
      class="segmented-options"
      orientation="horizontal"
      :aria-label="t('settings.appearanceTitle')"
      :aria-busy="localOnly ? false : preferences.saving"
      :model-value="preferences.theme"
      :disabled="localOnly ? false : preferences.loading || loadFailed"
      @update:model-value="selectTheme"
    >
      <RadioGroupItem
        v-for="option in themeOptions"
        :key="option.value"
        class="segmented-option"
        :value="option.value"
      >
        <AppIcon :name="option.icon" class="segmented-option-icon" />
        <span>{{ option.label }}</span>
      </RadioGroupItem>
    </RadioGroupRoot>
  </SettingsCard>
</template>

<script setup lang="ts">
  import { RadioGroupItem, RadioGroupRoot } from "reka-ui";
  import { computed } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import type { ThemePreference } from "@/services/preferencesApi";
  import { usePreferencesStore } from "@/stores/preferences";
  import { useToastsStore } from "@/stores/toasts";

  const props = withDefaults(
    defineProps<{ sectionId: string; localOnly?: boolean; local?: boolean }>(),
    {
      localOnly: false,
      local: false,
    },
  );
  const { t } = useI18n();
  const preferences = usePreferencesStore();
  const toasts = useToastsStore();
  const themeOptions = computed(
    () =>
      [
        { value: "system" as ThemePreference, label: t("settings.system"), icon: "monitor" },
        { value: "light" as ThemePreference, label: t("settings.light"), icon: "sun" },
        { value: "dark" as ThemePreference, label: t("settings.dark"), icon: "moon" },
      ] as const,
  );
  const loadFailed = computed(() => preferences.error?.key === "settings.loadFailed");

  async function selectTheme(value: unknown): Promise<void> {
    const option = themeOptions.value.find((entry) => entry.value === value);
    if (option && option.value !== preferences.theme) {
      if (
        await preferences.saveTheme(
          option.value,
          props.localOnly ? { localOnly: true } : props.local ? { local: true } : undefined,
        )
      ) {
        toasts.success({ key: "appMenu.themeSaved" });
      }
    }
  }
</script>
