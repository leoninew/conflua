<template>
  <SettingsCard :title="t('externalEditor.title')" :section-id="props.sectionId">
    <div class="external-editor-settings">
      <div class="external-editor-group">
        <span :id="labelId" class="external-editor-label">
          {{ t("externalEditor.modeLabel") }}
        </span>
        <p class="external-editor-hint">{{ t("externalEditor.hint") }}</p>

        <RadioGroupRoot
          class="segmented-options external-editor-options"
          orientation="horizontal"
          :aria-labelledby="labelId"
          :aria-busy="preferences.loading || preferences.saving"
          :model-value="selectedEditor"
          :disabled="preferences.saving"
          @update:model-value="selectEditor"
        >
          <RadioGroupItem
            v-for="option in editorOptions"
            :key="option.value"
            class="segmented-option"
            :value="option.value"
          >
            <span>{{ t(option.labelKey) }}</span>
          </RadioGroupItem>
        </RadioGroupRoot>
      </div>

      <form
        v-if="selectedEditor === 'custom'"
        class="external-editor-command-row"
        @submit.prevent="saveCustomCommand"
      >
        <div class="setup-field">
          <label :for="commandInputId">{{ t("externalEditor.customCommandLabel") }}</label>
          <div class="external-editor-input-group">
            <AppInput
              :id="commandInputId"
              v-model="customCommand"
              data-field="externalEditorCommand"
              :placeholder="t('externalEditor.customCommandPlaceholder')"
              :invalid="Boolean(commandError)"
              :aria-describedby="commandError ? commandErrorId : undefined"
              @update:model-value="commandError = null"
            />
            <button
              v-if="canBrowse"
              type="button"
              class="secondary-button external-editor-btn"
              :disabled="preferences.saving"
              @click="browseCommand"
            >
              {{ t("externalEditor.browse") }}
            </button>
            <button
              type="submit"
              class="primary-button external-editor-btn"
              :disabled="preferences.saving"
            >
              {{ t("externalEditor.saveCommand") }}
            </button>
          </div>
          <p v-if="commandError" :id="commandErrorId" class="field-error" role="alert">
            {{ commandError }}
          </p>
        </div>
      </form>
    </div>
  </SettingsCard>
</template>

<script setup lang="ts">
  import { RadioGroupItem, RadioGroupRoot } from "reka-ui";
  import { computed, ref, useId, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppInput from "@/components/AppInput.vue";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import { translateMessage } from "@/i18n";
  import { pickDesktopFile } from "@/services/desktopPathPicker";
  import type { ExternalEditorPreference } from "@/services/preferencesApi";
  import { getDesktopShellBridge } from "@/services/shell/desktopBridge";
  import { usePreferencesStore } from "@/stores/preferences";
  import { useToastsStore } from "@/stores/toasts";

  const props = defineProps<{ sectionId: string }>();

  const { t } = useI18n();
  const preferences = usePreferencesStore();
  const toasts = useToastsStore();

  const labelId = useId();
  const commandInputId = useId();
  const commandErrorId = useId();

  const customCommand = ref(preferences.externalEditorCommand);
  const commandError = ref<string | null>(null);

  const editorOptions: ReadonlyArray<{ value: ExternalEditorPreference; labelKey: string }> = [
    { value: "auto", labelKey: "externalEditor.optionAuto" },
    { value: "vscode", labelKey: "externalEditor.optionVscode" },
    { value: "cursor", labelKey: "externalEditor.optionCursor" },
    { value: "windsurf", labelKey: "externalEditor.optionWindsurf" },
    { value: "custom", labelKey: "externalEditor.optionCustom" },
  ];

  const selectedEditor = computed<ExternalEditorPreference>(() => preferences.externalEditor);
  const canBrowse = computed(() => typeof getDesktopShellBridge()?.pick_file === "function");

  watch(
    () => preferences.externalEditorCommand,
    (value) => {
      customCommand.value = value;
    },
  );

  async function selectEditor(value: unknown): Promise<void> {
    const option = editorOptions.find((entry) => entry.value === value);
    if (!option || preferences.saving || option.value === preferences.externalEditor) {
      return;
    }
    commandError.value = null;
    const saved = await preferences.saveExternalEditor({ externalEditor: option.value });
    if (saved) {
      toasts.success({ key: "externalEditor.saved" });
    } else if (preferences.error) {
      toasts.error(preferences.error);
    }
  }

  function hasControlChars(text: string): boolean {
    for (let i = 0; i < text.length; i += 1) {
      if (text.charCodeAt(i) < 32) {
        return true;
      }
    }
    return false;
  }

  async function saveCustomCommand(): Promise<void> {
    const trimmed = customCommand.value.trim();
    if (!trimmed) {
      commandError.value = t("externalEditor.customCommandRequired");
      return;
    }
    if (hasControlChars(trimmed) || trimmed.length > 500) {
      commandError.value = t("externalEditor.customCommandInvalid");
      return;
    }
    commandError.value = null;
    const saved = await preferences.saveExternalEditor({
      externalEditor: "custom",
      externalEditorCommand: trimmed,
    });
    if (saved) {
      toasts.success({ key: "externalEditor.saved" });
    } else if (preferences.error) {
      commandError.value = translateMessage(preferences.error);
    }
  }

  async function browseCommand(): Promise<void> {
    try {
      const picked = await pickDesktopFile(customCommand.value.trim() || undefined, {
        local: true,
      });
      if (picked) {
        customCommand.value = picked;
        commandError.value = null;
      }
    } catch {
      commandError.value = t("externalEditor.customCommandInvalid");
    }
  }
</script>

<style scoped>
  .external-editor-settings {
    display: grid;
    gap: 14px;
  }

  .external-editor-group {
    display: grid;
    gap: 8px;
  }

  .external-editor-label {
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 500;
  }

  .external-editor-hint {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .external-editor-command-row {
    display: grid;
    gap: 8px;
  }

  .external-editor-input-group {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .external-editor-input-group :deep(.app-input) {
    flex: 1 1 auto;
  }

  .external-editor-btn {
    flex-shrink: 0;
    min-height: 38px;
  }
</style>
