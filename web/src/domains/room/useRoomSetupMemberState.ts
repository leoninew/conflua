import { computed, onScopeDispose, ref, watch, type Ref } from "vue";

import {
  filterExistingSessions,
  orderExistingSessions,
  partitionExistingSessions,
} from "@/domains/room/sessionCandidates";
import {
  resolveEffectiveDefaultModel,
  resolveEffectiveReasoningEffort,
} from "@/domains/settings/agentModels";
import {
  createModelFilterStorage,
  createNewSessionSelectionStorage,
  filterSessionModels,
  resolveSessionModel,
} from "@/domains/room/useSessionModels";
import type { MessageDescriptor } from "@/i18n";
import { ApiClientError, describeApiError } from "@/services/api";
import type { AgentRuntime, SessionCandidate, SessionModelOption } from "@/services/roomApi";
import { usePreferencesStore } from "@/stores/preferences";
import { filterAllowedSessionModels, useRuntimeModelsStore } from "@/stores/runtimeModels";

const FILTER_VISIBILITY_THRESHOLD = 5;

export type RoomSetupMemberStateOptions = {
  mode: () => "room" | "member" | undefined;
  sessions: () => SessionCandidate[] | undefined;
  sessionsLoading: () => boolean | undefined;
  sessionsError: () => MessageDescriptor | null | undefined;
  name: Ref<string>;
  errors: Ref<Record<string, MessageDescriptor>>;
  onReloadSessions: (runtime: AgentRuntime) => void;
};

