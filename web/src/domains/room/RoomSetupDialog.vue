<template>
  <AppDialog
    :open="mode !== undefined"
    :title="title"
    :busy="dialogBusy"
    :content-class="mode === 'member' ? 'member-session-dialog' : undefined"
    initial-focus="#setup-name"
    @close="$emit('close')"
  >
    <form class="setup-form" novalidate @submit.prevent="submit">
      <div class="setup-form-content">
        <div class="setup-field">
          <label for="setup-name">
            {{ nameLabel }}
            <span class="required-mark">*</span>
          </label>
          <AppInput
            id="setup-name"
            v-model="name"
            :maxlength="80"
            :disabled="dialogBusy"
            :invalid="!!errors.name"
            :clear-label="t('forms.clearName')"
            :aria-describedby="errors.name ? 'setup-name-error' : undefined"
            autocomplete="off"
          />
          <p v-if="errors.name" id="setup-name-error" class="field-error">
            {{ translateMessage(errors.name) }}
          </p>
        </div>
        <MemberGroupSelect
          v-if="mode === 'member'"
          id="setup-member-group"
          v-model="groupId"
          :label="t('groups.label')"
          :groups="groups ?? []"
          :disabled="saving"
        />
        <div v-if="mode === 'room'" class="setup-field">
          <label for="setup-path"
            >{{ t("setup.workspacePath") }} <span class="required-mark">*</span></label
          >
          <div class="setup-path-row has-action">
            <AppInput
              id="setup-path"
              v-model="workspacePath"
              maxlength="500"
              :disabled="dialogBusy"
              :invalid="!!errors.workspacePath"
              :clear-label="t('setup.clearPath')"
              :aria-describedby="errors.workspacePath ? 'setup-path-error' : undefined"
              placeholder=""
              autocomplete="off"
            />
            <AppButton
              variant="secondary"
              :disabled="dialogBusy"
              :aria-label="t('setup.browsePathLabel')"
              @click="browseWorkspaceDirectory"
            >
              {{ t("setup.browsePath") }}
            </AppButton>
          </div>
          <p v-if="errors.workspacePath" id="setup-path-error" class="field-error">
            {{ translateMessage(errors.workspacePath) }}
          </p>
        </div>
        <div v-if="mode === 'member'" class="setup-field">
          <span id="setup-runtime-label">{{ t("setup.agentRuntime") }}</span>
          <RadioGroupRoot
            v-model="runtime"
            class="member-runtime-options"
            orientation="horizontal"
            aria-labelledby="setup-runtime-label"
            :disabled="saving || newSessionCreated"
          >
            <RadioGroupItem
              v-for="item in AGENT_RUNTIMES"
              :key="item.id"
              :value="item.id"
              class="member-runtime-option"
            >
              <AppIcon :name="item.icon" class="runtime-option-icon" />
              {{ t(item.labelKey) }}
            </RadioGroupItem>
          </RadioGroupRoot>
        </div>
        <TabsRoot
          v-if="mode === 'member'"
          v-model="sessionSource"
          activation-mode="manual"
          class="setup-field"
        >
          <div class="member-session-tabs-bar">
            <TabsList class="member-session-tabs" :aria-label="t('setup.sessionSource')">
              <TabsTrigger value="new" :disabled="saving">{{ t("setup.newSession") }}</TabsTrigger>
              <TabsTrigger value="existing" :disabled="saving">{{
                t("setup.existingSession")
              }}</TabsTrigger>
            </TabsList>
            <AppButton
              v-if="sessionSource === 'existing' && !sessionsLoading"
              variant="plain"
              class="session-reload"
              :disabled="saving"
              @click="$emit('reloadSessions', runtime)"
            >
              {{ t("setup.refreshSessions") }}
            </AppButton>
          </div>
          <TabsContent value="new" class="setup-field">
            <div class="setup-field-heading">
              <span id="setup-model-label">
                {{ t("models.label") }} <span class="required-mark" aria-hidden="true">*</span>
              </span>
              <AppButton
                v-if="!modelsLoading"
                variant="plain"
                class="session-reload"
                :disabled="saving"
                @click="loadModels(true)"
              >
                {{ t("setup.refreshModels") }}
              </AppButton>
            </div>
            <AppLoading v-if="modelsLoading" class="session-state">{{
              t("models.loading")
            }}</AppLoading>
            <p v-else-if="modelsError" class="field-error" role="alert">
              {{ translateMessage(modelsError) }}
            </p>
            <p v-else-if="!models.length" class="session-state">
              {{ t(hasAllowedModelFilter ? "setup.noAllowedModels" : "setup.noModels") }}
            </p>
            <template v-else>
              <AppInput
                v-if="showModelFilter"
                id="setup-model-filter"
                v-model="modelQuery"
                :maxlength="120"
                :disabled="saving || newSessionCreated"
                :placeholder="t('setup.filterModelsPlaceholder')"
                :aria-label="t('setup.filterModels')"
                :clear-label="t('setup.clearModelFilter')"
                autocomplete="off"
                @keydown.enter.prevent
              />
              <RadioGroupRoot
                v-model="model"
                class="session-candidate-list model-candidate-list"
                :disabled="saving || newSessionCreated"
                aria-labelledby="setup-model-label"
                aria-required="true"
                :aria-invalid="!!errors.model"
                :aria-describedby="errors.model ? 'setup-model-error' : undefined"
              >
                <RadioGroupItem
                  v-for="option in filteredModels"
                  :key="option.id"
                  :value="option.model"
                  class="session-candidate session-candidate-choice"
                >
                  <span class="session-candidate-heading">
                    <span class="session-candidate-name" :title="option.displayName">
                      {{ option.displayName }}
                    </span>
                    <span
                      class="session-candidate-meta session-candidate-text model-candidate-code"
                      :title="option.model"
                    >
                      {{ option.model }}
                    </span>
                  </span>
                </RadioGroupItem>
                <p v-if="!filteredModels.length" class="session-candidate session-candidate-meta">
                  {{ t("setup.noMatchingModels") }}
                </p>
              </RadioGroupRoot>
              <div v-if="reasoningEfforts.length" class="setup-field">
                <span id="setup-reasoning-effort-label">
                  {{ t("models.reasoningEffort") }}
                  <span class="required-mark" aria-hidden="true">*</span>
                </span>
                <RadioGroupRoot
                  v-model="reasoningEffort"
                  class="member-runtime-options reasoning-effort-options"
                  orientation="horizontal"
                  aria-labelledby="setup-reasoning-effort-label"
                  aria-required="true"
                  :aria-invalid="!!errors.reasoningEffort"
                  :aria-describedby="
                    errors.reasoningEffort ? 'setup-reasoning-effort-error' : undefined
                  "
                  :disabled="saving || newSessionCreated"
                >
                  <RadioGroupItem
                    v-for="effort in reasoningEfforts"
                    :key="effort"
                    :value="effort"
                    class="member-runtime-option"
                  >
                    {{ reasoningEffortLabel(effort) }}
                  </RadioGroupItem>
                </RadioGroupRoot>
                <p
                  v-if="errors.reasoningEffort"
                  id="setup-reasoning-effort-error"
                  class="field-error"
                >
                  {{ translateMessage(errors.reasoningEffort) }}
                </p>
              </div>
            </template>
            <p v-if="errors.model" id="setup-model-error" class="field-error">
              {{ translateMessage(errors.model) }}
            </p>
          </TabsContent>
          <TabsContent value="existing" class="setup-field">
            <AppLoading v-if="sessionsLoading" class="session-state">{{
              t("setup.loadingSessions")
            }}</AppLoading>
            <p v-else-if="sessionsError" class="field-error" role="alert">
              {{ translateMessage(sessionsError) }}
            </p>
            <template v-else>
              <AppInput
                v-if="showSessionFilter"
                id="setup-session-filter"
                v-model="sessionQuery"
                :maxlength="120"
                :disabled="saving"
                :placeholder="t('setup.filterSessionsPlaceholder')"
                :aria-label="t('setup.filterSessions')"
                :clear-label="t('setup.clearSessionFilter')"
                autocomplete="off"
                @keydown.enter.prevent
              />
              <RadioGroupRoot
                v-model="sessionId"
                class="session-candidate-list"
                :disabled="saving"
                :aria-label="t('setup.existingSession')"
                :aria-invalid="sessionSelectionUnavailable || !!errors.session"
                :aria-describedby="
                  sessionSelectionUnavailable || errors.session ? 'setup-session-error' : undefined
                "
              >
                <AppTooltip
                  v-for="session in filteredAvailableSessions.slice(0, availableLimit)"
                  :key="session.id"
                  :text="`${session.name} · ${t('setup.joinedChannels')} ${joinedChannels(session)}`"
                >
                  <template #content>
                    <div class="session-candidate-tooltip">
                      <div class="session-candidate-tooltip-title">{{ session.name }}</div>
                      <div class="session-candidate-tooltip-meta">
                        {{ t("setup.joinedChannels") }} {{ joinedChannels(session) }}
                      </div>
                    </div>
                  </template>
                  <RadioGroupItem
                    :value="session.id"
                    class="session-candidate session-candidate-choice"
                  >
                    <span class="session-candidate-heading">
                      <span class="session-candidate-name">{{ session.name }}</span>
                      <span class="session-candidate-meta session-candidate-state">{{
                        sessionStatus(session)
                      }}</span>
                    </span>
                  </RadioGroupItem>
                </AppTooltip>
                <div
                  v-if="filteredAvailableSessions.length > availableLimit"
                  class="session-candidate session-candidate-load-more-row"
                >
                  <button
                    type="button"
                    class="session-candidate-load-more"
                    :disabled="saving"
                    @click="availableLimit += SESSION_LIST_PAGE_SIZE"
                  >
                    {{ t("setup.loadMoreSessions") }}
                  </button>
                </div>
                <p
                  v-if="!filteredAvailableSessions.length"
                  class="session-candidate session-candidate-meta"
                >
                  {{
                    t(
                      activeSessionQuery.trim() && availableSessions.length
                        ? "setup.noMatchingSessions"
                        : sessions?.length
                          ? "setup.noAvailable"
                          : "setup.noSessions",
                    )
                  }}
                </p>
              </RadioGroupRoot>
            </template>
            <p
              v-if="sessionSelectionUnavailable || errors.session"
              id="setup-session-error"
              class="field-error"
            >
              {{
                t(
                  sessionSelectionUnavailable
                    ? "validation.sessionUnavailable"
                    : "validation.session",
                )
              }}
            </p>
            <CollapsibleRoot
              v-if="!sessionsLoading && !sessionsError && filteredUnavailableSessions.length"
              v-model:open="unavailableOpen"
              :disabled="saving"
            >
              <CollapsibleTrigger class="session-candidate-toggle">
                <AppIcon name="chevron" />{{ t("setup.unavailableSessions") }}
              </CollapsibleTrigger>
              <CollapsibleContent>
                <ul class="session-candidate-list" :aria-label="t('setup.unavailableSessions')">
                  <li
                    v-for="session in filteredUnavailableSessions.slice(0, unavailableLimit)"
                    :key="session.id"
                    class="session-candidate"
                  >
                    <span class="session-candidate-heading">
                      <span class="session-candidate-name" :title="session.name">{{
                        session.name
                      }}</span>
                      <AppTooltip :text="unavailableReason(session)">
                        <button type="button" class="session-candidate-status">
                          {{ sessionStatus(session) }}
                        </button>
                      </AppTooltip>
                    </span>
                  </li>
                  <li
                    v-if="filteredUnavailableSessions.length > unavailableLimit"
                    class="session-candidate session-candidate-load-more-row"
                  >
                    <button
                      type="button"
                      class="session-candidate-load-more"
                      :disabled="saving"
                      @click="unavailableLimit += SESSION_LIST_PAGE_SIZE"
                    >
                      {{ t("setup.loadMoreSessions") }}
                    </button>
                  </li>
                </ul>
              </CollapsibleContent>
            </CollapsibleRoot>
          </TabsContent>
        </TabsRoot>
        <p v-if="error" class="field-error" role="alert">
          {{ translateMessage(error) }}
        </p>
      </div>
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="dialogBusy" @click="$emit('close')">
          {{ t("common.cancel") }}
        </AppButton>
        <AppButton
          type="submit"
          :loading="saving"
          :loading-label="t('settings.saving')"
          :disabled="submitBlocked || pickingPath"
        >
          {{ submitLabel }}
        </AppButton>
      </footer>
    </form>
  </AppDialog>
  <DirectoryPickerDialog
    :open="directoryPickerOpen"
    :initial-path="workspacePath"
    :quick-paths="quickParentPaths"
    :occupied-paths="occupiedPaths"
    @close="closeDirectoryPicker"
    @select="selectEmbeddedDirectory"
  />
