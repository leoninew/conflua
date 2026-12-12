<template>
  <SettingsCard :title="sectionTitle" :section-id="sectionId">
    <div class="agent-settings-fields" :aria-busy="preferences.saving">
      <div class="agent-settings-basics">
        <div class="setup-field">
          <label :for="pathInputId">
            {{ t("settings.agentPath") }} <span class="required-mark">*</span>
          </label>
          <div class="agent-path-row" :class="{ 'has-action': canPickFile }">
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
            <AppButton
              v-if="canPickFile"
              variant="secondary"
              :disabled="controlsDisabled"
              :aria-label="t('settings.browseAgentPathLabel')"
              @mousedown.prevent
              @click="filePicker.browse"
            >
              {{ t("settings.browseAgentPath") }}
            </AppButton>
          </div>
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

        <div class="setup-field">
          <label :for="proxyInputId">HTTPS_PROXY</label>
          <div class="agent-proxy-row" :class="{ 'has-action': props.runtime === 'codex' }">
            <AppInput
              :id="proxyInputId"
              v-model="proxyInput"
              :maxlength="500"
              :disabled="controlsDisabled"
              :invalid="proxyInvalid"
              :clear-label="t('settings.clearAgentProxy')"
              :aria-describedby="proxyInvalid ? proxyErrorId : undefined"
              autocomplete="off"
              spellcheck="false"
              @change="commitProxy"
              @blur="commitProxy"
              @clear="commitProxy"
              @keydown.enter.prevent="commitProxy"
            />
            <AppButton
              v-if="props.runtime === 'codex'"
              variant="secondary"
              :disabled="restartDisabled"
              @click="openProxyDialog"
            >
              {{ t("settings.applyCodexProxy") }}
            </AppButton>
          </div>
          <p v-if="proxyInvalid" :id="proxyErrorId" class="field-error" role="alert">
            {{ t("settings.agentProxyInvalid") }}
          </p>
        </div>
      </div>

      <div class="setup-field agent-models-field">
        <div class="agent-models-header">
          <div class="agent-models-title-row">
            <span :id="modelsLabelId" class="agent-models-label">
              {{ t("settings.agentModels") }}
            </span>
            <span class="agent-models-summary">{{ modelsSummary }}</span>
          </div>
          <div v-if="showModelSearch" class="agent-models-search">
            <AppInput
              :id="modelsSearchId"
              v-model="modelSearch"
              :maxlength="120"
              :placeholder="t('settings.agentModelsSearchPlaceholder')"
              :aria-label="t('settings.agentModelsSearchPlaceholder')"
              :clear-label="t('settings.agentModelsClearSearch')"
              autocomplete="off"
            />
          </div>
        </div>

        <AppLoading v-if="modelsLoading" class="agent-models-state">
          {{ t("models.loading") }}
        </AppLoading>

        <div v-else-if="modelsError" class="agent-models-error" role="alert">
          <p class="field-error">{{ translateMessage(modelsError) }}</p>
          <AppButton variant="plain" class="agent-models-action-btn" @click="loadAllModels">
            {{ t("common.retry") }}
          </AppButton>
        </div>

        <p v-else-if="modelItems.length === 0" class="agent-models-state">
          {{ t("settings.agentModelsEmpty") }}
        </p>

        <template v-else>
          <p v-if="filteredModelItems.length === 0" class="agent-models-state">
            {{ t("setup.noMatchingModels") }}
          </p>

          <div v-else class="agent-models-list" role="group" :aria-labelledby="modelsLabelId">
            <button
              v-for="item in modelDisplay.visibleItems"
              :key="item.model"
              type="button"
              class="agent-model-option"
              :aria-pressed="item.selected"
              :disabled="controlsDisabled"
              :title="
                item.displayName === item.model ? item.model : `${item.displayName} (${item.model})`
              "
              @click="toggleModel(item.model, !item.selected)"
            >
              <span class="agent-model-option-body">
                <span class="agent-model-option-heading">
                  <span class="agent-model-option-name">{{ item.displayName }}</span>
                  <span v-if="item.unavailable" class="agent-model-unavailable-tag">
                    {{ t("settings.agentModelsUnavailableTag") }}
                  </span>
                </span>
                <span v-if="item.displayName !== item.model" class="agent-model-option-id">
                  {{ item.model }}
                </span>
              </span>
            </button>
          </div>

          <button
            v-if="modelDisplay.canToggleUnselected"
            type="button"
            class="agent-models-toggle"
            :aria-expanded="unselectedExpanded"
            @click="toggleUnselectedExpanded"
          >
            <span>
              {{
                unselectedExpanded
                  ? t("settings.agentModelsShowLess")
                  : t("settings.agentModelsShowMore", { count: modelDisplay.hiddenUnselectedCount })
              }}
            </span>
            <ChevronDown
              :size="14"
              :stroke-width="1.7"
              class="agent-models-toggle-icon"
              :class="{ expanded: unselectedExpanded }"
              aria-hidden="true"
            />
          </button>
        </template>
      </div>

      <p v-if="saveError" class="field-error" role="alert">
        {{ translateMessage(saveError) }}
      </p>
    </div>
  </SettingsCard>

  <AppDialog
    v-if="props.runtime === 'codex'"
    :open="proxyDialogOpen"
    :title="t('settings.applyCodexProxy')"
    :busy="applyingProxy"
    @close="proxyDialogOpen = false"
  >
    <div class="setup-form">
      <p>{{ t("settings.applyCodexProxyConfirm") }}</p>
      <p v-if="applyProxyError" class="field-error" role="alert">
        {{ translateMessage(applyProxyError) }}
      </p>
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="applyingProxy" @click="proxyDialogOpen = false">
          {{ t("common.cancel") }}
        </AppButton>
        <AppButton
          variant="warning"
          :loading="applyingProxy"
          :loading-label="t('settings.applyingCodexProxy')"
          @click="restartForProxy"
        >
          {{ t("settings.applyCodexProxy") }}
        </AppButton>
      </footer>
    </div>
  </AppDialog>
