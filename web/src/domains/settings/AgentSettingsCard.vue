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

          <div class="agent-setup-status-bar">
            <AppLoading v-if="setupLoading && !setupItem" class="agent-setup-loading">
              {{ t("settings.agentSetup.detecting") }}
            </AppLoading>

            <template v-else-if="setupItem">
              <div class="agent-setup-status-summary">
                <span class="status-badge" :data-tone="setupStatusTone">
                  {{ setupStatusLabel }}
                </span>
                <span v-if="formattedVersion" class="agent-setup-version">
                  {{ formattedVersion }}
                </span>
                <span
                  v-if="showResolvedPath && setupItem.resolvedPath"
                  class="agent-setup-resolved-path"
                  :title="setupItem.resolvedPath"
                >
                  {{ setupItem.resolvedPath }}
                </span>
                <span v-else-if="setupStatusHint" class="agent-setup-status-hint">
                  {{ setupStatusHint }}
                </span>
              </div>

              <div class="agent-setup-status-actions">
                <AppButton
                  v-if="canUseDetectedDefaultPath"
                  variant="plain"
                  class="agent-models-action-btn agent-setup-action-btn"
                  :disabled="controlsDisabled || setupLoading"
                  :title="setupItem.detectedDefaultPath ?? undefined"
                  @click="applyDetectedDefaultPath"
                >
                  {{ t("settings.agentSetup.useDetectedPath") }}
                </AppButton>
                <AppButton
                  variant="plain"
                  class="agent-models-action-btn agent-setup-action-btn"
                  :disabled="controlsDisabled || setupLoading"
                  @click="recheckSetup"
                >
                  {{
                    setupLoading
                      ? t("settings.agentSetup.detectingShort")
                      : t("settings.agentSetup.recheck")
                  }}
                </AppButton>
                <button
                  type="button"
                  class="agent-setup-guide-toggle"
                  :aria-expanded="guideExpanded"
                  @click="toggleGuideExpanded"
                >
                  <span>
                    {{
                      setupItem.status === "installed"
                        ? t("settings.agentSetup.guideOrReinstall")
                        : t("settings.agentSetup.installGuide")
                    }}
                  </span>
                  <ChevronDown
                    :size="13"
                    :stroke-width="1.7"
                    class="agent-models-toggle-icon"
                    :class="{ expanded: guideExpanded }"
                    aria-hidden="true"
                  />
                </button>
              </div>
            </template>

            <div v-else-if="setupError" class="agent-setup-status-error">
              <span class="agent-setup-status-hint">{{ translateMessage(setupError) }}</span>
              <AppButton
                variant="plain"
                class="agent-models-action-btn agent-setup-action-btn"
                :disabled="controlsDisabled || setupLoading"
                @click="recheckSetup"
              >
                {{ t("settings.agentSetup.recheck") }}
              </AppButton>
            </div>
          </div>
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

      <AgentInstallGuidePanel
        v-if="setupItem && guideExpanded"
        :agent-name="agentName"
        :platform="agentSetup.platform"
        :item="setupItem"
        :logs="setupLogs"
        :can-install="effectiveCanInstall"
        :can-open-login-terminal="effectiveCanOpenLoginTerminal"
        :starting-install="setupStarting"
        :cancelling-install="setupCancelling"
        :opening-login-terminal="setupOpeningTerminal"
        :action-error="panelActionError"
        :disabled="controlsDisabled"
        @request-install="openInstallDialog"
        @cancel-install="handleCancelInstall"
        @open-login-terminal="handleOpenLoginTerminal"
        @refresh-models="loadAllModels(true)"
      />

      <div class="setup-field agent-models-field">
        <div class="agent-models-header">
          <div class="agent-models-title-row">
            <span :id="modelsLabelId" class="agent-models-label">
              {{ t("settings.agentModels") }}
            </span>
            <span class="agent-models-summary">{{ modelsSummary }}</span>
            <AppButton
              v-if="!modelsBlockedBySetup && !modelsPending && !modelsError && !loadFailed"
              variant="plain"
              class="agent-models-action-btn agent-models-refresh-btn"
              :disabled="controlsDisabled"
              @click="loadAllModels(true)"
            >
              {{ t("setup.refreshModels") }}
            </AppButton>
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

        <p v-if="modelsBlockedBySetup" class="agent-models-state">
          {{ modelsSetupGuidance }}
        </p>

        <AppLoading v-else-if="modelsPending" class="agent-models-state">
          {{ t("models.loading") }}
        </AppLoading>

        <div v-else-if="modelsError" class="agent-models-error" role="alert">
          <p class="field-error">{{ translateMessage(modelsError) }}</p>
          <AppButton variant="plain" class="agent-models-action-btn" @click="loadAllModels(true)">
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
  <AgentInstallDialog
    v-if="setupItem"
    :open="installDialogOpen"
    :agent-name="agentName"
    :is-reinstall="setupItem.status === 'installed'"
    :guide="setupItem.guide"
    :platform="agentSetup.platform"
    :saved-proxy="savedProxy"
    :draft-proxy="draftProxyTrimmed"
    :draft-proxy-invalid="draftProxyInvalid"
    :submitting="confirmingInstall || setupStarting"
    :error="installDialogError"
    @close="installDialogOpen = false"
    @confirm="confirmInstall"
  />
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
  import AgentInstallDialog from "@/domains/settings/AgentInstallDialog.vue";
  import AgentInstallGuidePanel from "@/domains/settings/AgentInstallGuidePanel.vue";
  import {
    buildAgentModelItems,
    filterAgentModelItems,
    initialAgentModelsExpanded,
    resolveAgentModelDisplay,
    shouldShowAgentModelSearch,
    toggleAgentModelSelection,
  } from "@/domains/settings/agentModels";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import { useAgentRuntimeModels } from "@/domains/settings/useAgentRuntimeModels";
  import { translateMessage } from "@/i18n";
  import type { MessageDescriptor } from "@/i18n";
  import { ApiClientError, describeApiError } from "@/services/api";
  import {
    pickDesktopFile,
    useDesktopPathPickerCapabilities,
    useDesktopPathPickerField,
  } from "@/services/desktopPathPicker";
  import type { AgentPreferences } from "@/services/preferencesApi";
  import { isRemoteMode } from "@/services/remoteContext";
  import type { AgentRuntime } from "@/services/roomApi";
  import { RUNTIME_REGISTRY } from "@/services/runtimeRegistry";
  import { useAgentSetupStore } from "@/stores/agentSetup";
  import { usePreferencesStore } from "@/stores/preferences";
  import { useToastsStore } from "@/stores/toasts";

  const props = withDefaults(
    defineProps<{ runtime: AgentRuntime; sectionId: string; local?: boolean; active?: boolean }>(),
    {
      local: false,
      active: true,
    },
  );

  const { t } = useI18n();
  const preferences = usePreferencesStore();
  const agentSetup = useAgentSetupStore();
  const toasts = useToastsStore();

  const descriptor = computed(() => RUNTIME_REGISTRY[props.runtime]);
  const currentConfig = computed(() => preferences.agents[props.runtime]);
  const selectedModels = computed(() => currentConfig.value.models ?? []);
  const sectionTitle = computed(() => t(descriptor.value.settingsSectionKey));
  const agentName = computed(() => t(descriptor.value.labelKey));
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
  const guideExpandedOverride = ref<boolean | null>(null);
  const installDialogOpen = ref(false);
  const installDialogError = ref<MessageDescriptor | null>(null);
  const confirmingInstall = ref(false);
  const panelActionError = ref<MessageDescriptor | null>(null);

  const setupItem = computed(() => agentSetup.items[props.runtime]);
  const setupLoading = computed(() => Boolean(agentSetup.loadingByRuntime[props.runtime]));
  const setupStarting = computed(() => Boolean(agentSetup.startingByRuntime[props.runtime]));
  const setupCancelling = computed(() => Boolean(agentSetup.cancellingByRuntime[props.runtime]));
  const setupOpeningTerminal = computed(() =>
    Boolean(agentSetup.openingTerminalByRuntime[props.runtime]),
  );
  const setupError = computed(() => agentSetup.errorByRuntime[props.runtime] ?? null);
  const setupLogs = computed(() => agentSetup.getLogs(props.runtime));

  const effectiveCanInstall = computed(() => agentSetup.canInstall && !isRemoteMode());
  const effectiveCanOpenLoginTerminal = computed(
    () => agentSetup.canOpenLoginTerminal && !isRemoteMode(),
  );

  const modelsBlockedBySetup = computed(
    () => setupItem.value?.status === "missing" || setupItem.value?.status === "invalid_path",
  );
  const modelsEnabled = computed(() => {
    if (modelsBlockedBySetup.value) {
      return false;
    }
    if (props.active && !setupItem.value && !setupError.value) {
      return false;
    }
    return true;
  });

  const guideExpanded = computed(() => {
    if (guideExpandedOverride.value !== null) {
      return guideExpandedOverride.value;
    }
    const item = setupItem.value;
    if (!item) {
      return false;
    }
    if (item.installJob) {
      return true;
    }
    return item.status !== "installed";
  });

  const setupStatusTone = computed<"success" | "warning" | "danger">(() => {
    switch (setupItem.value?.status) {
      case "installed":
        return "success";
      case "invalid_path":
        return "danger";
      default:
        return "warning";
    }
  });

  const setupStatusLabel = computed(() => {
    switch (setupItem.value?.status) {
      case "installed":
        return t("settings.agentSetup.statusInstalled");
      case "invalid_path":
        return t("settings.agentSetup.statusInvalidPath");
      default:
        return t("settings.agentSetup.statusMissing");
    }
  });

  const formattedVersion = computed(() => {
    const version = setupItem.value?.version?.trim();
    if (!version) {
      return "";
    }
    return /^v/i.test(version) ? version : `v${version}`;
  });

  const showResolvedPath = computed(() => {
    const item = setupItem.value;
    if (!item || item.status !== "installed" || !item.resolvedPath) {
      return false;
    }
    return item.resolvedPath !== item.configuredPath;
  });

  const setupStatusHint = computed(() => {
    const item = setupItem.value;
    if (!item || item.status === "installed") {
      return "";
    }
    if (item.status === "invalid_path") {
      return item.detectedDefaultPath
        ? t("settings.agentSetup.invalidPathWithDefault")
        : t("settings.agentSetup.invalidPathHint");
    }
    return t("settings.agentSetup.missingHint");
  });

  const canUseDetectedDefaultPath = computed(
    () =>
      setupItem.value?.status === "invalid_path" && Boolean(setupItem.value.detectedDefaultPath),
  );

  const modelsSetupGuidance = computed(() =>
    setupItem.value?.status === "invalid_path"
      ? t("settings.agentSetup.modelsSkippedInvalidPath", { name: agentName.value })
      : t("settings.agentSetup.modelsSkippedMissing", { name: agentName.value }),
  );

  const draftProxyTrimmed = computed(() => proxyInput.value.trim());
  const draftProxyInvalid = computed(() => !isValidProxy(draftProxyTrimmed.value));

  const {
    allModels,
    loading: modelsLoading,
    loaded: modelsLoaded,
    error: modelsError,
    reload: loadAllModels,
  } = useAgentRuntimeModels({
    runtime: () => props.runtime,
    local: () => props.local,
    active: () => props.active,
    enabled: () => modelsEnabled.value,
  });
  const modelSearch = ref("");
  const unselectedExpanded = ref(initialAgentModelsExpanded(selectedModels.value.length));
  let manualExpansionSet = false;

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

  const modelsPending = computed(
    () =>
      !modelsBlockedBySetup.value &&
      (modelsLoading.value || (!modelsLoaded.value && !modelsError.value && !loadFailed.value)),
  );

  const showModelSearch = computed(
    () =>
      !modelsBlockedBySetup.value &&
      !modelsPending.value &&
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

  function toggleGuideExpanded(): void {
    guideExpandedOverride.value = !guideExpanded.value;
  }

  function requestOptions(): { local?: boolean } | undefined {
    return props.local ? { local: true } : undefined;
  }

  async function recheckSetup(): Promise<void> {
    panelActionError.value = null;
    await agentSetup.refreshRuntime(props.runtime, {
      refresh: true,
      ...requestOptions(),
    });
  }

  async function applyDetectedDefaultPath(): Promise<void> {
    const detectedPath = setupItem.value?.detectedDefaultPath;
    if (!detectedPath || controlsDisabled.value) {
      return;
    }
    pathError.value = null;
    agentPath.value = detectedPath;
    const saved = await savePatch({ path: detectedPath });
    if (saved) {
      await agentSetup.refreshRuntime(props.runtime, {
        refresh: true,
        ...requestOptions(),
      });
    }
  }

  function openInstallDialog(): void {
    installDialogError.value = null;
    panelActionError.value = null;
    installDialogOpen.value = true;
  }

  async function confirmInstall(payload: { saveDraftProxy: boolean }): Promise<void> {
    if (confirmingInstall.value || setupStarting.value) {
      return;
    }
    if (draftProxyInvalid.value) {
      proxyInvalid.value = true;
      return;
    }
    confirmingInstall.value = true;
    installDialogError.value = null;
    panelActionError.value = null;
    try {
      if (payload.saveDraftProxy) {
        const saved = await savePatch({ HTTPS_PROXY: draftProxyTrimmed.value });
        if (!saved) {
          installDialogError.value = preferences.error ?? { key: "settings.saveFailed" };
          return;
        }
      }
      await agentSetup.startInstall(props.runtime, requestOptions());
      installDialogOpen.value = false;
      guideExpandedOverride.value = true;
    } catch (caught) {
      if (caught instanceof ApiClientError && caught.code === "agent_install_in_progress") {
        installDialogOpen.value = false;
        guideExpandedOverride.value = true;
        toasts.info({ key: "errors.agent_install_in_progress" });
        return;
      }
      installDialogError.value = describeApiError(caught, "settings.agentSetup.installStartFailed");
    } finally {
      confirmingInstall.value = false;
    }
  }

  async function handleCancelInstall(): Promise<void> {
    panelActionError.value = null;
    try {
      await agentSetup.cancelInstall(props.runtime, requestOptions());
    } catch (caught) {
      panelActionError.value = describeApiError(caught, "settings.agentSetup.cancelFailed");
    }
  }

  async function handleOpenLoginTerminal(): Promise<void> {
    panelActionError.value = null;
    try {
      await agentSetup.openLoginTerminal(props.runtime, requestOptions());
      toasts.success({ key: "settings.agentSetup.loginTerminalOpened" });
    } catch (caught) {
      panelActionError.value = describeApiError(
        caught,
        "settings.agentSetup.openLoginTerminalFailed",
      );
    }
  }

  watch(
    [() => props.active, () => props.runtime],
    ([active, runtime], [, previousRuntime]) => {
      if (runtime !== previousRuntime) {
        guideExpandedOverride.value = null;
        panelActionError.value = null;
        installDialogOpen.value = false;
        installDialogError.value = null;
      }
      if (!active) {
        return;
      }
      if (!agentSetup.items[runtime] && !agentSetup.loadingByRuntime[runtime]) {
        void agentSetup.refreshRuntime(runtime, requestOptions());
      }
    },
    { immediate: true },
  );

  const stopInstallSucceededListener = agentSetup.onInstallSucceeded((succeededRuntime) => {
    if (succeededRuntime !== props.runtime) {
      return;
    }
    toasts.success({
      key: "settings.agentSetup.installSucceededToast",
      params: { name: agentName.value },
    });
    if (setupItem.value?.status === "installed") {
      void loadAllModels(true);
    }
  });

  onBeforeUnmount(() => {
    stopInstallSucceededListener();
  });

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

  watch(savedProxy, (value) => {
    proxyInput.value = value;
  });

  watch(proxyInput, () => {
    proxyInvalid.value = false;
  });

  async function savePatch(patch: Partial<AgentPreferences[AgentRuntime]>): Promise<boolean> {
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
    return saved;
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
    const saved = await savePatch({ path: trimmed });
    if (saved) {
      void agentSetup.refreshRuntime(props.runtime, {
        refresh: true,
        ...requestOptions(),
      });
    }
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
      void loadAllModels(true);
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

  .agent-setup-status-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 6px 12px;
    min-height: 24px;
    margin-top: 2px;
  }

  .agent-setup-loading {
    justify-content: flex-start;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .agent-setup-status-summary,
  .agent-setup-status-actions,
  .agent-setup-status-error {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px 8px;
    min-width: 0;
  }

  .agent-setup-status-summary {
    flex: 1 1 180px;
  }

  .agent-setup-version {
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
    white-space: nowrap;
  }

  .agent-setup-resolved-path {
    min-width: 0;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--muted-foreground));
    font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
  }

  .agent-setup-status-hint {
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
  }

  .agent-setup-action-btn {
    margin-inline: 0;
  }

  .agent-setup-guide-toggle {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 2px 6px;
    border: 0;
    border-radius: var(--radius-xs);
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

  .agent-setup-guide-toggle:hover {
    background: hsl(var(--accent));
    color: hsl(var(--foreground));
  }

  .agent-setup-guide-toggle:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 2px;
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
  .agent-models-refresh-btn {
    margin-inline: 0;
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
