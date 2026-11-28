<template>
  <SettingsCard :title="t('settings.agents')" :section-id="sectionId">
    <form class="agent-settings-form" novalidate @submit.prevent="submit">
      <div class="agent-settings-grid">
        <fieldset class="agent-fieldset" :disabled="formDisabled">
          <legend class="agent-legend">
            <AppIcon name="codex" class="agent-legend-icon" />
            {{ t("settings.codexSection") }}
          </legend>
          <div class="setup-field">
            <label for="settings-codex-path">
              {{ t("settings.agentPath") }} <span class="required-mark">*</span>
            </label>
            <AppInput
              id="settings-codex-path"
              v-model="codexPath"
              :maxlength="500"
              :disabled="formDisabled"
              :invalid="!!errors.codexPath"
              :clear-label="t('settings.clearAgentPath')"
              aria-describedby="settings-codex-path-error"
              autocomplete="off"
            />
            <p v-if="errors.codexPath" id="settings-codex-path-error" class="field-error">
              {{ translateMessage(errors.codexPath) }}
            </p>
          </div>
          <AppSelect
            id="settings-codex-permission"
            v-model="codexPermission"
            :label="t('settings.agentPermission')"
            :placeholder="t('settings.agentPermission')"
            :options="codexPermissionOptions"
            :disabled="formDisabled"
          />
        </fieldset>

        <fieldset class="agent-fieldset" :disabled="formDisabled">
          <legend class="agent-legend">
            <AppIcon name="antigravity" class="agent-legend-icon" />
            {{ t("settings.antigravitySection") }}
          </legend>
          <div class="setup-field">
            <label for="settings-antigravity-path">
              {{ t("settings.agentPath") }} <span class="required-mark">*</span>
            </label>
            <AppInput
              id="settings-antigravity-path"
              v-model="antigravityPath"
              :maxlength="500"
              :disabled="formDisabled"
              :invalid="!!errors.antigravityPath"
              :clear-label="t('settings.clearAgentPath')"
              aria-describedby="settings-antigravity-path-error"
              autocomplete="off"
            />
            <p
              v-if="errors.antigravityPath"
              id="settings-antigravity-path-error"
              class="field-error"
            >
              {{ translateMessage(errors.antigravityPath) }}
            </p>
          </div>
          <AppSelect
            id="settings-antigravity-permission"
            v-model="antigravityPermission"
            :label="t('settings.agentPermission')"
            :placeholder="t('settings.agentPermission')"
            :options="antigravityPermissionOptions"
            :disabled="formDisabled"
          />
        </fieldset>
      </div>

      <p v-if="saveError" class="field-error" role="alert">
        {{ translateMessage(saveError) }}
      </p>

      <div class="agent-settings-actions">
        <AppButton
          type="submit"
          :loading="preferences.saving"
          :loading-label="t('settings.saving')"
          :disabled="formDisabled || !dirty"
        >
          {{ t("settings.save") }}
        </AppButton>
      </div>
    </form>
  </SettingsCard>
</template>

<script setup lang="ts">
  import { computed, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppSelect from "@/components/AppSelect.vue";
  import type { AppSelectOption } from "@/components/AppSelect.vue";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import { translateMessage } from "@/i18n";
  import type { MessageDescriptor } from "@/i18n";
  import type { AntigravityPermission, CodexPermission } from "@/services/preferencesApi";
  import { usePreferencesStore } from "@/stores/preferences";
  import { useToastsStore } from "@/stores/toasts";

  defineProps<{ sectionId: string }>();

  const { t } = useI18n();
  const preferences = usePreferencesStore();
  const toasts = useToastsStore();

  const codexPath = ref(preferences.agents.codex.path);
  const codexPermission = ref<CodexPermission>(preferences.agents.codex.permission);
  const antigravityPath = ref(preferences.agents.antigravity.path);
  const antigravityPermission = ref<AntigravityPermission>(
    preferences.agents.antigravity.permission,
  );
  const errors = ref<Record<string, MessageDescriptor>>({});

  const loadFailed = computed(() => preferences.error?.key === "settings.loadFailed");
  const formDisabled = computed(
    () => preferences.loading || preferences.saving || loadFailed.value,
  );
  const saveError = computed(() => (loadFailed.value ? null : preferences.error));

  const dirty = computed(
    () =>
      codexPath.value.trim() !== preferences.agents.codex.path ||
      codexPermission.value !== preferences.agents.codex.permission ||
      antigravityPath.value.trim() !== preferences.agents.antigravity.path ||
      antigravityPermission.value !== preferences.agents.antigravity.permission,
  );

  const codexPermissionOptions = computed<AppSelectOption[]>(() => [
    { value: "full-access", label: t("settings.permissions.codex.fullAccess") },
    { value: "workspace-write", label: t("settings.permissions.codex.workspaceWrite") },
    { value: "read-only", label: t("settings.permissions.codex.readOnly") },
  ]);

  const antigravityPermissionOptions = computed<AppSelectOption[]>(() => [
    { value: "full-access", label: t("settings.permissions.antigravity.fullAccess") },
    { value: "sandbox-auto", label: t("settings.permissions.antigravity.sandboxAuto") },
    { value: "accept-edits", label: t("settings.permissions.antigravity.acceptEdits") },
    { value: "plan", label: t("settings.permissions.antigravity.plan") },
  ]);

  watch(
    () => preferences.agents,
    (next) => {
      codexPath.value = next.codex.path;
      codexPermission.value = next.codex.permission;
      antigravityPath.value = next.antigravity.path;
      antigravityPermission.value = next.antigravity.permission;
      errors.value = {};
    },
    { deep: true },
  );

  watch(codexPath, (value) => {
    if (value.trim()) {
      delete errors.value.codexPath;
    }
  });

  watch(antigravityPath, (value) => {
    if (value.trim()) {
      delete errors.value.antigravityPath;
    }
  });

  async function submit(): Promise<void> {
    if (formDisabled.value || !dirty.value) {
      return;
    }
    errors.value = {};
    const trimmedCodex = codexPath.value.trim();
    const trimmedAgy = antigravityPath.value.trim();
    if (!trimmedCodex) {
      errors.value.codexPath = { key: "settings.agentPathRequired" };
    }
    if (!trimmedAgy) {
      errors.value.antigravityPath = { key: "settings.agentPathRequired" };
    }
    if (Object.keys(errors.value).length) {
      return;
    }
    const saved = await preferences.saveAgents({
      codex: { path: trimmedCodex, permission: codexPermission.value },
      antigravity: { path: trimmedAgy, permission: antigravityPermission.value },
    });
    if (saved) {
      toasts.success({ key: "settings.agentsSaved" });
    }
  }
</script>

<style scoped>
  .agent-settings-form {
    display: grid;
    gap: 16px;
  }
  .agent-settings-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(280px, 1fr));
    gap: 16px;
  }
  .agent-fieldset {
    display: grid;
    gap: 12px;
    margin: 0;
    padding: 14px 16px 16px;
    border: 1px solid hsl(var(--border));
    border-radius: 6px;
    background: hsl(var(--card));
    min-width: 0;
  }
  .agent-fieldset legend {
    padding: 0 6px;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 600;
  }
  .agent-legend {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .agent-legend-icon {
    width: 1em;
    height: 1em;
    flex: none;
  }
  .agent-settings-actions {
    display: flex;
    justify-content: flex-start;
  }
</style>
