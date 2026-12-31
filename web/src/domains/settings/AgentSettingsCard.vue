<template>
  <SettingsCard :title="sectionTitle" :section-id="sectionId">
    <template #titleSuffix>
      <AppLoading v-if="initialDetecting" class="agent-header-loading">
        {{ t("settings.agentSetup.detectingShort") }}
      </AppLoading>
      <template v-else-if="setupItem">
        <span class="status-badge" :data-tone="headerStatusTone">
          {{ headerStatusLabel }}
        </span>
        <span
          v-if="setupItem.status === 'installed' && !jobRunning && formattedVersion"
          class="agent-header-version"
        >
          {{ formattedVersion }}
        </span>
      </template>
      <span v-else-if="setupError" class="agent-header-error">
        {{ translateMessage(setupError) }}
      </span>
    </template>

    <template #actions>
      <div class="agent-header-actions">
        <button
          type="button"
          class="remote-text-link"
          :disabled="controlsDisabled || setupLoading"
          @click="recheckSetup"
        >
          {{
            setupLoading
              ? t("settings.agentSetup.detectingShort")
              : t("settings.agentSetup.recheck")
          }}
        </button>
      </div>
    </template>

    <div class="agent-settings-fields" :aria-busy="preferences.saving">
      <!-- Unified in-page navigation tabs -->
      <div
        v-if="setupItem"
        class="agent-panel-tabs"
        role="tablist"
        :aria-label="t('settings.agentSetup.tabsLabel', { name: agentName })"
      >
        <button
          type="button"
          role="tab"
          class="agent-panel-tab"
          :aria-selected="activeTab === 'config'"
          :data-state="activeTab === 'config' ? 'active' : 'inactive'"
          @click="selectTab('config')"
        >
          {{ t("settings.agentSetup.tabConfig") }}
        </button>
        <button
          type="button"
          role="tab"
          class="agent-panel-tab"
          :aria-selected="activeTab === 'install'"
          :data-state="activeTab === 'install' ? 'active' : 'inactive'"
          @click="selectTab('install')"
        >
          {{ t("settings.agentSetup.tabInstall") }}
        </button>
        <button
          type="button"
          role="tab"
          class="agent-panel-tab"
          :aria-selected="activeTab === 'update'"
          :data-state="activeTab === 'update' ? 'active' : 'inactive'"
          @click="selectTab('update')"
        >
          {{ t("settings.agentSetup.tabUpdate") }}
        </button>
        <button
          type="button"
          role="tab"
          class="agent-panel-tab"
          :aria-selected="activeTab === 'login'"
          :data-state="activeTab === 'login' ? 'active' : 'inactive'"
          @click="selectTab('login')"
        >
          {{ t("settings.agentSetup.tabLogin") }}
        </button>
      </div>

      <!-- Compact running bar when viewing a different tab -->
      <div
        v-if="jobRunning && activeTab !== activeAction && setupItem?.installJob"
        class="agent-running-bar"
      >
        <div class="agent-running-bar-info">
          <AppSpinner />
          <span>
            {{
              t(
                activeAction === "update"
                  ? "settings.agentSetup.updatingBannerText"
                  : "settings.agentSetup.runningBannerText",
                { name: agentName },
              )
            }}
          </span>
          <span v-if="setupItem.installJob.usingProxy" class="status-badge">
            {{ t("settings.agentSetup.usingProxyTag") }}
          </span>
        </div>
        <div class="agent-running-bar-actions">
          <button type="button" class="remote-text-link" @click="selectTab(activeAction)">
            {{ t("settings.agentSetup.viewProgress") }}
          </button>
          <button
            v-if="effectiveCanInstall"
            type="button"
            class="remote-text-link remote-text-link-danger"
            :disabled="setupCancelling"
            @click="handleCancelInstall"
          >
            {{ setupCancelling ? t("settings.agentSetup.cancellingInstall") : t("common.cancel") }}
          </button>
        </div>
      </div>

      <!-- Tab: Install / Update / Sign in (rendered directly in-page) -->
      <AgentLifecyclePanel
        v-if="setupItem && activeTab !== 'config'"
        :mode="activeTab"
        :agent-name="agentName"
        :item="setupItem"
        :logs="setupLogs"
        :can-install="effectiveCanInstall"
        :can-open-login-terminal="effectiveCanOpenLoginTerminal"
        :active-action="activeAction"
        :session-job-id="sessionJobId"
        :starting-install="confirmingInstall || setupStarting"
        :cancelling-install="setupCancelling"
        :opening-login-terminal="setupOpeningTerminal"
        :controls-disabled="controlsDisabled"
        :error="lifecycleError"
        @start-install="handleStartInstall"
        @cancel-install="handleCancelInstall"
        @dismiss-result="handleDismissResult"
        @open-login-terminal="handleOpenLoginTerminal"
        @navigate-tab="selectTab"
      />

      <!-- Tab: Config -->
      <template v-else>
        <div v-if="setupItem?.status === 'invalid_path'" class="agent-state-surface">
          <p class="agent-state-description">
            <span>{{ t("settings.agentSetup.invalidPathCardHint") }}</span>
            <button
              v-if="!setupItem.detectedDefaultPath"
              type="button"
              class="text-link text-link-inline"
              :disabled="controlsDisabled"
              @click="selectTab('install')"
            >
              {{ t("settings.agentSetup.goToInstallAction") }}
            </button>
          </p>

          <div v-if="setupItem.detectedDefaultPath" class="agent-detected-recovery">
            <div class="agent-detected-recovery-info">
              <span class="agent-detected-recovery-title">
                {{ t("settings.agentSetup.detectedDefaultPathTitle") }}
              </span>
              <code class="agent-detected-recovery-path" :title="setupItem.detectedDefaultPath">
                {{ setupItem.detectedDefaultPath }}
              </code>
            </div>
            <div class="agent-detected-recovery-actions">
              <button
                type="button"
                class="remote-text-link agent-detected-recovery-action"
                :disabled="controlsDisabled || setupLoading"
                @click="applyDetectedDefaultPath"
              >
                {{ t("settings.agentSetup.useDetectedDefaultPath") }}
              </button>
              <button
                type="button"
                class="remote-text-link remote-text-link-muted agent-detected-recovery-action"
                :disabled="controlsDisabled"
                @click="selectTab('install')"
              >
                {{ t("settings.agentSetup.goToInstallAction") }}
              </button>
            </div>
          </div>
        </div>

        <p
          v-else-if="setupItem?.status === 'missing'"
          class="agent-state-description agent-state-surface"
        >
          <span>{{ t("settings.agentSetup.missingConfigHint", { name: agentName }) }}</span>
          <button
            type="button"
            class="text-link text-link-inline"
            :disabled="controlsDisabled"
            @click="selectTab('install')"
          >
            {{ t("settings.agentSetup.goToInstallAction") }}
          </button>
        </p>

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
            <p
              v-else-if="showResolvedPath && setupItem?.resolvedPath"
              class="agent-resolved-path-caption"
              :title="setupItem.resolvedPath"
            >
              {{ t("settings.agentSetup.resolvedPathLabel", { path: setupItem.resolvedPath }) }}
            </p>
          </div>

          <AppSelect
            v-if="!modelsBlockedBySetup"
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

        <div v-if="!modelsBlockedBySetup" class="setup-field agent-models-field">
          <div class="agent-models-header">
            <div class="agent-models-title-row">
              <span :id="modelsLabelId" class="agent-models-label">
                {{ t("settings.agentModels") }}
              </span>
              <span class="agent-models-summary">{{ modelsSummary }}</span>
              <button
                v-if="!modelsPending && !modelsError && !loadFailed"
                type="button"
                class="remote-text-link agent-models-refresh-btn"
                :disabled="controlsDisabled"
                @click="loadAllModels(true)"
              >
                {{ t("setup.refreshModels") }}
              </button>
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

          <AppLoading v-if="modelsPending" class="agent-models-state">
            {{ t("models.loading") }}
          </AppLoading>

          <p v-else-if="modelsError" class="field-error agent-models-error-text" role="alert">
            <span>{{ translateMessage(modelsError) }}</span>
            <button type="button" class="text-link text-link-inline" @click="loadAllModels(true)">
              {{ t("common.retry") }}
            </button>
          </p>

          <p v-else-if="modelItems.length === 0" class="agent-models-state">
            {{ t("settings.agentModelsEmpty") }}
          </p>

          <template v-else>
            <p v-if="filteredModelItems.length === 0" class="agent-models-state">
              {{ t("setup.noMatchingModels") }}
            </p>

            <div v-else class="agent-models-list" role="group" :aria-labelledby="modelsLabelId">
              <div
                v-for="item in modelDisplay.visibleItems"
                :key="item.model"
                class="agent-model-card"
                :data-selected="item.selected ? 'true' : 'false'"
                :data-default="showDefaultModelControls && item.isDefault ? 'true' : 'false'"
              >
                <button
                  type="button"
                  class="agent-model-toggle-btn"
                  :aria-pressed="item.selected"
                  :disabled="controlsDisabled"
                  :title="
                    item.displayName === item.model
                      ? item.model
                      : `${item.displayName} (${item.model})`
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

                <div
                  v-if="
                    item.selectable &&
                    (showDefaultModelControls || item.supportedReasoningEfforts.length > 0)
                  "
                  class="agent-model-controls"
                >
                  <div
                    v-if="item.supportedReasoningEfforts.length > 0"
                    class="agent-model-effort-group"
                    role="group"
                    :aria-label="
                      t('settings.agentModelReasoningEffortLabel', { model: item.displayName })
                    "
                  >
                    <span class="agent-model-control-label">
                      {{ t("models.reasoningEffort") }}
                    </span>
                    <div class="agent-model-effort-pills">
                      <button
                        v-for="effort in item.supportedReasoningEfforts"
                        :key="effort"
                        type="button"
                        class="agent-model-effort-pill"
                        :aria-pressed="item.effectiveReasoningEffort === effort"
                        :disabled="controlsDisabled"
                        :title="effort"
                        @click="setModelReasoningEffort(item.model, effort)"
                      >
                        {{ reasoningEffortLabel(effort) }}
                      </button>
                    </div>
                  </div>

                  <div v-if="showDefaultModelControls" class="agent-model-default-row">
                    <span v-if="item.isDefault" class="agent-model-default-badge">
                      {{ t("settings.agentModelDefaultBadge") }}
                    </span>
                    <button
                      v-else
                      type="button"
                      class="agent-model-set-default-btn"
                      :disabled="controlsDisabled"
                      :aria-label="
                        t('settings.agentModelSetDefaultAria', { model: item.displayName })
                      "
                      @click="setDefaultModel(item.model)"
                    >
                      {{ t("settings.agentModelSetDefault") }}
                    </button>
                  </div>
                </div>
              </div>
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
                    : t("settings.agentModelsShowMore", {
                        count: modelDisplay.hiddenUnselectedCount,
                      })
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
      </template>

      <p v-if="cardActionError" class="field-error" role="alert">
        {{ translateMessage(cardActionError) }}
      </p>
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
  import AppSpinner from "@/components/AppSpinner.vue";
  import AgentLifecyclePanel, {
    type AgentPanelTab,
  } from "@/domains/settings/AgentLifecyclePanel.vue";
  import {
    buildAgentModelItems,
    filterAgentModelItems,
    getSelectableAgentModels,
    initialAgentModelsExpanded,
    resolveAgentModelDisplay,
    shouldClearDefaultModel,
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
  import { isValidAgentProxy, useAgentSetupStore } from "@/stores/agentSetup";
  import { usePreferencesStore } from "@/stores/preferences";
  import { useToastsStore } from "@/stores/toasts";

  const props = withDefaults(
    defineProps<{
      runtime: AgentRuntime;
      sectionId: string;
      local?: boolean;
      active?: boolean;
      initialTab?: AgentPanelTab;
    }>(),
    {
      local: false,
      active: true,
      initialTab: undefined,
    },
  );

  const { t, te } = useI18n();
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

  const manualTabSelected = ref(Boolean(props.initialTab));
  const activeTab = ref<AgentPanelTab>(props.initialTab ?? "config");
  const activeAction = ref<"install" | "update">("install");
  const sessionJobId = ref<string | null>(null);
  const lifecycleError = ref<MessageDescriptor | null>(null);
  const cardActionError = ref<MessageDescriptor | null>(null);
  const confirmingInstall = ref(false);

  const setupItem = computed(() => agentSetup.items[props.runtime]);
  const setupLoading = computed(() => Boolean(agentSetup.loadingByRuntime[props.runtime]));
  const initialDetecting = computed(
    () => (setupLoading.value || agentSetup.loadingAll) && !setupItem.value,
  );
  const setupStarting = computed(() => Boolean(agentSetup.startingByRuntime[props.runtime]));
  const setupCancelling = computed(() => Boolean(agentSetup.cancellingByRuntime[props.runtime]));
  const setupOpeningTerminal = computed(() =>
    Boolean(agentSetup.openingTerminalByRuntime[props.runtime]),
  );
  const setupError = computed(() => agentSetup.errorByRuntime[props.runtime] ?? null);
  const setupLogs = computed(() => agentSetup.getLogs(props.runtime));
  const jobRunning = computed(() => setupItem.value?.installJob?.status === "running");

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

  const headerStatusTone = computed<"info" | "success" | "warning" | "danger">(() => {
    if (jobRunning.value) {
      return "info";
    }
    switch (setupItem.value?.status) {
      case "installed":
        return "success";
      case "invalid_path":
        return "danger";
      default:
        return "warning";
    }
  });

  const headerStatusLabel = computed(() => {
    if (jobRunning.value) {
      return activeAction.value === "update"
        ? t("settings.agentSetup.jobUpdating")
        : t("settings.agentSetup.jobRunning");
    }
    switch (setupItem.value?.status) {
      case "installed":
        return t("settings.agentSetup.statusInstalled");
      case "invalid_path":
        return t("settings.agentSetup.statusInvalidPath");
      default:
        return t("settings.agentSetup.statusMissingShort");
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

  const modelItems = computed(() =>
    buildAgentModelItems(allModels.value, selectedModels.value, {
      defaultModel: currentConfig.value.defaultModel ?? "",
      modelReasoningEfforts: currentConfig.value.modelReasoningEfforts ?? {},
    }),
  );
  const selectableModels = computed(() =>
    getSelectableAgentModels(modelItems.value, selectedModels.value.length > 0),
  );
  const showDefaultModelControls = computed(() => selectableModels.value.length > 1);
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

  function resolveDefaultTab(): AgentPanelTab {
    const item = setupItem.value;
    if (!item) {
      return "config";
    }
    if (item.installJob?.status === "running") {
      return item.status === "installed" ? "update" : "install";
    }
    if (item.status === "missing") {
      return "install";
    }
    return "config";
  }

  function selectTab(tab: AgentPanelTab): void {
    manualTabSelected.value = true;
    activeTab.value = tab;
    lifecycleError.value = null;
    cardActionError.value = null;
  }

  function toggleUnselectedExpanded(): void {
    manualExpansionSet = true;
    unselectedExpanded.value = !unselectedExpanded.value;
    if (!unselectedExpanded.value) {
      modelSearch.value = "";
    }
  }

  function requestOptions(): { local?: boolean } | undefined {
    return props.local ? { local: true } : undefined;
  }

  async function recheckSetup(): Promise<void> {
    cardActionError.value = null;
    lifecycleError.value = null;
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
    cardActionError.value = null;
    agentPath.value = detectedPath;
    const saved = await savePatch({ path: detectedPath });
    if (saved) {
      await agentSetup.refreshRuntime(props.runtime, {
        refresh: true,
        ...requestOptions(),
      });
    }
  }

  async function handleStartInstall(payload: { action: "install" | "update" }): Promise<void> {
    if (confirmingInstall.value || setupStarting.value) {
      return;
    }
    const trimmedProxy = proxyInput.value.trim();
    const hasUnsavedValidProxy =
      trimmedProxy !== savedProxy.value && isValidAgentProxy(trimmedProxy);
    activeAction.value = payload.action;
    confirmingInstall.value = true;
    lifecycleError.value = null;
    cardActionError.value = null;
    try {
      if (hasUnsavedValidProxy) {
        const saved = await savePatch({ HTTPS_PROXY: trimmedProxy });
        if (!saved) {
          lifecycleError.value = preferences.error ?? { key: "settings.saveFailed" };
          return;
        }
      }
      const started = await agentSetup.startInstall(props.runtime, requestOptions());
      if (started) {
        sessionJobId.value = started.jobId;
      }
    } catch (caught) {
      if (caught instanceof ApiClientError && caught.code === "agent_install_in_progress") {
        toasts.info({ key: "errors.agent_install_in_progress" });
        return;
      }
      lifecycleError.value = describeApiError(caught, "settings.agentSetup.installStartFailed");
    } finally {
      confirmingInstall.value = false;
    }
  }

  async function handleCancelInstall(): Promise<void> {
    lifecycleError.value = null;
    cardActionError.value = null;
    try {
      await agentSetup.cancelInstall(props.runtime, requestOptions());
    } catch (caught) {
      const descriptorError = describeApiError(caught, "settings.agentSetup.cancelFailed");
      if (activeTab.value === "config") {
        cardActionError.value = descriptorError;
      } else {
        lifecycleError.value = descriptorError;
      }
    }
  }

  function handleDismissResult(): void {
    sessionJobId.value = null;
    lifecycleError.value = null;
  }

  async function handleOpenLoginTerminal(): Promise<void> {
    lifecycleError.value = null;
    cardActionError.value = null;
    try {
      await agentSetup.openLoginTerminal(props.runtime, requestOptions());
      toasts.success({ key: "settings.agentSetup.loginTerminalOpened" });
    } catch (caught) {
      lifecycleError.value = describeApiError(
        caught,
        "settings.agentSetup.openLoginTerminalFailed",
      );
    }
  }

  watch(
    [() => props.active, () => props.runtime],
    ([active, runtime], [, previousRuntime]) => {
      if (runtime !== previousRuntime) {
        cardActionError.value = null;
        lifecycleError.value = null;
        manualTabSelected.value = Boolean(props.initialTab);
        const currentJob = agentSetup.items[runtime]?.installJob;
        if (currentJob?.status === "running") {
          activeAction.value =
            agentSetup.items[runtime]?.status === "installed" ? "update" : "install";
          sessionJobId.value = currentJob.jobId;
        } else {
          activeAction.value =
            agentSetup.items[runtime]?.status === "installed" ? "update" : "install";
          sessionJobId.value = null;
        }
        activeTab.value = props.initialTab ?? resolveDefaultTab();
      }
      if (!active) {
        return;
      }
      if (
        !agentSetup.items[runtime] &&
        !agentSetup.loadingByRuntime[runtime] &&
        !agentSetup.loadingAll
      ) {
        void agentSetup.refreshRuntime(runtime, requestOptions());
      }
    },
    { immediate: true },
  );

  watch(
    () =>
      [
        setupItem.value?.status,
        setupItem.value?.installJob?.jobId,
        setupItem.value?.installJob?.status,
      ] as const,
    ([status, jobId, jobStatus]) => {
      if (jobStatus === "running" && jobId) {
        sessionJobId.value = jobId;
        if (!manualTabSelected.value) {
          activeAction.value = status === "installed" ? "update" : "install";
          activeTab.value = activeAction.value;
        }
        return;
      }
      if (!manualTabSelected.value && status) {
        activeTab.value = resolveDefaultTab();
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

  async function commitProxy(): Promise<void> {
    if (controlsDisabled.value) {
      return;
    }
    const trimmed = proxyInput.value.trim();
    proxyInvalid.value = !isValidAgentProxy(trimmed);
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

  function reasoningEffortLabel(effort: string): string {
    const key = `models.efforts.${effort}`;
    return te(key) ? t(key) : effort;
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
    const patch: Partial<AgentPreferences[AgentRuntime]> = { models: nextModels };
    if (shouldClearDefaultModel(nextModels, allModels.value, currentConfig.value.defaultModel)) {
      patch.defaultModel = "";
    }
    await savePatch(patch);
  }

  async function setDefaultModel(modelId: string): Promise<void> {
    if (controlsDisabled.value || !showDefaultModelControls.value) {
      return;
    }
    if ((currentConfig.value.defaultModel ?? "") === modelId) {
      return;
    }
    await savePatch({ defaultModel: modelId });
  }

  async function setModelReasoningEffort(modelId: string, effort: string): Promise<void> {
    if (controlsDisabled.value) {
      return;
    }
    const currentEfforts = currentConfig.value.modelReasoningEfforts ?? {};
    if (currentEfforts[modelId] === effort) {
      return;
    }
    await savePatch({
      modelReasoningEfforts: {
        ...currentEfforts,
        [modelId]: effort,
      },
    });
  }
</script>

<style scoped>
  .agent-header-loading {
    justify-content: flex-start;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .agent-header-version {
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
    white-space: nowrap;
  }

  .agent-header-error {
    color: hsl(var(--destructive));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
  }

  .agent-header-actions {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 16px;
  }

  .agent-settings-fields {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 18px;
  }

  .agent-panel-tabs {
    display: flex;
    align-items: stretch;
    gap: 20px;
    border-bottom: 1px solid hsl(var(--border));
    overflow-x: auto;
    scrollbar-width: none;
  }

  .agent-panel-tabs::-webkit-scrollbar {
    display: none;
  }

  .agent-panel-tab {
    display: inline-flex;
    align-items: center;
    flex: none;
    padding: 4px 2px 8px;
    margin-bottom: -1px;
    border: 0;
    border-bottom: 2px solid transparent;
    background: transparent;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
    white-space: nowrap;
    cursor: pointer;
    transition:
      color 120ms ease,
      border-color 120ms ease;
  }

  .agent-panel-tab:hover,
  .agent-panel-tab[data-state="active"] {
    color: hsl(var(--foreground));
  }

  .agent-panel-tab[data-state="active"] {
    border-bottom-color: hsl(var(--primary));
  }

  .agent-panel-tab:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 2px;
  }

  .agent-running-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px 16px;
    padding: 8px 12px;
    border: 1px solid hsl(var(--primary) / 0.25);
    border-radius: var(--radius-sm);
    background: hsl(var(--primary) / 0.06);
  }

  .agent-running-bar-info {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
  }

  .agent-running-bar-actions {
    display: inline-flex;
    align-items: center;
    gap: 16px;
  }

  .agent-state-surface {
    display: grid;
    gap: 16px;
    max-width: 640px;
  }

  .agent-state-description {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
  }

  .agent-detected-recovery {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 10px 16px;
    padding: 10px 12px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--muted) / 0.35);
  }

  .agent-detected-recovery-info {
    display: grid;
    gap: 4px;
    flex: 1 1 220px;
    min-width: 0;
  }

  .agent-detected-recovery-actions {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px 8px;
    flex: none;
  }

  .agent-detected-recovery-action {
    flex: none;
    margin-inline: 0;
  }

  .agent-detected-recovery-title {
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
  }

  .agent-detected-recovery-path {
    color: hsl(var(--muted-foreground));
    font-family: ui-monospace, "Cascadia Mono", Consolas, monospace;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    overflow-wrap: anywhere;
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

  .agent-resolved-path-caption {
    margin: 0;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--muted-foreground));
    font-family: ui-monospace, "Cascadia Mono", Consolas, monospace;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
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

  .agent-models-refresh-btn {
    margin-inline: 0;
  }

  .agent-models-state {
    margin: 0;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    color: hsl(var(--muted-foreground));
  }

  .agent-models-error-text {
    margin: 0;
  }

  .agent-models-list {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 240px), 1fr));
    gap: 8px;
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

  .agent-model-card {
    display: flex;
    flex-direction: column;
    min-width: 0;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    overflow: hidden;
  }

  .agent-model-card[data-selected="true"] {
    border-color: hsl(var(--primary) / 0.45);
    background: hsl(var(--primary) / 0.08);
  }

  .agent-model-card[data-default="true"] {
    border-color: hsl(var(--primary) / 0.65);
  }

  .agent-model-toggle-btn {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    align-content: center;
    width: 100%;
    min-width: 0;
    min-height: 40px;
    padding: 6px 8px;
    border: 0;
    background: transparent;
    color: inherit;
    cursor: pointer;
    text-align: left;
  }

  .agent-model-toggle-btn:hover:not(:disabled, [aria-pressed="true"]) {
    background: hsl(var(--accent));
  }

  .agent-model-toggle-btn:disabled {
    cursor: default;
    opacity: 0.5;
  }

  .agent-model-toggle-btn:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -2px;
  }

  .agent-model-controls {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 6px 8px 8px;
    border-top: 1px solid hsl(var(--border) / 0.65);
  }

  .agent-model-effort-group {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  .agent-model-control-label {
    font-size: var(--font-size-micro);
    line-height: var(--line-height-micro);
    font-weight: 400;
    color: hsl(var(--muted-foreground));
  }

  .agent-model-effort-pills {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }

  .agent-model-effort-pill {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-height: 24px;
    padding: 2px 7px;
    border: 1px solid hsl(var(--border));
    border-radius: 4px;
    background: hsl(var(--background) / 0.7);
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: var(--line-height-micro);
    font-weight: 500;
    cursor: pointer;
    transition:
      background-color 120ms ease,
      border-color 120ms ease,
      color 120ms ease;
  }

  .agent-model-effort-pill:hover:not(:disabled, [aria-pressed="true"]) {
    background: hsl(var(--accent));
    color: hsl(var(--foreground));
  }

  .agent-model-effort-pill[aria-pressed="true"] {
    border-color: hsl(var(--primary) / 0.6);
    background: hsl(var(--primary) / 0.14);
    color: hsl(var(--primary));
  }

  .agent-model-effort-pill:disabled {
    cursor: default;
    opacity: 0.5;
  }

  .agent-model-effort-pill:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 1px;
  }

  .agent-model-default-row {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    min-height: 22px;
  }

  .agent-model-default-badge {
    display: inline-flex;
    align-items: center;
    padding: 1px 6px;
    border-radius: 4px;
    background: hsl(var(--primary) / 0.14);
    color: hsl(var(--primary));
    font-size: var(--font-size-micro);
    line-height: var(--line-height-micro);
    font-weight: 500;
  }

  .agent-model-set-default-btn {
    padding: 2px 6px;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: var(--line-height-micro);
    font-weight: 500;
    cursor: pointer;
  }

  .agent-model-set-default-btn:hover:not(:disabled) {
    background: hsl(var(--accent));
    color: hsl(var(--foreground));
  }

  .agent-model-set-default-btn:disabled {
    cursor: default;
    opacity: 0.5;
  }

  .agent-model-set-default-btn:focus-visible {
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
    .agent-panel-tab {
      min-height: 44px;
    }
    .agent-model-toggle-btn {
      min-height: 44px;
      padding: 8px 10px;
    }
    .agent-model-effort-pill {
      min-height: 34px;
      padding: 4px 10px;
    }
    .agent-model-set-default-btn {
      min-height: 34px;
      padding: 4px 8px;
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
