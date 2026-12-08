<template>
  <SettingsCard :title="t('settings.appearanceTitle')" :section-id="sectionId">
    <RadioGroupRoot
      class="segmented-options"
      orientation="horizontal"
      :aria-label="t('settings.appearanceTitle')"
      :aria-busy="preferences.saving"
      :model-value="preferences.theme"
      :disabled="preferences.loading || loadFailed"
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

  defineProps<{ sectionId: string }>();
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
      if (await preferences.saveTheme(option.value)) {
        toasts.success({ key: "appMenu.themeSaved" });
      }
    }
  }
</script>

<style scoped>
  .segmented-options {
    display: inline-flex;
    flex-wrap: wrap;
    gap: 2px;
    width: fit-content;
    max-width: 100%;
    padding: 3px;
    border: 1px solid hsl(var(--border));
    border-radius: 6px;
    background: hsl(var(--muted));
    vertical-align: middle;
  }
  .segmented-option {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    min-height: 32px;
    padding: 4px 12px;
    border-radius: 4px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
    white-space: nowrap;
  }
  .segmented-option-icon {
    width: 14px;
    height: 14px;
    flex-shrink: 0;
  }
  .segmented-option:not(:disabled) {
    cursor: pointer;
  }
  .segmented-option:not(:disabled):hover {
    color: hsl(var(--foreground));
  }
  .segmented-option[data-state="checked"] {
    background: hsl(var(--primary) / 0.16);
    color: hsl(var(--primary));
    font-weight: 500;
  }
  .segmented-option:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -2px;
  }
  @media (max-width: 480px) {
    .segmented-options {
      display: flex;
      width: 100%;
    }
    .segmented-option {
      flex: 1 1 auto;
    }
  }
  @media (hover: none), (pointer: coarse) {
    .segmented-option {
      min-height: 38px;
    }
  }
</style>
