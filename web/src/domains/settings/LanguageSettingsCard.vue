<template>
  <SettingsCard :title="t('settings.language')" :section-id="sectionId">
    <RadioGroupRoot
      class="segmented-options"
      orientation="horizontal"
      :aria-label="t('settings.language')"
      :aria-busy="localOnly ? false : preferences.saving"
      :model-value="preferences.language"
      :disabled="localOnly ? false : preferences.loading || loadFailed"
      @update:model-value="selectLanguage"
    >
      <RadioGroupItem
        v-for="option in languageOptions"
        :key="option.value"
        class="segmented-option"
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
    if (
      option &&
      option.value !== preferences.language &&
      (await preferences.save(
        option.value,
        props.localOnly ? { localOnly: true } : props.local ? { local: true } : undefined,
      ))
    ) {
      toasts.success({ key: "settings.languageSaved" });
    }
  }
</script>
