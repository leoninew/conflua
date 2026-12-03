<template>
  <SettingsCard :title="t('settings.userName')" :section-id="sectionId">
    <form class="setup-field user-name-form" novalidate @submit.prevent="saveName">
      <div class="user-name-controls">
        <AppInput
          v-model="draft"
          :aria-label="t('settings.userName')"
          :aria-describedby="fieldError ? errorId : hintId"
          :placeholder="t('member.you')"
          :clear-label="t('settings.clearUserName')"
          :disabled="disabled"
          :invalid="Boolean(fieldError)"
          autocomplete="off"
          @paste="checkTransfer($event, $event.clipboardData)"
          @drop="checkTransfer($event, $event.dataTransfer)"
        />
        <AppButton
          type="submit"
          :disabled="disabled || draft === preferences.userName"
          :loading="saving"
          :loading-label="t('settings.saving')"
        >
          {{ t("settings.save") }}
        </AppButton>
      </div>
      <p v-if="fieldError" :id="errorId" class="field-error" role="alert">
        {{ translateMessage(fieldError) }}
      </p>
      <p :id="hintId" class="session-state">{{ t("settings.userNameHint") }}</p>
      <p v-if="saveError" class="field-error" role="alert">{{ translateMessage(saveError) }}</p>
    </form>
  </SettingsCard>
</template>

<script setup lang="ts">
  import { computed, ref, useId, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppInput from "@/components/AppInput.vue";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import { userNameControlError, validateUserName } from "@/domains/settings/userName";
  import { translateMessage, type MessageDescriptor } from "@/i18n";
  import { usePreferencesStore } from "@/stores/preferences";
  import { useToastsStore } from "@/stores/toasts";

  defineProps<{ sectionId: string }>();
  const { t } = useI18n();
  const preferences = usePreferencesStore();
  const toasts = useToastsStore();
  const draft = ref(preferences.userName);
  const fieldError = ref<MessageDescriptor | null>(null);
  const saveError = ref<MessageDescriptor | null>(null);
  const saving = ref(false);
  const errorId = useId();
  const hintId = useId();
  const disabled = computed(
    () =>
      preferences.loading || preferences.saving || preferences.error?.key === "settings.loadFailed",
  );

  watch(
    () => preferences.userName,
    (name, previous) => {
      if (draft.value === previous) {
        draft.value = name;
      }
    },
  );
  watch(draft, () => {
    fieldError.value = null;
    saveError.value = null;
  });

  function checkTransfer(event: Event, transfer: DataTransfer | null): void {
    const error = userNameControlError(transfer?.getData("text/plain") ?? "");
    if (error) {
      event.preventDefault();
      fieldError.value = error;
    }
  }

  async function saveName(): Promise<void> {
    if (disabled.value || draft.value === preferences.userName) {
      return;
    }
    saveError.value = null;
    fieldError.value = validateUserName(draft.value);
    if (fieldError.value) {
      return;
    }
    saving.value = true;
    try {
      if (await preferences.saveUserName(draft.value)) {
        draft.value = preferences.userName;
        toasts.success({ key: "settings.userNameSaved" });
      } else {
        saveError.value = preferences.error;
      }
    } finally {
      saving.value = false;
    }
  }
</script>

<style scoped>
  .user-name-form {
    max-width: 32rem;
  }
  .user-name-controls {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: start;
    gap: 8px;
  }
</style>
