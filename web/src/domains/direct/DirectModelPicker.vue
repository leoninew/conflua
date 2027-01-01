<template>
  <div class="composer-model-picker direct-model-picker">
    <button
      v-if="allChecked && !hasAnyAvailable"
      type="button"
      class="model-picker-trigger is-unavailable"
      data-testid="direct-no-runtimes-trigger"
      :aria-label="t('direct.goToAgentSettings')"
      :title="t('direct.noAvailableRuntimes')"
      @click="emit('navigateSettings')"
    >
      <AppIcon name="alert-circle" class="direct-picker-warning-icon" />
      <span class="model-picker-name">{{ t("direct.goToAgentSettings") }}</span>
    </button>

    <PopoverRoot v-else v-model:open="popoverOpen" :modal="false">
      <PopoverTrigger as-child>
        <button
          type="button"
          class="model-picker-trigger direct-model-picker-trigger"
          :class="{ 'is-unavailable': currentUnavailable }"
          data-testid="direct-model-picker-trigger"
          :aria-label="triggerAriaLabel"
          :title="triggerTitle"
          :aria-expanded="popoverOpen"
          aria-haspopup="dialog"
          :disabled="triggerDisabled"
          @mousedown.prevent
        >
          <span
            v-if="busy"
            class="model-picker-spinner"
            role="status"
            :aria-label="t(switching ? 'models.updating' : 'models.loading')"
          >
            <AppSpinner />
          </span>
          <AppIcon
            v-else
            :name="runtimeIconName(modelValue.runtime)"
            class="direct-picker-runtime-icon"
          />
          <span class="model-picker-name">{{ triggerModelLabel }}</span>
          <span v-if="modelValue.reasoningEffort" class="model-picker-effort">
            · {{ modelValue.reasoningEffort }}
          </span>
          <AppIcon
            v-if="currentUnavailable"
            name="alert-circle"
            class="direct-picker-warning-icon"
          />
          <AppIcon name="chevron-down" class="model-picker-chevron" />
        </button>
      </PopoverTrigger>
      <PopoverPortal>
        <PopoverContent
          class="model-popover direct-model-popover"
          role="dialog"
          :aria-label="t('direct.selectAgentAndModel')"
          side="top"
          align="start"
          :side-offset="8"
          :collision-padding="12"
          @open-auto-focus.prevent
          @close-auto-focus.prevent
        >
          <div class="model-popover-section">
            <div class="model-popover-heading">{{ t("direct.agent") }}</div>
            <div
              class="model-popover-options direct-runtime-options"
              role="group"
              :aria-label="t('direct.agent')"
            >
              <button
                v-for="descriptor in AGENT_RUNTIMES"
                :key="descriptor.id"
                type="button"
                class="routing-choice model-choice direct-runtime-choice"
                :class="{ 'is-unavailable': availability[descriptor.id] === 'unavailable' }"
                :data-runtime="descriptor.id"
                :aria-pressed="viewingRuntime === descriptor.id"
                :disabled="disabled || streaming || switching"
                @click="chooseRuntime(descriptor.id)"
              >
                <AppIcon :name="descriptor.icon" class="direct-runtime-option-icon" />
                <span>{{ t(descriptor.labelKey) }}</span>
                <span
                  v-if="availability[descriptor.id] === 'loading'"
                  class="direct-runtime-status"
                  aria-hidden="true"
                >
                  <AppSpinner />
                </span>
                <span
                  v-else-if="availability[descriptor.id] === 'unavailable'"
                  class="direct-runtime-dot is-unavailable"
                  aria-hidden="true"
                />
                <span
                  v-else-if="availability[descriptor.id] === 'available'"
                  class="direct-runtime-dot is-available"
                  aria-hidden="true"
                />
              </button>
            </div>
          </div>

          <p v-if="viewingUnavailableMessage" class="direct-picker-warning" role="alert">
            <AppIcon name="alert-circle" class="direct-picker-warning-icon" />
            <span>{{ viewingUnavailableMessage }}</span>
          </p>

          <div
            v-if="availability[viewingRuntime] === 'loading' && !viewingModels.length"
            class="direct-picker-loading"
            role="status"
          >
            <AppSpinner />
            <span>
              {{
                t("direct.loadingRuntimeModels", {
                  runtime: runtimeDisplayName(viewingRuntime, t),
                })
              }}
            </span>
          </div>

          <div v-else-if="viewingModels.length > 0" class="model-popover-section">
            <div class="model-popover-heading">{{ t("models.label") }}</div>
            <div
              class="model-popover-options"
              role="group"
              :aria-label="t('models.choices', { name: runtimeDisplayName(viewingRuntime, t) })"
            >
              <button
                v-for="option in viewingModels"
                :key="option.id"
                type="button"
                class="routing-choice model-choice"
                :data-model="option.model"
                :title="option.displayName"
                :aria-pressed="
                  viewingRuntime === modelValue.runtime && option.model === modelValue.model
                "
                :disabled="disabled || streaming || switching"
                @click="chooseModel(option.model)"
              >
                {{ option.model }}
              </button>
            </div>
          </div>

          <div v-if="viewingEfforts.length > 0" class="model-popover-section">
            <div class="model-popover-heading">{{ t("models.reasoningEffort") }}</div>
            <div
              class="model-popover-options"
              role="group"
              :aria-label="
                t('models.effortChoices', { name: runtimeDisplayName(viewingRuntime, t) })
              "
            >
              <button
                v-for="effort in viewingEfforts"
                :key="effort"
                type="button"
                class="routing-choice model-choice"
                :data-effort="effort"
                :title="effort"
                :aria-pressed="
                  viewingRuntime === modelValue.runtime && effort === modelValue.reasoningEffort
                "
                :disabled="disabled || streaming || switching"
                @click="chooseEffort(effort)"
              >
                {{ effort }}
              </button>
            </div>
          </div>

          <div v-if="availability[viewingRuntime] === 'unavailable'" class="direct-picker-footer">
            <button
              type="button"
              class="direct-picker-settings-link"
              @click="handleNavigateSettings"
            >
              {{ t("direct.goToAgentSettings") }}
            </button>
          </div>
        </PopoverContent>
      </PopoverPortal>
    </PopoverRoot>
  </div>
