<template>
  <AppDialog
    :open="mode !== undefined"
    :title="title"
    :busy="saving"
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
            :disabled="saving"
            :invalid="!!errors.name"
            :clear-label="t('forms.clearName')"
            aria-describedby="setup-name-error"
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
          <AppInput
            id="setup-path"
            v-model="workspacePath"
            maxlength="500"
            :disabled="saving"
            :invalid="!!errors.workspacePath"
            :clear-label="t('setup.clearPath')"
            aria-describedby="setup-path-error"
            placeholder=""
            autocomplete="off"
          />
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
            <RadioGroupItem value="codex" class="member-runtime-option">
              {{ t("setup.runtimeCodex") }}
            </RadioGroupItem>
            <RadioGroupItem value="antigravity" class="member-runtime-option">
              {{ t("setup.runtimeAntigravity") }}
            </RadioGroupItem>
          </RadioGroupRoot>
        </div>
        <TabsRoot
          v-if="mode === 'member'"
          v-model="sessionSource"
          activation-mode="manual"
          class="setup-field"
        >
          <TabsList class="member-session-tabs" :aria-label="t('setup.sessionSource')">
            <TabsTrigger value="new" :disabled="saving">{{ t("setup.newSession") }}</TabsTrigger>
            <TabsTrigger value="existing" :disabled="saving">{{
              t("setup.existingSession")
            }}</TabsTrigger>
          </TabsList>
          <TabsContent value="new" class="setup-field">
            <div class="setup-field-heading">
              <span id="setup-model-label">
                {{ t("models.label") }} <span class="required-mark" aria-hidden="true">*</span>
              </span>
              <AppButton
                v-if="modelsError || (!modelsLoading && !models.length)"
                variant="plain"
                class="session-reload"
                :disabled="saving"
                @click="loadModels"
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
            <p v-else-if="!models.length" class="session-state">{{ t("setup.noModels") }}</p>
            <template v-else>
              <AppInput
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
            </template>
            <p v-if="errors.model" id="setup-model-error" class="field-error">
              {{ translateMessage(errors.model) }}
            </p>
          </TabsContent>
          <TabsContent value="existing" class="setup-field">
            <AppButton
              v-if="!sessionsLoading"
              variant="plain"
              class="session-reload justify-self-end"
              :disabled="saving"
              @click="$emit('reloadSessions', runtime)"
            >
              {{ t("setup.refreshSessions") }}
            </AppButton>
            <AppLoading v-if="sessionsLoading" class="session-state">{{
              t("setup.loadingSessions")
            }}</AppLoading>
            <p v-else-if="sessionsError" class="field-error" role="alert">
              {{ translateMessage(sessionsError) }}
            </p>
            <RadioGroupRoot
              v-else
              v-model="sessionId"
              class="session-candidate-list"
              :disabled="saving"
              :aria-label="t('setup.existingSession')"
              :aria-invalid="sessionSelectionUnavailable || !!errors.session"
              :aria-describedby="
                sessionSelectionUnavailable || errors.session ? 'setup-session-error' : undefined
              "
            >
              <RadioGroupItem
                v-for="session in availableSessions"
                :key="session.id"
                :value="session.id"
                class="session-candidate session-candidate-choice"
              >
                <span class="session-candidate-heading">
                  <span class="session-candidate-name" :title="session.name">{{
                    session.name
                  }}</span>
                  <span class="session-candidate-meta">{{ sessionStatus(session) }}</span>
                </span>
                <span
                  class="session-candidate-meta session-candidate-text"
                  :title="joinedChannels(session)"
                >
                  {{ t("setup.joinedChannels") }} {{ joinedChannels(session) }}
                </span>
              </RadioGroupItem>
              <p v-if="!availableSessions.length" class="session-candidate session-candidate-meta">
                {{ t(sessions?.length ? "setup.noAvailable" : "setup.noSessions") }}
              </p>
            </RadioGroupRoot>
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
              v-if="!sessionsLoading && !sessionsError && unavailableSessions.length"
              v-model:open="unavailableOpen"
              :disabled="saving"
            >
              <CollapsibleTrigger class="session-candidate-toggle">
                <AppIcon name="chevron" />{{ t("setup.unavailableSessions") }}
              </CollapsibleTrigger>
              <CollapsibleContent>
                <ul class="session-candidate-list" :aria-label="t('setup.unavailableSessions')">
                  <li
                    v-for="session in unavailableSessions"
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
        <AppButton variant="secondary" :disabled="saving" @click="$emit('close')">
          {{ t("common.cancel") }}
        </AppButton>
        <AppButton
          type="submit"
          :loading="saving"
          :loading-label="t('settings.saving')"
          :disabled="submitBlocked"
        >
          {{ submitLabel }}
        </AppButton>
      </footer>
    </form>
  </AppDialog>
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
  import MemberGroupSelect from "@/domains/room/MemberGroupSelect.vue";
  import { createModelFilterStorage, filterSessionModels } from "@/domains/room/useSessionModels";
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

  const modelFilterStorage = createModelFilterStorage();
  const name = ref("");
  const runtime = ref<AgentRuntime>("codex");
  const model = ref("");
  const modelQuery = ref(modelFilterStorage.load());
  const modelCatalog = ref<SessionModelOption[]>();
  const models = computed(() => modelCatalog.value ?? []);
  const filteredModels = computed(() => filterSessionModels(models.value, modelQuery.value));
  const modelsLoading = ref(false);
  const modelsError = ref<MessageDescriptor | null>(null);
  let modelsController: AbortController | null = null;
  let modelsVersion = 0;
  onScopeDispose(() => modelsController?.abort());
  const sessionSource = ref("new");
  const sessionId = ref("");
  const groupId = ref<string | null>(props.groupId ?? null);
  const unavailableOpen = ref(false);
  const workspacePath = ref(props.room?.rawWorkspacePath ?? "");
  const errors = ref<Record<string, MessageDescriptor>>({});
  const { t, te } = useI18n();
  const sortedSessions = computed(() =>
    (props.sessions ?? [])
      .filter((session) => !session.memberId)
      .sort((left, right) => right.id.localeCompare(left.id)),
  );
  const availableSessions = computed(() =>
    sortedSessions.value.filter((session) => session.usable),
  );
  const unavailableSessions = computed(() =>
    sortedSessions.value.filter((session) => !session.usable),
  );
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
    if (session.archived) {
      return t("session.archived");
    }
    if (!session.usable) {
      if (session.unavailableReasonCode === "session_not_connected") {
        return t("session.notConnected");
      }
      if (session.unavailableReasonCode === "session_error") {
        return t("session.error");
      }
      return t("session.unavailable");
    }
    return t(session.presence === "busy" ? "session.busy" : "session.idle");
  }

  function unavailableReason(session: SessionCandidate): string {
    const key = `session.${session.unavailableReasonCode}`;
    if (session.unavailableReasonCode && te(key)) {
      return t(key);
    }
    return t("session.unavailableReason");
  }

  function joinedChannels(session: SessionCandidate): string {
    return (
      session.joinedChannels.map((channel) => channel.name).join(", ") ||
      t("setup.noJoinedChannels")
    );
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
      const runtimeChanged = runtime.value !== "codex";
      runtime.value = "codex";
      if (runtimeChanged) {
        modelCatalog.value = undefined;
        modelsError.value = null;
      }
      model.value = filteredModels.value[0]?.model ?? modelCatalog.value?.[0]?.model ?? "";
      sessionSource.value = "new";
      sessionId.value = "";
      groupId.value = props.groupId ?? null;
      unavailableOpen.value = false;
      workspacePath.value = props.room?.rawWorkspacePath ?? "";
      errors.value = {};
      if (props.mode === "member" && modelCatalog.value === undefined) {
        void loadModels();
      }
    },
  );

  watch(runtime, (nextRuntime) => {
    if (props.mode !== "member") {
      return;
    }
    modelsController?.abort();
    modelCatalog.value = undefined;
    model.value = "";
    modelsError.value = null;
    sessionId.value = "";
    unavailableOpen.value = false;
    delete errors.value.model;
    delete errors.value.session;
    emit("reloadSessions", nextRuntime);
    if (choosingModel.value) {
      void loadModels();
    }
  });

  watch(
    choosingModel,
    (enabled) => {
      if (!enabled) {
        return;
      }
      if (modelCatalog.value === undefined && !modelsError.value) {
        void loadModels();
        return;
      }
      if (!model.value && modelCatalog.value?.[0]) {
        model.value = filteredModels.value[0]?.model ?? modelCatalog.value[0].model;
      }
    },
    { immediate: true },
  );

  watch(modelQuery, (value) => {
    modelFilterStorage.save(value);
  });

  watch(model, (value) => {
    if (value) {
      delete errors.value.model;
    }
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
    if (value.trim()) {
      delete errors.value.name;
    }
  });
  watch(workspacePath, (value) => {
    if (value.trim()) {
      delete errors.value.workspacePath;
    }
  });

  async function loadModels(): Promise<void> {
    if (!choosingModel.value) {
      return;
    }
    const targetRuntime = runtime.value;
    const version = ++modelsVersion;
    modelsController?.abort();
    const controller = new AbortController();
    modelsController = controller;
    modelsError.value = null;
    modelsLoading.value = true;
    try {
      const loaded = await fetchSessionModels(controller.signal, targetRuntime);
      if (version !== modelsVersion) {
        return;
      }
      modelCatalog.value = loaded;
      if (!model.value && loaded[0]) {
        model.value = filteredModels.value[0]?.model ?? loaded[0].model;
      }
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
    if (!props.mode || props.saving || submitBlocked.value) {
      return;
    }
    errors.value = {};
    if (!name.value.trim()) {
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
      const session = choosingModel.value
        ? { kind: "new" as const, model: model.value, runtime: runtime.value }
        : { kind: "existing" as const, id: sessionId.value, runtime: runtime.value };
      emit("createMember", { name: name.value.trim(), session, groupId: groupId.value });
    }
  }
</script>