export function useRoomSetupMemberState(options: RoomSetupMemberStateOptions) {
  const preferences = usePreferencesStore();
  const runtimeModels = useRuntimeModelsStore();
  const modelFilterStorage = createModelFilterStorage();
  const newSessionStorage = createNewSessionSelectionStorage();

  const runtime = ref<AgentRuntime>(newSessionStorage.load().runtime ?? "codex");
  const hasAllowedModelFilter = computed(
    () => (preferences.agents[runtime.value].models?.length ?? 0) > 0,
  );
  const model = ref("");
  const reasoningEffort = ref("");
  const modelQuery = ref(modelFilterStorage.load());
  const allRuntimeModels = ref<SessionModelOption[]>();
  const models = computed(() =>
    allRuntimeModels.value
      ? filterAllowedSessionModels(
          allRuntimeModels.value,
          preferences.agents[runtime.value].models ?? [],
        )
      : [],
  );
  const showModelFilter = computed(() => models.value.length > FILTER_VISIBILITY_THRESHOLD);
  const filteredModels = computed(() =>
    showModelFilter.value ? filterSessionModels(models.value, modelQuery.value) : models.value,
  );
  const selectedModelOption = computed(() =>
    models.value.find((option) => option.model === model.value),
  );
  const reasoningEfforts = computed(
    () => selectedModelOption.value?.supportedReasoningEfforts ?? [],
  );
  const modelsLoading = ref(false);
  const modelsError = ref<MessageDescriptor | null>(null);
  let modelsVersion = 0;
  let syncingSelection = false;
  let disposed = false;
  onScopeDispose(() => {
    disposed = true;
  });

  const sessionSource = ref("new");
  const sessionId = ref("");
  const sessionQuery = ref("");
  const unavailableOpen = ref(false);
  const externalSession = ref(false);

  const sortedSessions = computed(() =>
    orderExistingSessions((options.sessions() ?? []).filter((session) => !session.memberId)),
  );
  const partitionedSessions = computed(() =>
    partitionExistingSessions(sortedSessions.value, runtime.value),
  );
  const availableSessions = computed(() => partitionedSessions.value.available);
  const unavailableSessions = computed(() => partitionedSessions.value.unavailable);
  const showSessionFilter = computed(
    () => availableSessions.value.length > FILTER_VISIBILITY_THRESHOLD,
  );
  const activeSessionQuery = computed(() => (showSessionFilter.value ? sessionQuery.value : ""));
  const filteredAvailableSessions = computed(() =>
    activeSessionQuery.value
      ? filterExistingSessions(availableSessions.value, activeSessionQuery.value)
      : availableSessions.value,
  );
  const filteredUnavailableSessions = computed(() =>
    activeSessionQuery.value
      ? filterExistingSessions(unavailableSessions.value, activeSessionQuery.value)
      : unavailableSessions.value,
  );

  const choosingModel = computed(
    () => options.mode() === "member" && sessionSource.value === "new",
  );
  const sessionSelectionUnavailable = computed(
    () =>
      !!sessionId.value &&
      !options.sessionsLoading() &&
      !options.sessionsError() &&
      !availableSessions.value.some((session) => session.id === sessionId.value),
  );
  const submitBlocked = computed(() => {
    if (options.mode() !== "member") {
      return false;
    }
    return choosingModel.value
      ? modelsLoading.value || !models.value.length
      : Boolean(options.sessionsLoading()) ||
          !!options.sessionsError() ||
          !availableSessions.value.length ||
          sessionSelectionUnavailable.value;
  });

  function persistNewSessionSelection(
    targetRuntime: AgentRuntime,
    choice?: { model?: string; reasoningEffort?: string },
  ): void {
    const current = newSessionStorage.load();
    const previousChoice = current.runtimes?.[targetRuntime];
    const nextChoice = choice
      ? {
          model: choice.model ?? previousChoice?.model,
          reasoningEffort:
            choice.reasoningEffort !== undefined
              ? choice.reasoningEffort
              : previousChoice?.reasoningEffort,
        }
      : previousChoice;
    newSessionStorage.save({
      runtime: targetRuntime,
      runtimes: {
        ...current.runtimes,
        ...(nextChoice ? { [targetRuntime]: nextChoice } : {}),
      },
    });
  }

  function applyResolvedSelection(targetRuntime: AgentRuntime, loaded: SessionModelOption[]): void {
    const cachedChoice = newSessionStorage.load().runtimes?.[targetRuntime];
    const visibleModels =
      loaded.length > FILTER_VISIBILITY_THRESHOLD
        ? filterSessionModels(loaded, modelQuery.value)
        : loaded;
    const configuredDefault = preferences.agents[targetRuntime].defaultModel ?? "";
    const effectiveDefault = resolveEffectiveDefaultModel(
      loaded.map((option) => option.model),
      configuredDefault,
    );
    const preferredModel = [model.value, effectiveDefault, cachedChoice?.model].find(
      (candidate) => candidate && loaded.some((option) => option.model === candidate),
    );
    const nextModel = resolveSessionModel(loaded, visibleModels, preferredModel);
    const matched = loaded.find((option) => option.model === nextModel);
    const configuredEffort = preferences.agents[targetRuntime].modelReasoningEfforts?.[nextModel];
    const nextEffort = resolveEffectiveReasoningEffort(
      matched?.supportedReasoningEfforts,
      matched?.defaultReasoningEffort,
      configuredEffort,
    );
    syncingSelection = true;
    try {
      model.value = nextModel;
      reasoningEffort.value = nextEffort;
    } finally {
      syncingSelection = false;
    }
  }

  function resetForContext(): void {
    const cached = newSessionStorage.load();
    const targetRuntime: AgentRuntime = cached.runtime ?? "codex";
    modelsVersion++;
    syncingSelection = true;
    try {
      runtime.value = targetRuntime;
      allRuntimeModels.value = undefined;
      modelsLoading.value = false;
      modelsError.value = null;
      model.value = "";
      reasoningEffort.value = "";
      sessionSource.value = "new";
      sessionId.value = "";
      sessionQuery.value = "";
      unavailableOpen.value = false;
      externalSession.value = false;
    } finally {
      syncingSelection = false;
    }
  }

  async function loadModels(force = false): Promise<void> {
    if (!choosingModel.value) {
      return;
    }
    const targetRuntime = runtime.value;
    const version = ++modelsVersion;
    modelsError.value = null;
    if (!force) {
      const cached = runtimeModels.getCached(targetRuntime);
      if (cached !== undefined) {
        modelsLoading.value = false;
        allRuntimeModels.value = cached;
        applyResolvedSelection(targetRuntime, models.value);
        return;
      }
    }
    modelsLoading.value = true;
    try {
      const loaded = force
        ? (
            await Promise.all([
              runtimeModels.load(targetRuntime, { force: true }),
              preferences.load(),
            ])
          )[0]
        : await runtimeModels.load(targetRuntime);
      if (disposed || version !== modelsVersion) {
        return;
      }
      allRuntimeModels.value = loaded;
      applyResolvedSelection(targetRuntime, models.value);
    } catch (caught) {
      if (
        !disposed &&
        version === modelsVersion &&
        !(caught instanceof ApiClientError && caught.kind === "canceled")
      ) {
        modelsError.value = describeApiError(caught, "errors.session_model_unavailable");
      }
    } finally {
      if (!disposed && version === modelsVersion) {
        modelsLoading.value = false;
      }
    }
  }

  watch(runtime, (nextRuntime) => {
    if (syncingSelection || options.mode() !== "member") {
      return;
    }
    persistNewSessionSelection(nextRuntime);
    modelsVersion++;
    syncingSelection = true;
    try {
      allRuntimeModels.value = undefined;
      modelsLoading.value = false;
      model.value = "";
      reasoningEffort.value = "";
      modelsError.value = null;
      sessionId.value = "";
      sessionQuery.value = "";
      unavailableOpen.value = false;
      externalSession.value = false;
      delete options.errors.value.model;
      delete options.errors.value.reasoningEffort;
      delete options.errors.value.session;
    } finally {
      syncingSelection = false;
    }
    options.onReloadSessions(nextRuntime);
    if (choosingModel.value) {
      void loadModels();
    }
  });

  watch(
    [
      () => (preferences.agents[runtime.value].models ?? []).join("\0"),
      () => preferences.agents[runtime.value].defaultModel ?? "",
      () => JSON.stringify(preferences.agents[runtime.value].modelReasoningEfforts ?? {}),
    ],
    () => {
      if (allRuntimeModels.value !== undefined && choosingModel.value) {
        applyResolvedSelection(runtime.value, models.value);
      }
    },
  );

  watch(
    choosingModel,
    (enabled) => {
      if (!enabled) {
        return;
      }
      if (allRuntimeModels.value === undefined && !modelsLoading.value && !modelsError.value) {
        void loadModels();
        return;
      }
      if (!model.value && models.value.length) {
        applyResolvedSelection(runtime.value, models.value);
      }
    },
    { immediate: true },
  );

  watch(modelQuery, (value) => {
    modelFilterStorage.save(value);
  });

  watch(model, (value) => {
    if (value) {
      delete options.errors.value.model;
    }
    if (syncingSelection || options.mode() !== "member" || !value) {
      return;
    }
    const configuredEffort = preferences.agents[runtime.value].modelReasoningEfforts?.[value];
    const nextEffort = resolveEffectiveReasoningEffort(
      selectedModelOption.value?.supportedReasoningEfforts,
      selectedModelOption.value?.defaultReasoningEffort,
      configuredEffort,
    );
    syncingSelection = true;
    try {
      reasoningEffort.value = nextEffort;
      delete options.errors.value.reasoningEffort;
    } finally {
      syncingSelection = false;
    }
    persistNewSessionSelection(runtime.value, {
      model: value,
      reasoningEffort: nextEffort || undefined,
    });
  });

  watch(reasoningEffort, (value) => {
    if (value) {
      delete options.errors.value.reasoningEffort;
    }
    if (syncingSelection || options.mode() !== "member" || !value) {
      return;
    }
    persistNewSessionSelection(runtime.value, {
      model: model.value || undefined,
      reasoningEffort: value,
    });
  });

  watch(sessionId, (selected, previous) => {
    if (options.mode() !== "member") {
      return;
    }
    const sessions = options.sessions();
    const previousName = sessions?.find((session) => session.id === previous)?.name;
    if (selected && (!options.name.value || options.name.value === previousName)) {
      options.name.value =
        sessions?.find((session) => session.id === selected)?.name.slice(0, 80) ?? "";
    }
    if (selected) {
      delete options.errors.value.session;
    }
  });

  return {
    runtime,
    hasAllowedModelFilter,
    model,
    reasoningEffort,
    modelQuery,
    models,
    showModelFilter,
    filteredModels,
    reasoningEfforts,
    modelsLoading,
    modelsError,
    sessionSource,
    sessionId,
    sessionQuery,
    unavailableOpen,
    externalSession,
    availableSessions,
    showSessionFilter,
    activeSessionQuery,
    filteredAvailableSessions,
    filteredUnavailableSessions,
    choosingModel,
    sessionSelectionUnavailable,
    submitBlocked,
    persistNewSessionSelection,
    resetForContext,
    loadModels,
  };
}