</template>

<script setup lang="ts">
  import { ChevronDown } from "@lucide/vue";
  import { computed, onBeforeUnmount, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppLoading from "@/components/AppLoading.vue";
  import AppSelect from "@/components/AppSelect.vue";
  import type { AppSelectOption } from "@/components/AppSelect.vue";
  import {
    buildAgentModelItems,
    filterAgentModelItems,
    initialAgentModelsExpanded,
    resolveAgentModelDisplay,
    shouldShowAgentModelSearch,
    toggleAgentModelSelection,
  } from "@/domains/settings/agentModels";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import { translateMessage } from "@/i18n";
  import type { MessageDescriptor } from "@/i18n";
  import { ApiClientError, describeApiError } from "@/services/api";
  import {
    pickDesktopFile,
    useDesktopPathPickerCapabilities,
    useDesktopPathPickerField,
  } from "@/services/desktopPathPicker";
  import type { AgentPreferences } from "@/services/preferencesApi";
  import { fetchSessionModels } from "@/services/roomApi";
  import type { AgentRuntime, SessionModelOption } from "@/services/roomApi";
  import { RUNTIME_REGISTRY } from "@/services/runtimeRegistry";
  import { usePreferencesStore } from "@/stores/preferences";
  import { useToastsStore } from "@/stores/toasts";

  const props = withDefaults(
    defineProps<{ runtime: AgentRuntime; sectionId: string; local?: boolean }>(),
    {
      local: false,
    },
  );

  const { t } = useI18n();
  const preferences = usePreferencesStore();
  const toasts = useToastsStore();

  const descriptor = computed(() => RUNTIME_REGISTRY[props.runtime]);
  const currentConfig = computed(() => preferences.agents[props.runtime]);
  const selectedModels = computed(() => currentConfig.value.models ?? []);
  const sectionTitle = computed(() => t(descriptor.value.settingsSectionKey));
  const pathInputId = computed(() => `settings-${props.runtime}-path`);
  const pathErrorId = computed(() => `settings-${props.runtime}-path-error`);
  const permissionInputId = computed(() => `settings-${props.runtime}-permission`);
  const proxyInputId = computed(() => `settings-${props.runtime}-https-proxy`);
  const proxyErrorId = computed(() => `${proxyInputId.value}-error`);
  const modelsLabelId = computed(() => `settings-${props.runtime}-models-label`);
  const modelsSearchId = computed(() => `settings-${props.runtime}-models-search`);

  const agentPath = ref(currentConfig.value.path);
  const pathError = ref<MessageDescriptor | null>(null);
  const { canPickFile } = useDesktopPathPickerCapabilities({ local: props.local });
  const filePicker = useDesktopPathPickerField({
    available: canPickFile,
    disabled: () => controlsDisabled.value,
    pick: (initialPath) => pickDesktopFile(initialPath, { local: props.local }),
    getInitialPath: () => agentPath.value,
    getContext: () => props.runtime,
    onSelected: async (selected) => {
      pathError.value = null;
      agentPath.value = selected;
      await commitPath();
    },
    onError: () => {
      pathError.value = { key: "settings.browseAgentPathFailed" };
    },
  });
  const pickingPath = filePicker.picking;
  const savedProxy = computed(() => currentConfig.value.HTTPS_PROXY ?? "");
  const proxyInput = ref(savedProxy.value);
  const proxyInvalid = ref(false);
  const proxyDialogOpen = ref(false);
  const applyingProxy = ref(false);
  const applyProxyError = ref<MessageDescriptor | null>(null);
  const failedHere = ref(false);

  const allModels = ref<SessionModelOption[]>([]);
  const modelsLoading = ref(false);
  const modelsError = ref<MessageDescriptor | null>(null);
  const modelSearch = ref("");
  const unselectedExpanded = ref(initialAgentModelsExpanded(selectedModels.value.length));
  let manualExpansionSet = false;
  let modelsAbort: AbortController | null = null;
  let modelsRequestId = 0;

  const loadFailed = computed(() => preferences.error?.key === "settings.loadFailed");
  const controlsDisabled = computed(
    () =>
      preferences.loading ||
      preferences.saving ||
      loadFailed.value ||
      applyingProxy.value ||
      pickingPath.value,
  );
  const restartDisabled = computed(
    () =>
      controlsDisabled.value ||
      !preferences.codexProxyNeedsRestart ||
      proxyInput.value.trim() !== savedProxy.value,
  );
  const saveError = computed(() =>
    failedHere.value && !loadFailed.value ? preferences.error : null,
  );

  const permissionOptions = computed<AppSelectOption[]>(() =>
    descriptor.value.permissions.map(({ value, labelKey }) => ({ value, label: t(labelKey) })),
  );

  const modelsSummary = computed(() =>
    selectedModels.value.length > 0
      ? t("settings.agentModelsSelectedCount", { count: selectedModels.value.length })
      : t("settings.agentModelsAllEnabled"),
  );

  const modelItems = computed(() => buildAgentModelItems(allModels.value, selectedModels.value));
  const filteredModelItems = computed(() =>
    filterAgentModelItems(modelItems.value, modelSearch.value),
  );
  const modelDisplay = computed(() =>
    resolveAgentModelDisplay(filteredModelItems.value, {
      hasSearchQuery: modelSearch.value.trim().length > 0,
      unselectedExpanded: unselectedExpanded.value,
    }),
  );

  const showModelSearch = computed(
    () =>
      !modelsLoading.value &&
      !modelsError.value &&
      shouldShowAgentModelSearch(modelItems.value, {
        hasSearchQuery: modelSearch.value.trim().length > 0,
        unselectedExpanded: unselectedExpanded.value,
      }),
  );

  function toggleUnselectedExpanded(): void {
    manualExpansionSet = true;
    unselectedExpanded.value = !unselectedExpanded.value;
    if (!unselectedExpanded.value) {
      modelSearch.value = "";
    }
  }

  watch(
    () => props.runtime,
    () => {
      manualExpansionSet = false;
      unselectedExpanded.value = initialAgentModelsExpanded(selectedModels.value.length);
    },
  );

  watch(
    () => preferences.loading,
    (loading) => {
      if (!loading && !manualExpansionSet) {
        unselectedExpanded.value = initialAgentModelsExpanded(selectedModels.value.length);
      }
    },
    { immediate: true },
  );

  watch(
    () => selectedModels.value.length,
    (count) => {
      if (count === 0) {
        unselectedExpanded.value = true;
      }
    },
  );

  async function loadAllModels(): Promise<void> {
    modelsAbort?.abort();
    const controller = new AbortController();
    modelsAbort = controller;
    const requestId = ++modelsRequestId;
    modelsLoading.value = true;
    modelsError.value = null;
    try {
      const result = await fetchSessionModels(controller.signal, props.runtime, {
        all: true,
        ...(props.local ? { local: true } : {}),
      });
      if (controller.signal.aborted || requestId !== modelsRequestId) {
        return;
      }
      allModels.value = result;
    } catch (caught) {
      if (
        controller.signal.aborted ||
        requestId !== modelsRequestId ||
        (caught instanceof ApiClientError && caught.kind === "canceled")
      ) {
        return;
      }
      modelsError.value = describeApiError(caught, "settings.agentModelsLoadFailed");
    } finally {
      if (requestId === modelsRequestId) {
        modelsLoading.value = false;
      }
    }
  }

  watch(
    () => currentConfig.value.path,
    (nextPath) => {
      agentPath.value = nextPath;
      pathError.value = null;
    },
  );

  watch(
    () => [props.runtime, currentConfig.value.path] as const,
    () => {
      void loadAllModels();
    },
    { immediate: true },
  );

  watch(agentPath, (value) => {
    if (value.trim()) {
      pathError.value = null;
    }
  });

  watch(savedProxy, (value) => {
    proxyInput.value = value;
  });

  watch(proxyInput, () => {
    proxyInvalid.value = false;
  });

  onBeforeUnmount(() => {
    modelsAbort?.abort();
    modelsAbort = null;
  });

  async function savePatch(patch: Partial<AgentPreferences[AgentRuntime]>): Promise<void> {
    failedHere.value = false;
    const saved = await preferences.saveAgents(
      { [props.runtime]: patch },
      props.local ? { local: true } : undefined,
    );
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

  function isValidProxy(value: string): boolean {
    if (!value) {
      return true;
    }
    if (value.length > 500 || !/^https?:\/\/[^\s@?#\\%/]+\/?$/i.test(value)) {
      return false;
    }
    try {
      const url = new URL(value);
      return Boolean(url.hostname) && url.port !== "0";
    } catch {
      return false;
    }
  }

  async function commitProxy(): Promise<void> {
    if (controlsDisabled.value) {
      return;
    }
    const trimmed = proxyInput.value.trim();
    proxyInvalid.value = !isValidProxy(trimmed);
    if (proxyInvalid.value) {
      return;
    }
    if (trimmed === savedProxy.value) {
      proxyInput.value = trimmed;
      return;
    }
    await savePatch({ HTTPS_PROXY: trimmed });
  }

  function openProxyDialog(): void {
    applyProxyError.value = null;
    proxyDialogOpen.value = true;
  }

  async function restartForProxy(): Promise<void> {
    if (restartDisabled.value) {
      return;
    }
    applyingProxy.value = true;
    applyProxyError.value = null;
    try {
      await preferences.restartCodexForProxy(props.local ? { local: true } : undefined);
      proxyDialogOpen.value = false;
      toasts.success({ key: "settings.codexProxyApplied" });
      void loadAllModels();
    } catch (caught) {
      applyProxyError.value = {
        key: "settings.codexProxyApplyUnconfirmed",
        requestId: caught instanceof ApiClientError ? caught.requestId : undefined,
      };
    } finally {
      applyingProxy.value = false;
    }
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

  async function toggleModel(modelId: string, checked: boolean): Promise<void> {
    if (controlsDisabled.value) {
      return;
    }
    manualExpansionSet = true;
    const nextModels = toggleAgentModelSelection(
      selectedModels.value,
      allModels.value,
      modelId,
      checked,
    );
    await savePatch({ models: nextModels });
  }
</script>

<style scoped>
  .agent-settings-fields {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 14px;
  }

  .agent-settings-basics {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 14px;
    max-width: 520px;
  }

  .agent-path-row,
  .agent-proxy-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    align-items: center;
  }

  .agent-path-row.has-action,
  .agent-proxy-row.has-action {
    grid-template-columns: minmax(0, 1fr) auto;
    column-gap: 8px;
  }

  .agent-models-field {
    display: grid;
    gap: 8px;
  }

  .agent-models-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 6px 12px;
  }

  .agent-models-title-row {
    display: flex;
    align-items: baseline;
    flex-wrap: wrap;
    gap: 4px 8px;
  }

  .agent-models-label {
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
  }

  .agent-models-summary {
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    color: hsl(var(--muted-foreground));
  }

  .agent-models-search {
    width: min(100%, 210px);
    margin-inline-start: auto;
  }

  .agent-models-action-btn {
    padding: 2px 6px;
    margin-inline: -6px;
    border-radius: 4px;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
    color: hsl(var(--primary));
    text-decoration: none;
  }
  .agent-models-action-btn:hover:not(:disabled) {
    background: hsl(var(--primary) / 0.1);
  }

  .agent-models-state {
    margin: 0;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    color: hsl(var(--muted-foreground));
  }

  .agent-models-error {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 8px 10px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius);
    background: hsl(var(--muted) / 0.35);
  }

  .agent-models-error .field-error {
    margin: 0;
  }

  .agent-models-list {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 210px), 1fr));
    gap: 6px;
  }

  .agent-models-toggle {
    display: inline-flex;
    align-items: center;
    justify-self: start;
    gap: 4px;
    min-height: 30px;
    padding: 4px 10px;
    border: 1px solid hsl(var(--border));
    border-radius: 6px;
    background: transparent;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
    cursor: pointer;
    transition:
      background-color 120ms ease,
      color 120ms ease;
  }

  .agent-models-toggle:hover {
    background: hsl(var(--accent));
    color: hsl(var(--foreground));
  }

  .agent-models-toggle:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 2px;
  }

  .agent-models-toggle-icon {
    transition: transform 150ms ease;
  }

  .agent-models-toggle-icon.expanded {
    transform: rotate(180deg);
  }

  .agent-model-option {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    align-content: center;
    width: 100%;
    min-width: 0;
    min-height: 40px;
    padding: 6px 8px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    cursor: pointer;
    text-align: left;
  }

  .agent-model-option:hover:not(:disabled, [aria-pressed="true"]) {
    background: hsl(var(--accent));
  }

  .agent-model-option[aria-pressed="true"] {
    border-color: hsl(var(--primary) / 0.45);
    background: hsl(var(--primary) / 0.1);
  }

  .agent-model-option:disabled {
    cursor: default;
    opacity: 0.5;
  }

  .agent-model-option:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 1px;
  }

  .agent-model-option-body {
    display: grid;
    min-width: 0;
  }

  .agent-model-option-heading {
    display: flex;
    align-items: baseline;
    gap: 6px;
    min-width: 0;
  }

  .agent-model-option-name,
  .agent-model-option-id {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .agent-model-option-name {
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
  }

  .agent-model-option-id {
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    color: hsl(var(--muted-foreground));
  }

  .agent-model-unavailable-tag {
    flex: none;
    font-size: var(--font-size-micro);
    line-height: var(--line-height-micro);
    color: hsl(var(--warning));
  }

  @media (hover: none), (pointer: coarse) {
    .agent-model-option {
      min-height: 44px;
      padding: 8px 10px;
    }
    .agent-models-action-btn {
      min-height: 38px;
      padding: 6px 8px;
      margin-inline: -8px;
    }
    .agent-models-toggle {
      min-height: 38px;
      padding: 6px 12px;
    }
  }

  @media (max-width: 480px) {
    .agent-models-search {
      width: 100%;
      margin-inline-start: 0;
    }
  }
</style>
