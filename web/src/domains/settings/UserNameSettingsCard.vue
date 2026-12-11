<template>
  <SettingsCard :title="t('settings.userName')" :section-id="sectionId">
    <form class="setup-field user-name-form" novalidate @submit.prevent="saveName">
      <AppInput
        v-model="draft"
        :aria-label="t('settings.userName')"
        :aria-describedby="fieldError ? errorId : undefined"
        :placeholder="t('member.you')"
        :clear-label="t('settings.clearUserName')"
        :disabled="disabled"
        :invalid="Boolean(fieldError)"
        autocomplete="off"
        @paste="checkTransfer($event, $event.clipboardData)"
        @drop="checkTransfer($event, $event.dataTransfer)"
        @blur="flushName"
      />
      <p v-if="fieldError" :id="errorId" class="field-error" role="alert">
        {{ translateMessage(fieldError) }}
      </p>
      <p v-if="saveError" class="field-error" role="alert">{{ translateMessage(saveError) }}</p>
    </form>
  </SettingsCard>
</template>

<script setup lang="ts">
  import { computed, onBeforeUnmount, ref, useId, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppInput from "@/components/AppInput.vue";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import {
    normalizeUserName,
    userNameControlError,
    validateUserName,
  } from "@/domains/settings/userName";
  import { translateMessage, type MessageDescriptor } from "@/i18n";
  import { usePreferencesStore } from "@/stores/preferences";

  const props = withDefaults(defineProps<{ sectionId: string; local?: boolean }>(), {
    local: false,
  });
  const { t } = useI18n();
  const preferences = usePreferencesStore();
  const draft = ref(preferences.userName);
  const fieldError = ref<MessageDescriptor | null>(null);
  const saveError = ref<MessageDescriptor | null>(null);
  const saving = ref(false);
  const errorId = useId();
  const disabled = computed(
    () => preferences.loading || preferences.error?.key === "settings.loadFailed",
  );
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  let pending = false;

  watch(
    () => preferences.userName,
    (name, previous) => {
      if (!saving.value && !pending && draft.value === previous) {
        draft.value = name;
      }
    },
  );
  watch(draft, () => {
    fieldError.value = null;
    saveError.value = null;
    if (saving.value || normalizeUserName(draft.value) !== preferences.userName) {
      pending = true;
      clearTimeout(saveTimer);
      saveTimer = setTimeout(flushName, 700);
    }
  });
  watch(
    () => preferences.saving,
    (isSaving) => {
      if (!isSaving && pending && !saving.value) {
        flushName();
      }
    },
  );
  onBeforeUnmount(() => {
    if (pending) {
      flushName();
    }
    clearTimeout(saveTimer);
  });

  function flushName(): void {
    clearTimeout(saveTimer);
    void saveName();
  }

  function checkTransfer(event: Event, transfer: DataTransfer | null): void {
    const error = userNameControlError(transfer?.getData("text/plain") ?? "");
    if (error) {
      event.preventDefault();
      fieldError.value = error;
    }
  }

  async function saveName(): Promise<void> {
    if (disabled.value || preferences.saving || saving.value) {
      return;
    }
    pending = false;
    if (normalizeUserName(draft.value) === preferences.userName) {
      return;
    }
    saveError.value = null;
    fieldError.value = validateUserName(draft.value);
    if (fieldError.value) {
      return;
    }
    saving.value = true;
    const requested = draft.value;
    try {
      if (await preferences.saveUserName(requested, props.local ? { local: true } : undefined)) {
        if (draft.value === requested) {
          draft.value = preferences.userName;
        }
      } else {
        saveError.value = preferences.error;
      }
    } finally {
      saving.value = false;
      if (pending) {
        flushName();
      }
    }
  }
</script>

<style scoped>
  .user-name-form {
    max-width: 320px;
  }
</style>
