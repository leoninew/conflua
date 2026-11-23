<template>
  <SettingsCard :title="t('settings.language')" :section-id="sectionId">
    <form class="language-form" @submit.prevent="save">
      <SelectRoot v-model="draftLanguage" :disabled="unavailable">
        <div class="app-input language-select" :class="{ 'is-disabled': unavailable }">
          <SelectTrigger
            class="app-input-control language-trigger"
            :aria-label="t('settings.language')"
          >
            <SelectValue class="truncate" />
            <AppIcon name="chevron-down" class="size-4 shrink-0 text-muted-foreground" />
          </SelectTrigger>
        </div>
        <SelectPortal>
          <SelectContent
            class="room-switcher-menu language-menu"
            position="popper"
            align="start"
            :side-offset="4"
            :collision-padding="12"
            :aria-label="t('settings.language')"
          >
            <SelectViewport>
              <SelectItem
                v-for="option in languageOptions"
                :key="option.value"
                :value="option.value"
                class="room-menu-action justify-between"
              >
                <SelectItemText>{{ option.label }}</SelectItemText>
                <SelectItemIndicator><AppIcon name="check" /></SelectItemIndicator>
              </SelectItem>
            </SelectViewport>
          </SelectContent>
        </SelectPortal>
      </SelectRoot>
      <AppButton
        type="submit"
        :disabled="!canSave"
        :loading="saving"
        :loading-label="t('settings.saving')"
      >
        {{ t("settings.save") }}
      </AppButton>
    </form>
    <p v-if="!loadFailed" class="language-current">
      {{ t("settings.current", { language: languageNames[preferences.resolvedLanguage] }) }}
    </p>
  </SettingsCard>
</template>

<script setup lang="ts">
  import {
    SelectContent,
    SelectItem,
    SelectItemIndicator,
    SelectItemText,
    SelectPortal,
    SelectRoot,
    SelectTrigger,
    SelectValue,
    SelectViewport,
  } from "reka-ui";
  import { computed, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import { usePreferencesStore } from "@/stores/preferences";
  import { useToastsStore } from "@/stores/toasts";

  defineProps<{ sectionId: string }>();
  const { t } = useI18n();
  const preferences = usePreferencesStore();
  const toasts = useToastsStore();
  const languageNames = { "zh-CN": "简体中文", en: "English" } as const;
  const languageOptions = computed(() => [
    { value: "system", label: t("settings.system") },
    { value: "zh-CN", label: languageNames["zh-CN"] },
    { value: "en", label: languageNames.en },
  ]);
  const draftLanguage = ref(preferences.language);
  const saving = ref(false);
  const loadFailed = computed(() => preferences.error?.key === "settings.loadFailed");
  const unavailable = computed(() => preferences.loading || preferences.saving || loadFailed.value);
  const canSave = computed(
    () => !unavailable.value && draftLanguage.value !== preferences.language,
  );

  watch(
    () => preferences.language,
    (language, previous) => {
      if (draftLanguage.value === previous) {
        draftLanguage.value = language;
      }
    },
  );

  async function save(): Promise<void> {
    if (!canSave.value) {
      return;
    }
    saving.value = true;
    try {
      if (await preferences.save(draftLanguage.value)) {
        draftLanguage.value = preferences.language;
        toasts.success({ key: "settings.languageSaved" });
      }
    } finally {
      saving.value = false;
    }
  }
</script>

<style scoped>
  .language-form {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }
  .language-select {
    width: min(100%, 16rem);
  }
  .language-trigger {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding-inline-end: 12px;
    text-align: start;
    cursor: pointer;
  }
  .language-trigger:disabled {
    cursor: default;
  }
  .language-menu {
    width: var(--reka-select-trigger-width);
    max-height: var(--reka-select-content-available-height);
  }
  .language-current {
    margin: 8px 0 0;
    color: hsl(var(--muted-foreground));
  }
</style>
