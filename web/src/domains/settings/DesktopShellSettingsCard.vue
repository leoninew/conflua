<template>
  <SettingsCard :title="t('desktopShell.title')" :section-id="props.sectionId">
    <div class="desktop-shell-settings">
      <div class="desktop-shell-group">
        <span :id="labelId" class="desktop-shell-label">
          {{ t("desktopShell.closeBehaviorLabel") }}
        </span>
        <p class="desktop-shell-hint">{{ t("desktopShell.closeBehaviorHint") }}</p>

        <RadioGroupRoot
          class="segmented-options desktop-shell-options"
          orientation="horizontal"
          :aria-labelledby="labelId"
          :aria-busy="loading || saving"
          :model-value="currentBehavior"
          :disabled="loading || saving || state === null"
          @update:model-value="selectCloseBehavior"
        >
          <RadioGroupItem
            v-for="option in behaviorOptions"
            :key="option.value"
            class="segmented-option"
            :value="option.value"
            :disabled="option.value === 'minimize_to_tray' && trayUnavailable"
          >
            <span>{{ t(option.labelKey) }}</span>
          </RadioGroupItem>
        </RadioGroupRoot>

        <p
          v-if="trayUnavailable"
          class="desktop-shell-hint desktop-shell-notice"
          data-notice="tray-unavailable"
          role="status"
        >
          {{ t("desktopShell.trayUnavailableHint") }}
        </p>
        <p v-if="error" class="field-error desktop-shell-error" role="alert">
          {{ translateMessage(error) }}
        </p>
      </div>
    </div>
  </SettingsCard>
</template>

<script setup lang="ts">
  import { RadioGroupItem, RadioGroupRoot } from "reka-ui";
  import { computed, onMounted, ref, useId } from "vue";
  import { useI18n } from "vue-i18n";

  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import { type MessageDescriptor, translateMessage } from "@/i18n";
  import { describeApiError } from "@/services/api";
  import {
    type DesktopCloseBehavior,
    type DesktopShellState,
    fetchDesktopShellState,
    saveDesktopCloseBehavior,
  } from "@/services/desktopShellUx";
  import { useToastsStore } from "@/stores/toasts";

  const props = defineProps<{ sectionId: string }>();

  const { t } = useI18n();
  const toasts = useToastsStore();
  const labelId = useId();

  const state = ref<DesktopShellState | null>(null);
  const loading = ref(false);
  const saving = ref(false);
  const error = ref<MessageDescriptor | null>(null);

  const behaviorOptions: ReadonlyArray<{ value: DesktopCloseBehavior; labelKey: string }> = [
    { value: "ask", labelKey: "desktopShell.closeBehaviorAsk" },
    { value: "minimize_to_tray", labelKey: "desktopShell.closeBehaviorMinimize" },
    { value: "exit", labelKey: "desktopShell.closeBehaviorExit" },
  ];

  const currentBehavior = computed<DesktopCloseBehavior>(() => state.value?.closeBehavior ?? "ask");
  const trayUnavailable = computed(() => state.value !== null && !state.value.trayAvailable);

  async function loadShellState(): Promise<void> {
    loading.value = true;
    error.value = null;
    try {
      const next = await fetchDesktopShellState();
      if (!next) {
        error.value = { key: "settings.loadFailed" };
        return;
      }
      state.value = next;
    } catch (caught) {
      error.value = describeApiError(caught, "settings.loadFailed");
    } finally {
      loading.value = false;
    }
  }

  async function selectCloseBehavior(value: unknown): Promise<void> {
    const option = behaviorOptions.find((entry) => entry.value === value);
    if (!option || !state.value || saving.value) {
      return;
    }
    if (option.value === "minimize_to_tray" && !state.value.trayAvailable) {
      return;
    }
    if (option.value === state.value.closeBehavior) {
      return;
    }

    saving.value = true;
    error.value = null;
    try {
      const updated = await saveDesktopCloseBehavior(option.value);
      if (!updated) {
        error.value = { key: "errors.save" };
        return;
      }
      state.value = updated;
      toasts.success({ key: "desktopShell.closeBehaviorSaved" });
    } catch (caught) {
      error.value = describeApiError(caught, "errors.save");
    } finally {
      saving.value = false;
    }
  }

  onMounted(() => {
    void loadShellState();
  });

  defineExpose({
    state,
    loading,
    saving,
    error,
    loadShellState,
    selectCloseBehavior,
  });
</script>

<style scoped>
  .desktop-shell-settings {
    display: grid;
    gap: 12px;
  }

  .desktop-shell-group {
    display: grid;
    gap: 8px;
  }

  .desktop-shell-label {
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 500;
  }

  .desktop-shell-hint {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .desktop-shell-options[data-disabled] {
    opacity: 0.55;
  }

  .desktop-shell-options :deep(.segmented-option[data-disabled]) {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .desktop-shell-notice {
    color: hsl(var(--warning));
  }

  .desktop-shell-error {
    margin: 0;
  }
</style>
