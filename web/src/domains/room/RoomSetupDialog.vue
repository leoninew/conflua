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
            >{{ t("setup.workspacePath") }}
            <span v-if="!isEditingDirectRoom" class="required-mark">*</span></label
          >
          <div class="setup-path-row" :class="{ 'has-action': !isEditingDirectRoom }">
            <AppInput
              id="setup-path"
              v-model="workspacePath"
              maxlength="500"
              :disabled="dialogBusy"
              :readonly="isEditingDirectRoom"
              :clearable="!isEditingDirectRoom"
              :invalid="!!errors.workspacePath"
              :clear-label="t('setup.clearPath')"
              :aria-describedby="
                isEditingDirectRoom
                  ? 'setup-path-locked-hint'
                  : errors.workspacePath
                    ? 'setup-path-error'
                    : undefined
              "
              placeholder=""
              autocomplete="off"
            />
            <AppButton
              v-if="!isEditingDirectRoom"
              variant="secondary"
              :disabled="dialogBusy"
              :aria-label="t('setup.browsePathLabel')"
              @click="browseWorkspaceDirectory"
            >
              {{ t("setup.browsePath") }}
            </AppButton>
          </div>
          <p v-if="isEditingDirectRoom" id="setup-path-locked-hint" class="setup-path-hint">
            {{ t("setup.directRoomPathLocked") }}
          </p>
          <p v-else-if="errors.workspacePath" id="setup-path-error" class="field-error">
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
          <MemberNewSessionTab
            :saving="saving"
            :new-session-created="newSessionCreated"
            :models="models"
            :filtered-models="filteredModels"
            :show-model-filter="showModelFilter"
            :has-allowed-model-filter="hasAllowedModelFilter"
            :models-loading="modelsLoading"
            :models-error="modelsError"
            :model-query="modelQuery"
            :model="model"
            :reasoning-efforts="reasoningEfforts"
            :reasoning-effort="reasoningEffort"
            :model-error="errors.model"
            :reasoning-effort-error="errors.reasoningEffort"
            @refresh-models="loadModels(true)"
            @update:model-query="modelQuery = $event"
            @update:model="model = $event"
            @update:reasoning-effort="reasoningEffort = $event"
          />
          <MemberExistingSessionTab
            :saving="saving"
            :runtime="runtime"
            :sessions-loading="sessionsLoading"
            :sessions-error="sessionsError"
            :has-any-sessions="Boolean(sessions?.length)"
            :available-sessions="availableSessions"
            :filtered-available-sessions="filteredAvailableSessions"
            :filtered-unavailable-sessions="filteredUnavailableSessions"
            :show-session-filter="showSessionFilter"
            :active-session-query="activeSessionQuery"
            :session-query="sessionQuery"
            :session-id="sessionId"
            :session-selection-unavailable="sessionSelectionUnavailable"
            :session-error="errors.session"
            :unavailable-open="unavailableOpen"
            :external-session="externalSession"
            @update:session-query="sessionQuery = $event"
            @update:session-id="sessionId = $event"
            @update:unavailable-open="unavailableOpen = $event"
            @update:external-session="externalSession = $event"
          />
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
  import { RadioGroupItem, RadioGroupRoot, TabsList, TabsRoot, TabsTrigger } from "reka-ui";
  import { computed, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";
  import { translateMessage } from "@/i18n";
  import type { MessageDescriptor } from "@/i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import DirectoryPickerDialog from "@/domains/room/DirectoryPickerDialog.vue";
  import { useRoomWorkspaceDirectoryPicker } from "@/domains/room/directoryPicker";
  import MemberExistingSessionTab from "@/domains/room/MemberExistingSessionTab.vue";
  import MemberGroupSelect from "@/domains/room/MemberGroupSelect.vue";
  import MemberNewSessionTab from "@/domains/room/MemberNewSessionTab.vue";
  import { validateMemberName } from "@/domains/room/memberDisplayName";
  import { isDirectRoom, projectDisplayPath } from "@/domains/room/projectDisplay";
  import { useRoomSetupMemberState } from "@/domains/room/useRoomSetupMemberState";
  import type {
    AgentRuntime,
    CreateRoom,
    MemberGroup,
    NewMember,
    Room,
    SessionCandidate,
    UpdateRoom,
  } from "@/services/roomApi";
  import { AGENT_RUNTIMES } from "@/services/runtimeRegistry";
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

  const roomsStore = useRoomsStore();
  const name = ref("");
  const groupId = ref<string | null>(props.groupId ?? null);
  const workspacePath = ref(projectDisplayPath(props.room));
  const errors = ref<Record<string, MessageDescriptor>>({});
  const { t } = useI18n();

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

  const {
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
  } = useRoomSetupMemberState({
    mode: () => props.mode,
    sessions: () => props.sessions,
    sessionsLoading: () => props.sessionsLoading,
    sessionsError: () => props.sessionsError,
    name,
    errors,
    onReloadSessions: (nextRuntime) => emit("reloadSessions", nextRuntime),
  });

  const dialogBusy = computed(() => props.saving || pickingPath.value);
  const isEditingDirectRoom = computed(
    () => props.mode === "room" && Boolean(props.room) && isDirectRoom(props.room),
  );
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
      groupId.value = props.groupId ?? null;
      workspacePath.value = projectDisplayPath(props.room);
      resetDirectoryPicker();
      errors.value = {};
      resetForContext();
      if (props.mode === "member") {
        void loadModels();
      }
    },
  );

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
    if (props.mode === "room" && !isEditingDirectRoom.value) {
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
      emit(
        "updateRoom",
        isEditingDirectRoom.value
          ? { name: name.value.trim() }
          : { name: name.value.trim(), workspacePath: workspacePath.value },
      );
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
        : {
            kind: "existing" as const,
            id: sessionId.value,
            runtime: runtime.value,
            ...(externalSession.value ? { hostingMode: "external" as const } : {}),
          };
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

  .setup-path-hint {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
  }
</style>