</template>

<script setup lang="ts">
  import {
    CollapsibleContent,
    CollapsibleRoot,
    CollapsibleTrigger,
    RadioGroupItem,
    RadioGroupRoot,
    TabsContent,
    TabsList,
    TabsRoot,
    TabsTrigger,
  } from "reka-ui";
  import { computed, onScopeDispose, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";
  import { translateMessage } from "@/i18n";
  import type { MessageDescriptor } from "@/i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppLoading from "@/components/AppLoading.vue";
  import AppTooltip from "@/components/AppTooltip.vue";
  import DirectoryPickerDialog from "@/domains/room/DirectoryPickerDialog.vue";
  import { useRoomWorkspaceDirectoryPicker } from "@/domains/room/directoryPicker";
  import MemberGroupSelect from "@/domains/room/MemberGroupSelect.vue";
  import { validateMemberName } from "@/domains/room/memberDisplayName";
  import {
    existingSessionStatusKey,
    existingSessionUnavailableReasonKey,
    filterExistingSessions,
    orderExistingSessions,
    partitionExistingSessions,
  } from "@/domains/room/sessionCandidates";
  import {
    createModelFilterStorage,
    createNewSessionSelectionStorage,
    filterSessionModels,
    resolveReasoningEffort,
    resolveSessionModel,
  } from "@/domains/room/useSessionModels";
  import { describeApiError } from "@/services/api";
  import { fetchSessionModels } from "@/services/roomApi";
  import type {
    AgentRuntime,
    CreateRoom,
    MemberGroup,
    NewMember,
    Room,
    SessionCandidate,
    SessionModelOption,
    UpdateRoom,
  } from "@/services/roomApi";
  import { AGENT_RUNTIMES } from "@/services/runtimeRegistry";
  import { usePreferencesStore } from "@/stores/preferences";
  import { useRoomsStore } from "@/stores/rooms";

  import "./member-session.css";

  const props = defineProps<{
    mode: "room" | "member" | undefined;
    room?: Room;
    saving: boolean;
    error: MessageDescriptor | null;
    sessions?: SessionCandidate[];
    groups?: MemberGroup[];
    sessionsLoading?: boolean;
    sessionsError?: MessageDescriptor | null;
    roomId?: string;
    channelId?: string;
    groupId?: string;
    newSessionCreated?: boolean;
  }>();
  const emit = defineEmits<{
    close: [];
    createRoom: [request: CreateRoom];
    updateRoom: [request: UpdateRoom];
    createMember: [request: NewMember];
    reloadSessions: [runtime: AgentRuntime];
  }>();

  const FILTER_VISIBILITY_THRESHOLD = 5;
  const SESSION_LIST_PAGE_SIZE = 5;

  const preferences = usePreferencesStore();
  const roomsStore = useRoomsStore();
  const modelFilterStorage = createModelFilterStorage();
  const newSessionStorage = createNewSessionSelectionStorage();
  const modelCatalogCache = new Map<string, SessionModelOption[]>();
  const name = ref("");
  const runtime = ref<AgentRuntime>(newSessionStorage.load().runtime ?? "codex");
  const hasAllowedModelFilter = computed(
    () => (preferences.agents[runtime.value].models?.length ?? 0) > 0,
  );
  const model = ref("");
  const reasoningEffort = ref("");
  const modelQuery = ref(modelFilterStorage.load());
  const modelCatalog = ref<SessionModelOption[]>();
  const models = computed(() => modelCatalog.value ?? []);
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
  let modelsController: AbortController | null = null;
  let modelsVersion = 0;
  let syncingSelection = false;
  onScopeDispose(() => modelsController?.abort());
  const sessionSource = ref("new");
  const sessionId = ref("");
  const groupId = ref<string | null>(props.groupId ?? null);
  const unavailableOpen = ref(false);
  const workspacePath = ref(props.room?.rawWorkspacePath ?? "");
  const errors = ref<Record<string, MessageDescriptor>>({});
  const { t, te } = useI18n();
  const {
    directoryPickerOpen,
    pickingPath,
    quickParentPaths,
    occupiedPaths,
    browse: browseWorkspaceDirectory,
    selectEmbedded: selectEmbeddedDirectory,
    closeEmbedded: closeDirectoryPicker,
    reset: resetDirectoryPicker,
  } = useRoomWorkspaceDirectoryPicker({
    rooms: () => roomsStore.rooms,
    editingRoom: () => props.room,
    mode: () => props.mode,
    saving: () => props.saving,
    name,
    workspacePath,
    errors,
  });
  const dialogBusy = computed(() => props.saving || pickingPath.value);
  const sessionQuery = ref("");
  const sortedSessions = computed(() =>
    orderExistingSessions((props.sessions ?? []).filter((session) => !session.memberId)),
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
  const availableLimit = ref(SESSION_LIST_PAGE_SIZE);
  const unavailableLimit = ref(SESSION_LIST_PAGE_SIZE);

  function resetSessionLimits(): void {
    availableLimit.value = SESSION_LIST_PAGE_SIZE;
    unavailableLimit.value = SESSION_LIST_PAGE_SIZE;
  }

  function modelCacheKey(targetRuntime: AgentRuntime): string {
    const allowed = preferences.agents[targetRuntime].models ?? [];
    return `${targetRuntime}\0${allowed.join("\0")}`;
  }
  const choosingModel = computed(() => props.mode === "member" && sessionSource.value === "new");
  const sessionSelectionUnavailable = computed(
    () =>
      !!sessionId.value &&
      !props.sessionsLoading &&
      !props.sessionsError &&
      !availableSessions.value.some((session) => session.id === sessionId.value),
  );
  const submitBlocked = computed(() => {
    if (props.mode !== "member") {
      return false;
    }
    return choosingModel.value
      ? modelsLoading.value || !models.value.length
      : props.sessionsLoading ||
          !!props.sessionsError ||
          !availableSessions.value.length ||
          sessionSelectionUnavailable.value;
  });
  const title = computed(() =>
    props.mode === "room"
      ? props.room
        ? t("setup.editRoom")
        : t("setup.createRoom")
      : t("sidebar.addMember"),
  );
  const nameLabel = computed(() =>
    t(props.mode === "room" ? "setup.roomName" : "forms.memberName"),
  );
  const submitLabel = computed(() => {
    if (props.mode === "room") {
      return t(props.room ? "setup.saveName" : "setup.createRoom");
    }
    if (choosingModel.value && props.newSessionCreated) {
      return t("setup.retryAddMember");
    }
    return t(choosingModel.value ? "setup.createSessionAndAdd" : "setup.bindAndAdd");
  });

  function sessionStatus(session: SessionCandidate): string {
    return t(existingSessionStatusKey(session, runtime.value));
  }

  function unavailableReason(session: SessionCandidate): string {
    return t(existingSessionUnavailableReasonKey(session, runtime.value, te));
  }

  function joinedChannels(session: SessionCandidate): string {
    return (
      session.joinedChannels.map((channel) => channel.name).join(", ") ||
      t("setup.noJoinedChannels")
    );
  }

  function reasoningEffortLabel(effort: string): string {
    const key = `models.efforts.${effort}`;
    return te(key) ? t(key) : effort;
  }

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
    const nextModel = resolveSessionModel(
      loaded,
      visibleModels,
      model.value || cachedChoice?.model,
    );
    const matched = loaded.find((option) => option.model === nextModel);
    const nextEffort = resolveReasoningEffort(matched, cachedChoice?.reasoningEffort);
    syncingSelection = true;
    try {
      model.value = nextModel;
      reasoningEffort.value = nextEffort;
    } finally {
      syncingSelection = false;
    }
  }

  watch(
    [
      () => props.mode,
      () => props.channelId,
      () => props.roomId,
      () => props.room?.id,
      () => props.groupId,
    ],
    () => {
      name.value = props.room?.name ?? "";
      const cached = newSessionStorage.load();
      const targetRuntime: AgentRuntime = cached.runtime ?? "codex";
      modelsVersion++;
      modelsController?.abort();
      syncingSelection = true;
      try {
        runtime.value = targetRuntime;
        modelCatalog.value = undefined;
        modelsLoading.value = false;
        modelsError.value = null;
        model.value = "";
        reasoningEffort.value = "";
        sessionSource.value = "new";
        sessionId.value = "";
        sessionQuery.value = "";
        groupId.value = props.groupId ?? null;
        unavailableOpen.value = false;
        resetSessionLimits();
        workspacePath.value = props.room?.rawWorkspacePath ?? "";
        resetDirectoryPicker();
        errors.value = {};
      } finally {
        syncingSelection = false;
      }
      if (props.mode === "member") {
        void loadModels();
      }
    },
  );

  watch(runtime, (nextRuntime) => {
    if (syncingSelection || props.mode !== "member") {
      return;
    }
    persistNewSessionSelection(nextRuntime);
    modelsVersion++;
    modelsController?.abort();
    syncingSelection = true;
    try {
      modelCatalog.value = undefined;
      modelsLoading.value = false;
      model.value = "";
      reasoningEffort.value = "";
      modelsError.value = null;
      sessionId.value = "";
      sessionQuery.value = "";
      unavailableOpen.value = false;
      resetSessionLimits();
      delete errors.value.model;
      delete errors.value.reasoningEffort;
      delete errors.value.session;
    } finally {
      syncingSelection = false;
    }
    emit("reloadSessions", nextRuntime);
    if (choosingModel.value) {
      void loadModels();
    }
  });

  watch(
    () => (preferences.agents[runtime.value].models ?? []).join("\0"),
    () => {
      modelCatalog.value = undefined;
      modelsError.value = null;
      if (choosingModel.value) {
        void loadModels();
      }
    },
  );

  watch(
    choosingModel,
    (enabled) => {
      if (!enabled) {
        return;
      }
      if (modelCatalog.value === undefined && !modelsLoading.value && !modelsError.value) {
        void loadModels();
        return;
      }
      if (!model.value && modelCatalog.value?.length) {
        applyResolvedSelection(runtime.value, modelCatalog.value);
      }
    },
    { immediate: true },
  );

  watch(activeSessionQuery, resetSessionLimits);

  watch(modelQuery, (value) => {
    modelFilterStorage.save(value);
  });

  watch(model, (value) => {
    if (value) {
      delete errors.value.model;
    }
    if (syncingSelection || props.mode !== "member" || !value) {
      return;
    }
    const cachedEffort = newSessionStorage.load().runtimes?.[runtime.value]?.reasoningEffort;
    const nextEffort = resolveReasoningEffort(
      selectedModelOption.value,
      reasoningEffort.value || cachedEffort,
    );
    syncingSelection = true;
    try {
      reasoningEffort.value = nextEffort;
      delete errors.value.reasoningEffort;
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
      delete errors.value.reasoningEffort;
    }
    if (syncingSelection || props.mode !== "member" || !value) {
      return;
    }
    persistNewSessionSelection(runtime.value, {
      model: model.value || undefined,
      reasoningEffort: value,
    });
  });

  watch(sessionId, (selected, previous) => {
    if (props.mode !== "member") {
      return;
    }
    const previousName = props.sessions?.find((session) => session.id === previous)?.name;
    if (selected && (!name.value || name.value === previousName)) {
      name.value =
        props.sessions?.find((session) => session.id === selected)?.name.slice(0, 80) ?? "";
    }
    if (selected) {
      delete errors.value.session;
    }
  });
  watch(name, (value) => {
    if (props.mode === "member") {
      if (!validateMemberName(value)) {
        delete errors.value.name;
      }
    } else if (value.trim()) {
      delete errors.value.name;
    }
  });
  watch(workspacePath, (value) => {
    if (value.trim()) {
      delete errors.value.workspacePath;
    }
  });

  async function loadModels(force = false): Promise<void> {
    if (!choosingModel.value) {
      return;
    }
    const targetRuntime = runtime.value;
    const cacheKey = modelCacheKey(targetRuntime);
    const version = ++modelsVersion;
    modelsController?.abort();
    modelsError.value = null;
    if (!force) {
      const cached = modelCatalogCache.get(cacheKey);
      if (cached !== undefined) {
        modelsLoading.value = false;
        modelCatalog.value = cached;
        applyResolvedSelection(targetRuntime, cached);
        return;
      }
    }
    const controller = new AbortController();
    modelsController = controller;
    modelsLoading.value = true;
    try {
      const loaded = await fetchSessionModels(controller.signal, targetRuntime);
      if (!controller.signal.aborted) {
        modelCatalogCache.set(cacheKey, loaded);
      }
      if (version !== modelsVersion) {
        return;
      }
      modelCatalog.value = loaded;
      applyResolvedSelection(targetRuntime, loaded);
    } catch (caught) {
      if (version === modelsVersion && !controller.signal.aborted) {
        modelsError.value = describeApiError(caught, "errors.session_model_unavailable");
      }
    } finally {
      if (version === modelsVersion) {
        modelsLoading.value = false;
      }
    }
  }

  function submit(): void {
    if (!props.mode || props.saving || pickingPath.value || submitBlocked.value) {
      return;
    }
    errors.value = {};
    if (props.mode === "member") {
      const nameError = validateMemberName(name.value);
      if (nameError) {
        errors.value.name = nameError;
      }
    } else if (!name.value.trim()) {
      errors.value.name = { key: "validation.name" };
    }
    if (props.mode === "room") {
      if (!workspacePath.value.trim()) {
        errors.value.workspacePath = { key: "validation.path" };
      } else if (!/^([a-zA-Z]:[\\/]|\/|\\\\)/.test(workspacePath.value.trim())) {
        errors.value.workspacePath = { key: "validation.absolutePath" };
      }
    }
    if (choosingModel.value && !models.value.some((option) => option.model === model.value)) {
      errors.value.model = { key: "validation.model" };
    }
    if (
      choosingModel.value &&
      reasoningEfforts.value.length > 0 &&
      !reasoningEfforts.value.includes(reasoningEffort.value)
    ) {
      errors.value.reasoningEffort = { key: "validation.reasoningEffort" };
    }
    if (props.mode === "member" && !choosingModel.value && !sessionId.value) {
      errors.value.session = { key: "validation.session" };
    }
    const invalidGroup =
      groupId.value !== null && !props.groups?.some(({ id }) => id === groupId.value);
    if (Object.keys(errors.value).length || (props.mode === "member" && invalidGroup)) {
      return;
    }
    if (props.mode === "room" && props.room) {
      emit("updateRoom", { name: name.value.trim(), workspacePath: workspacePath.value });
    } else if (props.mode === "room") {
      emit("createRoom", { name: name.value.trim(), workspacePath: workspacePath.value });
    }
    if (props.mode === "member") {
      if (choosingModel.value) {
        persistNewSessionSelection(runtime.value, {
          model: model.value,
          reasoningEffort: reasoningEffort.value || undefined,
        });
      }
      const session = choosingModel.value
        ? {
            kind: "new" as const,
            model: model.value,
            runtime: runtime.value,
            ...(reasoningEffort.value ? { reasoningEffort: reasoningEffort.value } : {}),
          }
        : { kind: "existing" as const, id: sessionId.value, runtime: runtime.value };
      emit("createMember", { name: name.value.trim(), session, groupId: groupId.value });
    }
  }
</script>

<style scoped>
  .setup-path-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    align-items: center;
  }

  .setup-path-row.has-action {
    grid-template-columns: minmax(0, 1fr) auto;
    column-gap: 8px;
  }
</style>
