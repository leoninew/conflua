<template>
  <SettingsCard :title="t('settings.language')" :section-id="sectionId">
    <RadioGroupRoot
      class="language-options"
      orientation="horizontal"
      :aria-label="t('settings.language')"
      :aria-busy="preferences.saving"
      :model-value="preferences.language"
      :disabled="preferences.loading || loadFailed"
      @update:model-value="selectLanguage"
    >
      <RadioGroupItem
        v-for="option in languageOptions"
        :key="option.value"
        class="language-option"
        :value="option.value"
      >
        {{ option.label }}
      </RadioGroupItem>
    </RadioGroupRoot>
  </SettingsCard>
</template>

<script setup lang="ts">
  import { RadioGroupItem, RadioGroupRoot } from "reka-ui";
  import { computed } from "vue";
  import { useI18n } from "vue-i18n";

  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import { usePreferencesStore } from "@/stores/preferences";
  import { useToastsStore } from "@/stores/toasts";

  defineProps<{ sectionId: string }>();
  const { t } = useI18n();
  const preferences = usePreferencesStore();
  const toasts = useToastsStore();
  const languageNames = { "zh-CN": "简体中文", en: "English" } as const;
  const languageOptions = computed(
    () =>
      [
        { value: "system", label: t("settings.system") },
        { value: "zh-CN", label: languageNames["zh-CN"] },
        { value: "en", label: languageNames.en },
      ] as const,
  );
  const loadFailed = computed(() => preferences.error?.key === "settings.loadFailed");

  async function selectLanguage(value: unknown): Promise<void> {
    const option = languageOptions.value.find(({ value: language }) => language === value);
    if (option && option.value !== preferences.language && (await preferences.save(option.value))) {
      toasts.success({ key: "settings.languageSaved" });
    }
  }
</script>

<style scoped>
  .language-options {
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
  .language-option {
    min-height: 32px;
    padding: 4px 12px;
    border-radius: 4px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
    white-space: nowrap;
  }
  .language-option:not(:disabled) {
    cursor: pointer;
  }
  .language-option:not(:disabled):hover {
    color: hsl(var(--foreground));
  }
  .language-option[data-state="checked"] {
    background: hsl(var(--primary) / 0.16);
    color: hsl(var(--primary));
    font-weight: 500;
  }
  .language-option:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -2px;
  }
  @media (max-width: 480px) {
    .language-options {
      display: flex;
      width: 100%;
    }
    .language-option {
      flex: 1 1 auto;
    }
  }
  @media (hover: none), (pointer: coarse) {
    .language-option {
      min-height: 38px;
    }
  }
</style>
