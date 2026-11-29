<template>
  <SettingsCard :title="sectionTitle" :section-id="sectionId">
    <div class="agent-settings-fields" :aria-busy="preferences.saving">
      <div class="setup-field">
        <label :for="pathInputId">
          {{ t("settings.agentPath") }} <span class="required-mark">*</span>
        </label>
        <AppInput
          :id="pathInputId"
          v-model="agentPath"
          :maxlength="500"
          :disabled="controlsDisabled"
          :invalid="!!pathError"
          :clear-label="t('settings.clearAgentPath')"
          :aria-describedby="pathError ? pathErrorId : undefined"
          autocomplete="off"
          @change="commitPath"
          @blur="commitPath"
          @keydown.enter.prevent="commitPath"
        />
        <p v-if="pathError" :id="pathErrorId" class="field-error">
          {{ translateMessage(pathError) }}
        </p>
      </div>

      <AppSelect
        :id="permissionInputId"
        :model-value="currentConfig.permission"
        :label="t('settings.agentPermission')"
        :placeholder="t('settings.agentPermission')"
        :options="permissionOptions"
        :disabled="controlsDisabled"
        @update:model-value="selectPermission"
      />

      <p v-if="saveError" class="field-error" role="alert">
        {{ translateMessage(saveError) }}
      </p>
    </div>
  </SettingsCard>
</template>

<script setup lang="ts">
  import { computed, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppInput from "@/components/AppInput.vue";
  import AppSelect from "@/components/AppSelect.vue";
  import type { AppSelectOption } from "@/components/AppSelect.vue";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import { translateMessage } from "@/i18n";
  import type { MessageDescriptor } from "@/i18n";
  import type { AgentPreferences } from "@/services/preferencesApi";
  import type { AgentRuntime } from "@/services/roomApi";
  import { RUNTIME_REGISTRY } from "@/services/runtimeRegistry";
  import { usePreferencesStore } from "@/stores/preferences";
  import { useToastsStore } from "@/stores/toasts";

  const props = defineProps<{ runtime: AgentRuntime; sectionId: string }>();

  const { t } = useI18n();
  const preferences = usePreferencesStore();
  const toasts = useToastsStore();

  const descriptor = computed(() => RUNTIME_REGISTRY[props.runtime]);
  const currentConfig = computed(() => preferences.agents[props.runtime]);
  const sectionTitle = computed(() => t(descriptor.value.settingsSectionKey));
  const pathInputId = computed(() => `settings-${props.runtime}-path`);
  const pathErrorId = computed(() => `settings-${props.runtime}-path-error`);
  const permissionInputId = computed(() => `settings-${props.runtime}-permission`);

  const agentPath = ref(currentConfig.value.path);
  const pathError = ref<MessageDescriptor | null>(null);
  const failedHere = ref(false);

  const loadFailed = computed(() => preferences.error?.key === "settings.loadFailed");
  const controlsDisabled = computed(
    () => preferences.loading || preferences.saving || loadFailed.value,
  );
  const saveError = computed(() =>
    failedHere.value && !loadFailed.value ? preferences.error : null,
  );

  const permissionOptions = computed<AppSelectOption[]>(() =>
    descriptor.value.permissions.map(({ value, labelKey }) => ({ value, label: t(labelKey) })),
  );

  watch(
    () => currentConfig.value.path,
    (nextPath) => {
      agentPath.value = nextPath;
      pathError.value = null;
    },
  );

  watch(agentPath, (value) => {
    if (value.trim()) {
      pathError.value = null;
    }
  });

  async function savePatch(patch: Partial<AgentPreferences[AgentRuntime]>): Promise<void> {
    failedHere.value = false;
    const saved = await preferences.saveAgents({ [props.runtime]: patch });
    if (saved) {
      toasts.success({ key: "settings.agentsSaved" });
    } else {
      failedHere.value = true;
    }
  }

  async function commitPath(): Promise<void> {
    if (controlsDisabled.value) {
      return;
    }
    const trimmed = agentPath.value.trim();
    if (!trimmed) {
      pathError.value = { key: "settings.agentPathRequired" };
      return;
    }
    pathError.value = null;
    if (trimmed === currentConfig.value.path) {
      agentPath.value = trimmed;
      return;
    }
    await savePatch({ path: trimmed });
  }

  async function selectPermission(value: string): Promise<void> {
    if (controlsDisabled.value || value === currentConfig.value.permission) {
      return;
    }
    const option = descriptor.value.permissions.find((entry) => entry.value === value);
    if (!option) {
      return;
    }
    await savePatch({ permission: option.value });
  }
</script>

<style scoped>
  .agent-settings-fields {
    display: grid;
    gap: 14px;
    max-width: 520px;
  }
</style>