</template>

<script setup lang="ts">
  import { PopoverContent, PopoverPortal, PopoverRoot, PopoverTrigger } from "reka-ui";
  import { computed, onMounted, reactive, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import AppSpinner from "@/components/AppSpinner.vue";
  import {
    resolveAvailableRuntimeModels,
    resolveDefaultSelectionForRuntime,
    resolvePreferredRuntime,
    runtimeDisplayName,
    runtimeIconName,
    type DirectModelSelection,
    type DirectRuntimeAvailability,
  } from "@/domains/direct/directModelSelection";
  import { resolveEffectiveReasoningEffort } from "@/domains/settings/agentModels";
  import type { AgentRuntime, SessionModelOption } from "@/services/roomApi";
  import { AGENT_RUNTIMES } from "@/services/runtimeRegistry";
  import { usePreferencesStore } from "@/stores/preferences";
  import { useRuntimeModelsStore } from "@/stores/runtimeModels";

  const props = defineProps<{
    modelValue: DirectModelSelection;
    disabled?: boolean;
    streaming?: boolean;
    switching?: boolean;
    roomId?: string;
    channelId?: string;
  }>();

  const emit = defineEmits<{
    "update:modelValue": [value: DirectModelSelection];
    select: [value: DirectModelSelection];
    availabilityChange: [hasAnyAvailable: boolean, allChecked: boolean];
    navigateSettings: [];
  }>();

  const { t } = useI18n();
  const preferencesStore = usePreferencesStore();
  const runtimeModelsStore = useRuntimeModelsStore();

  const popoverOpen = ref(false);
  const viewingRuntime = ref<AgentRuntime>(props.modelValue.runtime);
  const rawModelsByRuntime = reactive<Partial<Record<AgentRuntime, SessionModelOption[]>>>({});
  const availability = reactive<Record<AgentRuntime, DirectRuntimeAvailability>>({
    codex: "idle",
    antigravity: "idle",
    grok: "idle",
    claude: "idle",
  });

  function agentPrefsFor(runtime: AgentRuntime) {
    return preferencesStore.agents[runtime];
  }

  function modelsFor(runtime: AgentRuntime): SessionModelOption[] {
    const raw = rawModelsByRuntime[runtime] ?? runtimeModelsStore.getCached(runtime) ?? [];
    return resolveAvailableRuntimeModels(raw, agentPrefsFor(runtime));
  }

  const viewingModels = computed(() => modelsFor(viewingRuntime.value));
  const activeModelOption = computed(() => {
    if (viewingRuntime.value === props.modelValue.runtime && props.modelValue.model) {
      return viewingModels.value.find((option) => option.model === props.modelValue.model);
    }
    const defaults = resolveDefaultSelectionForRuntime(
      viewingRuntime.value,
      rawModelsByRuntime[viewingRuntime.value] ??
        runtimeModelsStore.getCached(viewingRuntime.value) ??
        [],
      agentPrefsFor(viewingRuntime.value),
    );
    return viewingModels.value.find((option) => option.model === defaults.model);
  });
  const viewingEfforts = computed(() => activeModelOption.value?.supportedReasoningEfforts ?? []);

  const allChecked = computed(() =>
    AGENT_RUNTIMES.every(
      (descriptor) =>
        availability[descriptor.id] === "available" ||
        availability[descriptor.id] === "unavailable",
    ),
  );
  const hasAnyAvailable = computed(() =>
    AGENT_RUNTIMES.some((descriptor) => availability[descriptor.id] === "available"),
  );
  const busy = computed(
    () => Boolean(props.switching) || availability[viewingRuntime.value] === "loading",
  );
  const triggerDisabled = computed(() =>
    Boolean(props.disabled || props.streaming || props.switching),
  );

  const currentRuntimeStatus = computed(() => availability[props.modelValue.runtime]);
  const currentModelUnavailable = computed(() => {
    if (currentRuntimeStatus.value !== "available" || !props.modelValue.model) {
      return false;
    }
    return !modelsFor(props.modelValue.runtime).some(
      (option) => option.model === props.modelValue.model,
    );
  });
  const currentUnavailable = computed(
    () => currentRuntimeStatus.value === "unavailable" || currentModelUnavailable.value,
  );

  const viewingUnavailableMessage = computed(() => {
    if (availability[viewingRuntime.value] === "unavailable") {
      return t("direct.runtimeUnavailable", {
        runtime: runtimeDisplayName(viewingRuntime.value, t),
      });
    }
    if (viewingRuntime.value === props.modelValue.runtime && currentModelUnavailable.value) {
      return t("direct.modelUnavailable");
    }
    return "";
  });

  const triggerModelLabel = computed(() => {
    if (props.modelValue.model) {
      return props.modelValue.model;
    }
    return runtimeDisplayName(props.modelValue.runtime, t);
  });
  const triggerTitle = computed(() => {
    if (props.streaming) {
      return t("direct.switchingDisabledWhileStreaming");
    }
    const base = t("direct.currentSelection", {
      runtime: runtimeDisplayName(props.modelValue.runtime, t),
      model: triggerModelLabel.value,
    });
    const withEffort = props.modelValue.reasoningEffort
      ? `${base} · ${props.modelValue.reasoningEffort}`
      : base;
    return currentUnavailable.value
      ? `${withEffort} (${t("direct.currentUnavailable")})`
      : withEffort;
  });
  const triggerAriaLabel = computed(() => triggerTitle.value);

  watch(
    () => props.modelValue.runtime,
    (runtime) => {
      viewingRuntime.value = runtime;
    },
  );

  watch([hasAnyAvailable, allChecked], ([available, checked]) => {
    emit("availabilityChange", available, checked);
  });

  watch(
    () => props.streaming,
    (streaming) => {
      if (streaming) {
        popoverOpen.value = false;
      }
    },
  );

  function commitSelection(next: DirectModelSelection): void {
    emit("update:modelValue", next);
    emit("select", next);
  }

  function applyInitialDefaultIfEmpty(): void {
    if (props.modelValue.model.trim()) {
      return;
    }
    const preferred =
      availability[props.modelValue.runtime] === "available"
        ? props.modelValue.runtime
        : resolvePreferredRuntime(availability);
    if (!preferred) {
      return;
    }
    const next = resolveDefaultSelectionForRuntime(
      preferred,
      rawModelsByRuntime[preferred] ?? runtimeModelsStore.getCached(preferred) ?? [],
      agentPrefsFor(preferred),
    );
    if (next.model) {
      emit("update:modelValue", next);
    }
  }

  async function loadRuntime(runtime: AgentRuntime, force = false): Promise<void> {
    if (!force && availability[runtime] === "loading") {
      return;
    }
    if (!force) {
      const cached = runtimeModelsStore.getCached(runtime);
      if (cached !== undefined) {
        rawModelsByRuntime[runtime] = cached;
        const selectable = resolveAvailableRuntimeModels(cached, agentPrefsFor(runtime));
        availability[runtime] = selectable.length > 0 ? "available" : "unavailable";
        applyInitialDefaultIfEmpty();
        return;
      }
    }
    availability[runtime] = "loading";
    try {
      const loaded = await runtimeModelsStore.load(runtime, { force });
      rawModelsByRuntime[runtime] = loaded;
      const selectable = resolveAvailableRuntimeModels(loaded, agentPrefsFor(runtime));
      availability[runtime] = selectable.length > 0 ? "available" : "unavailable";
      applyInitialDefaultIfEmpty();
    } catch {
      rawModelsByRuntime[runtime] = [];
      availability[runtime] = "unavailable";
      applyInitialDefaultIfEmpty();
    }
  }

  async function refreshAll(force = false): Promise<void> {
    await Promise.all(AGENT_RUNTIMES.map((descriptor) => loadRuntime(descriptor.id, force)));
    emit("availabilityChange", hasAnyAvailable.value, allChecked.value);
  }

  function chooseRuntime(runtime: AgentRuntime): void {
    if (props.disabled || props.streaming || props.switching) {
      return;
    }
    viewingRuntime.value = runtime;
    if (availability[runtime] === "idle") {
      void loadRuntime(runtime);
    }
  }

  function chooseModel(model: string): void {
    if (props.disabled || props.streaming || props.switching) {
      return;
    }
    const targetRuntime = viewingRuntime.value;
    const option = modelsFor(targetRuntime).find((item) => item.model === model);
    const configuredEffort = agentPrefsFor(targetRuntime)?.modelReasoningEfforts?.[model];
    const reasoningEffort = option
      ? resolveEffectiveReasoningEffort(
          option.supportedReasoningEfforts,
          option.defaultReasoningEffort,
          configuredEffort,
        )
      : "";
    commitSelection({ runtime: targetRuntime, model, reasoningEffort });
    if (!option?.supportedReasoningEfforts?.length) {
      popoverOpen.value = false;
    }
  }

  function chooseEffort(effort: string): void {
    if (props.disabled || props.streaming || props.switching) {
      return;
    }
    const targetRuntime = viewingRuntime.value;
    const model =
      targetRuntime === props.modelValue.runtime && props.modelValue.model
        ? props.modelValue.model
        : (activeModelOption.value?.model ?? "");
    popoverOpen.value = false;
    commitSelection({ runtime: targetRuntime, model, reasoningEffort: effort });
  }

  function handleNavigateSettings(): void {
    popoverOpen.value = false;
    emit("navigateSettings");
  }

  watch(popoverOpen, (open) => {
    if (open) {
      viewingRuntime.value = props.modelValue.runtime;
      void loadRuntime(viewingRuntime.value);
    }
  });

  onMounted(() => {
    void refreshAll(false);
  });

  defineExpose({
    popoverOpen,
    viewingRuntime,
    availability,
    allChecked,
    hasAnyAvailable,
    refreshAll,
    chooseRuntime,
    chooseModel,
    chooseEffort,
  });
</script>

<style scoped>
  .direct-model-picker-trigger.is-unavailable,
  .model-picker-trigger.is-unavailable {
    border-color: hsl(var(--warning) / 0.55);
    color: hsl(var(--warning));
  }
  .direct-picker-runtime-icon,
  .direct-runtime-option-icon,
  .direct-picker-warning-icon {
    flex: none;
    width: 14px;
    height: 14px;
  }
  .direct-picker-warning-icon {
    color: hsl(var(--warning));
  }
  .direct-runtime-options {
    gap: 4px;
  }
  .direct-runtime-choice {
    position: relative;
    gap: 5px;
    padding: 4px 8px;
  }
  .direct-runtime-choice.is-unavailable {
    opacity: 0.65;
  }
  .direct-runtime-status {
    display: inline-flex;
    align-items: center;
  }
  .direct-runtime-dot {
    width: 6px;
    height: 6px;
    border-radius: 999px;
    flex: none;
  }
  .direct-runtime-dot.is-available {
    background: hsl(var(--success));
  }
  .direct-runtime-dot.is-unavailable {
    background: hsl(var(--warning));
  }
  .direct-picker-warning {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    padding: 6px 8px;
    border-radius: var(--radius-sm);
    background: hsl(var(--warning) / 0.1);
    color: hsl(var(--warning));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .direct-picker-loading {
    display: flex;
    align-items: center;
    gap: 8px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .direct-picker-footer {
    display: flex;
    justify-content: flex-end;
  }
  .direct-picker-settings-link {
    padding: 2px 6px;
    border: 0;
    background: transparent;
    color: hsl(var(--primary));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 500;
    text-decoration: underline;
    cursor: pointer;
  }
  @media (max-width: 720px) {
    .direct-model-picker .direct-model-picker-trigger,
    .direct-model-picker .model-picker-trigger.is-unavailable {
      min-height: 44px;
      padding-inline: 10px;
    }
  }
</style>

<style>
  .direct-model-popover {
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  @media (max-width: 720px) {
    .direct-model-picker .direct-model-picker-trigger,
    .direct-model-picker .model-picker-trigger.is-unavailable,
    .direct-model-popover .direct-runtime-choice,
    .direct-model-popover .model-choice {
      min-height: 44px;
      padding-inline: 10px;
    }
  }
</style>
