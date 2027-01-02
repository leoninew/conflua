<template>
  <div class="direct-chat-stage" :class="{ 'is-compact': compact }" data-testid="direct-chat-stage">
    <div v-if="$slots['header-extra']" class="direct-stage-header-extra">
      <slot name="header-extra" />
    </div>

    <MessageTimeline
      ref="timelineRef"
      direct-mode
      :show-direct-filter-action="!compact"
      :has-after-messages="Boolean(activeTurn || showOutcome)"
      :readonly="readonly"
      :channel-id="channelId"
      :channels="channels"
      :channel-key="effectiveChannelKey"
      :messages="mutableMessages"
      :members="mutableMembers"
      :sessions="sessions"
      :skill-descriptions="effectiveSkillDescriptions"
      :selected-message-id="selectedMessageId"
      :jump-target-message-id="jumpTargetMessageId"
      :highlight-keyword="highlightKeyword"
      :loading="effectiveLoading"
      :skeleton-visible="skeletonVisible"
      :refreshing="refreshing"
      :searching="searching"
      :unavailable="unavailable"
      :has-more="hasMore"
      :has-newer="hasNewer"
      :loading-older="loadingOlder"
      :loading-newer="loadingNewer"
      :busy="busy || isSending"
      :workspace-links-enabled="workspaceLinksEnabled"
      :workspace-image-context="workspaceImageContext"
      :can-open-local-actions="canOpenLocalActions"
      @load-older="emit('loadOlder')"
      @load-newer="emit('loadNewer')"
      @latest="emit('latest')"
      @select="emit('select', $event)"
      @reply="emit('replyMessage', $event)"
      @copy-link="emit('copyLink', $event)"
      @reference="emit('reference', $event)"
      @view-message-details="emit('openMessageDetails', $event)"
      @export-message="emit('exportMessage', $event)"
      @delete-message="emit('deleteMessage', $event)"
      @open-activity="handleTimelineOpenActivity"
      @filter-member-messages="emit('filterMemberMessages', $event)"
      @open-workspace-file="emit('openWorkspaceFile', $event)"
      @open-workspace-file-external="emit('openWorkspaceFileExternal', $event)"
      @select-channel="emit('selectChannel', $event)"
    >
      <template #empty>
        <div class="direct-empty-state" data-testid="direct-empty-state">
          <AppIcon name="chat" class="direct-empty-icon" />
          <p class="direct-empty-title">{{ t("direct.emptyTitle") }}</p>
          <p class="direct-empty-hint">{{ t("direct.emptyHint") }}</p>
        </div>
      </template>

      <template #after-messages>
        <DirectStreamingRow
          :active-turn="activeTurn"
          :last-outcome="lastOutcome"
          :can-retry="Boolean(lastFailedText)"
          :interrupting="isInterrupting"
          :compact="compact"
          @interrupt="handleInterrupt"
          @retry="handleRetryLast"
          @dismiss-outcome="directChatStore.clearOutcome(channelId)"
          @open-activity="handleOpenActivity"
        />
      </template>
    </MessageTimeline>

    <form
      v-if="!readonly"
      class="room-composer direct-composer"
      :class="{ 'is-compact': compact }"
      :aria-label="t('composer.sendMessage')"
      novalidate
      @submit.prevent="submit"
    >
      <slot name="before-composer" />

      <div
        v-if="allRuntimesChecked && !hasAnyAvailableRuntime"
        class="direct-no-runtimes-banner"
        data-testid="direct-no-runtimes-banner"
        role="alert"
      >
        <AppIcon name="alert-circle" class="direct-no-runtimes-icon" />
        <span class="direct-no-runtimes-text">{{ t("direct.noAvailableRuntimes") }}</span>
        <AppButton type="button" variant="secondary" @click="emit('navigateSettings')">
          {{ t("direct.goToAgentSettings") }}
        </AppButton>
      </div>

      <div v-if="replyTo" class="composer-reply">
        <AppIcon name="reply" />
        <span>
          {{ t("composer.replyTo") }}
          <strong>{{ replyTo.senderName }}</strong>
        </span>
        <button
          type="button"
          class="icon-button"
          :aria-label="t('composer.cancelReply')"
          @click="emit('cancelReply')"
        >
          <AppIcon name="close" />
        </button>
      </div>

      <CapabilityTags
        v-if="draftSkills.length > 0"
        :capabilities="draftSkills"
        removable
        :disabled="composerDisabled"
        @remove="removeSkill"
      />

      <div class="composer-editor">
        <div class="capability-input">
          <SkillMessageEditor
            :id="editorId"
            ref="editorRef"
            :room-id="roomId"
            :channel-id="channelId"
            :model-value="content"
            :available-members="[]"
            :skills="draftSkills"
            :available-skills="skillList"
            :label="t('composer.content')"
            :placeholder="placeholder ?? t('direct.emptyPlaceholder')"
            :clear-label="t('composer.clearContent')"
            :remove-label="t('composer.removeSkill')"
            :disabled="composerDisabled"
            :invalid="Boolean(validationError)"
            :described-by="validationError ? `${editorId}-error` : undefined"
            :picker-open="Boolean(autocompletePopup?.pickerOpen)"
            :active-descendant="autocompletePopup?.activeDescendant"
            @change="handleEditorChange"
            @uploading="uploading = $event"
            @too-long="tooLong = true"
            @query="skillQuery = $event"
            @compositionstart="
              composing = true;
              skillQuery = undefined;
            "
            @compositionend="composing = false"
            @keydown="handleEditorKeydown"
          />
        </div>

        <div class="composer-toolbar">
          <div class="composer-toolbar-meta">
            <DirectModelPicker
              :model-value="selection"
              :room-id="roomId"
              :channel-id="channelId"
              :disabled="Boolean(readonly || isSending)"
              :streaming="isStreaming"
              :switching="switchingSelection"
              @update:model-value="handlePickerModelUpdate"
              @select="handleSelectionChange"
              @availability-change="handleAvailabilityChange"
              @navigate-settings="emit('navigateSettings')"
            />
          </div>

          <div class="composer-actions">
            <input
              ref="imageInputRef"
              type="file"
              accept="image/png,image/jpeg,image/webp"
              multiple
              hidden
              @change="uploadSelectedImages"
            />
            <AppTooltip :text="t('composer.uploadImage')">
              <AppButton
                class="icon-button composer-upload-button"
                variant="plain"
                :aria-label="t('composer.uploadImage')"
                :disabled="composerDisabled || composing"
                @mousedown.prevent
                @click="imageInputRef?.click()"
              >
                <template #icon>
                  <ImagePlus :size="20" :stroke-width="1.7" aria-hidden="true" />
                </template>
              </AppButton>
            </AppTooltip>

            <AppTooltip
              v-if="showVoiceInput"
              :text="voiceListening ? t('composer.voiceInputListening') : t('composer.voiceInput')"
            >
              <AppButton
                class="icon-button composer-voice-button"
                :class="{ 'is-listening': voiceListening }"
                variant="plain"
                :aria-label="
                  voiceListening ? t('composer.voiceInputListening') : t('composer.voiceInput')
                "
                :aria-pressed="voiceListening"
                :disabled="composerDisabled || composing || voiceListening"
                @mousedown.prevent
                @click="startVoiceInput"
              >
                <template #icon><AppIcon name="mic" /></template>
              </AppButton>
            </AppTooltip>

            <AppButton
              v-if="isStreaming"
              type="button"
              variant="secondary"
              class="composer-send-button direct-composer-stop"
              data-testid="direct-composer-stop"
              :disabled="isInterrupting"
              :aria-label="t(isInterrupting ? 'direct.stopping' : 'direct.stop')"
              @click="handleInterrupt"
            >
              <template #icon><AppIcon name="stop" /></template>
              <span class="composer-send-label">{{ t("direct.stop") }}</span>
            </AppButton>
            <AppButton
              v-else
              type="submit"
              class="composer-send-button"
              data-testid="direct-send-button"
              aria-keyshortcuts="Enter"
              :aria-label="t(isSending ? 'composer.sending' : 'composer.sendMessage')"
              :loading="isSending"
              :disabled="sendDisabled"
              :loading-label="t('composer.sending')"
            >
              <template #icon><AppIcon name="enter" /></template>
              <span class="composer-send-label">{{ t("composer.send") }}</span>
            </AppButton>
          </div>
        </div>
      </div>

      <p v-if="validationError" :id="`${editorId}-error`" class="field-error" role="alert">
        {{ validationError }}
      </p>

      <ComposerAutocompletePopup
        v-if="skillQuery?.kind === 'skill'"
        ref="autocompletePopup"
        :query="skillQuery"
        :ready="!composerDisabled"
        :sending="isSending"
        :agent-members="[]"
        :members="[]"
        :sessions="[]"
        :catalog="skillCatalog"
        @select-skill="insertSelectedSkill"
        @ensure-capabilities="handleEnsureCapabilities"
        @refresh-capabilities="handleRefreshCapabilities"
        @dismiss="skillQuery = undefined"
      />
    </form>
  </div>
</template>

<script setup lang="ts">
  import { ImagePlus } from "@lucide/vue";
  import { computed, nextTick, onBeforeUnmount, ref, useId, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppTooltip from "@/components/AppTooltip.vue";
  import DirectModelPicker from "@/domains/direct/DirectModelPicker.vue";
  import { type DirectModelSelection } from "@/domains/direct/directModelSelection";
  import DirectStreamingRow from "@/domains/direct/DirectStreamingRow.vue";
  import CapabilityTags from "@/domains/room/CapabilityTags.vue";
  import ComposerAutocompletePopup from "@/domains/room/ComposerAutocompletePopup.vue";
  import type { ComposerQuery } from "@/domains/room/composerQuery";
  import type { WorkspaceFileLinkPayload } from "@/domains/room/messageContextMenu";
  import type { WorkspaceImageContext } from "@/domains/room/messageMarkdown";
  import MessageTimeline from "@/domains/room/MessageTimeline.vue";
  import "@/domains/room/room-composer.css";
  import "@/domains/room/room-conversation.css";
  import type { HighlightKeywordInput } from "@/domains/room/roomSearchHighlight";
  import SkillMessageEditor from "@/domains/room/SkillMessageEditor.vue";
  import { messageMaxLength } from "@/domains/room/skillEditorModel";
  import type { ComposerCatalog } from "@/domains/room/useRoomCapabilities";
  import type { MessageDescriptor } from "@/i18n";
  import { describeApiError } from "@/services/api";
  import {
    canUseAndroidVoiceInput,
    isAndroidShell,
    startAndroidVoiceInput,
  } from "@/services/capacitorShell";
  import type { Channel } from "@/services/channelApi";
  import type {
    DirectContextRef,
    SendDirectMessageResponse,
    UpdateDirectSelectionResponse,
  } from "@/services/directChatApi";
  import {
    fetchRoomMessages,
    fetchRoomSkills,
    type Member,
    type RoomMessage,
    type Session,
    type SkillOption,
    type SkillReference,
  } from "@/services/roomApi";
  import { isAgentRuntime } from "@/services/runtimeRegistry";
  import { useDirectChatStore } from "@/stores/directChat";
  import { useToastsStore } from "@/stores/toasts";

  function createPublicationId(): string {
    if (typeof globalThis.crypto?.randomUUID === "function") {
      return globalThis.crypto.randomUUID();
    }
    return `direct-${Date.now()}-${Math.random().toString(36).slice(2, 10)}`;
  }

  function draftSignature(text: string, skills: readonly SkillReference[]): string {
    return JSON.stringify([text.trim(), skills.map((item) => item.id)]);
  }

  const props = withDefaults(
    defineProps<{
      roomId: string;
      channelId: string;
      messages?: readonly RoomMessage[];
      readonly?: boolean;
      compact?: boolean;
      externalStream?: boolean;
      contextRef?: DirectContextRef | null;
      placeholder?: string;
      replyTo?: RoomMessage | null;
      members?: readonly Member[];
      channels?: Channel[];
      channelKey?: string;
      sessions?: Session[];
      availableSkills?: readonly SkillOption[];
      catalog?: ComposerCatalog;
      skillDescriptions?: ReadonlyMap<string, string>;
      selectedMessageId?: string;
      jumpTargetMessageId?: string;
      highlightKeyword?: HighlightKeywordInput;
      loading?: boolean;
      skeletonVisible?: boolean;
      refreshing?: boolean;
      searching?: boolean;
      unavailable?: boolean;
      hasMore?: boolean;
      hasNewer?: boolean;
      loadingOlder?: boolean;
      loadingNewer?: boolean;
      busy?: boolean;
      workspaceLinksEnabled?: boolean;
      workspaceImageContext?: WorkspaceImageContext;
      canOpenLocalActions?: boolean;
    }>(),
    {
      messages: undefined,
      readonly: false,
      compact: false,
      externalStream: false,
      contextRef: null,
      placeholder: undefined,
      replyTo: null,
      members: () => [],
      channels: () => [],
      channelKey: undefined,
      sessions: () => [],
      availableSkills: undefined,
      catalog: undefined,
      skillDescriptions: undefined,
      selectedMessageId: undefined,
      jumpTargetMessageId: undefined,
      highlightKeyword: undefined,
      loading: false,
      skeletonVisible: true,
      refreshing: false,
      searching: false,
      unavailable: false,
      hasMore: false,
      hasNewer: false,
      loadingOlder: false,
      loadingNewer: false,
      busy: false,
      workspaceLinksEnabled: false,
      workspaceImageContext: undefined,
      canOpenLocalActions: false,
    },
  );

  const emit = defineEmits<{
    openActivity: [payload: { sessionId: string; memberId?: string | null }];
    filterMemberMessages: [member: Member];
    openMessageDetails: [message: RoomMessage];
    replyMessage: [message: RoomMessage];
    cancelReply: [];
    navigateSettings: [];
    messageSent: [response: SendDirectMessageResponse];
    selectionChanged: [response: UpdateDirectSelectionResponse];
    messagesUpdated: [messages: RoomMessage[]];
    ensureCapabilities: [];
    refreshCapabilities: [];
    loadOlder: [];
    loadNewer: [];
    latest: [];
    select: [messageId: string];
    copyLink: [message: RoomMessage];
    reference: [messageId: string];
    exportMessage: [message: RoomMessage];
    deleteMessage: [message: RoomMessage];
    openWorkspaceFile: [payload: WorkspaceFileLinkPayload];
    openWorkspaceFileExternal: [payload: WorkspaceFileLinkPayload];
    selectChannel: [channelId: string];
  }>();

  const { t, locale } = useI18n();
  const directChatStore = useDirectChatStore();
  const toasts = useToastsStore();
  const editorId = useId();

  const timelineRef = ref<InstanceType<typeof MessageTimeline>>();
  const editorRef = ref<InstanceType<typeof SkillMessageEditor>>();
  const imageInputRef = ref<HTMLInputElement>();
  const autocompletePopup = ref<InstanceType<typeof ComposerAutocompletePopup>>();

  const localMessages = ref<RoomMessage[]>([]);
  const loadingMessages = ref(false);
  const content = ref("");
  const draftSkills = ref<SkillReference[]>([]);
  const skillQuery = ref<ComposerQuery>();
  const composing = ref(false);
  const uploading = ref(false);
  const tooLong = ref(false);
  const voiceListening = ref(false);
  const switchingSelection = ref(false);
  const lastFailedText = ref("");
  const hasAnyAvailableRuntime = ref(true);
  const allRuntimesChecked = ref(false);

  const draftPublicationId = ref<string>(createPublicationId());
  const lastAttemptedSignature = ref<string | null>(null);

  const localSkills = ref<SkillOption[]>([]);
  const localSkillsLoading = ref(false);
  const localSkillIssues = ref<MessageDescriptor[]>([]);
  const localSkillsRequested = ref(false);
  let localSkillsController: AbortController | undefined;
  let localSkillsVersion = 0;

  const selection = ref<DirectModelSelection>({
    runtime: "codex",
    model: "",
    reasoningEffort: "",
  });
  const lastCommittedSelection = ref<DirectModelSelection>({ ...selection.value });

  const channelEntry = computed(() => directChatStore.entry(props.channelId));
  const activeTurn = computed(() => directChatStore.getActiveTurn(props.channelId));
  const lastOutcome = computed(() => directChatStore.getLastOutcome(props.channelId));
  const isStreaming = computed(() => directChatStore.isStreaming(props.channelId));
  const isSending = computed(() => Boolean(channelEntry.value?.sending));
  const isInterrupting = computed(() => Boolean(channelEntry.value?.interrupting));
  const showOutcome = computed(() =>
    Boolean(
      lastOutcome.value &&
      !lastOutcome.value.messageId &&
      (lastOutcome.value.status === "failed" || lastOutcome.value.status === "cancelled"),
    ),
  );

  const effectiveMessages = computed<readonly RoomMessage[]>(() =>
    props.messages !== undefined ? props.messages : localMessages.value,
  );
  const mutableMessages = computed<RoomMessage[]>(() => [...effectiveMessages.value]);
  const mutableMembers = computed<Member[]>(() => [...props.members]);
  const effectiveChannelKey = computed(
    () => props.channelKey ?? `${props.roomId}:${props.channelId}`,
  );
  const effectiveLoading = computed(() =>
    props.messages !== undefined ? props.loading : loadingMessages.value,
  );

  const usesExternalCatalog = computed(() => props.catalog !== undefined);
  const skillCatalog = computed<ComposerCatalog>(() => {
    if (props.catalog !== undefined) {
      return props.catalog;
    }
    if (props.availableSkills !== undefined) {
      return {
        skills: [...props.availableSkills],
        skillsLoading: false,
        issues: [],
      };
    }
    return {
      skills: localSkills.value,
      skillsLoading: localSkillsLoading.value,
      issues: localSkillIssues.value,
    };
  });
  const skillList = computed(() => skillCatalog.value.skills);
  const effectiveSkillDescriptions = computed<ReadonlyMap<string, string>>(() => {
    if (props.skillDescriptions) {
      return props.skillDescriptions;
    }
    return new Map(skillList.value.map((skill) => [skill.id, skill.description]));
  });

  const showVoiceInput = computed(() => isAndroidShell() && canUseAndroidVoiceInput());
  const composerDisabled = computed(
    () =>
      Boolean(props.readonly) ||
      isSending.value ||
      (allRuntimesChecked.value && !hasAnyAvailableRuntime.value),
  );
  const sendDisabled = computed(
    () =>
      composerDisabled.value ||
      uploading.value ||
      isStreaming.value ||
      !content.value.trim() ||
      content.value.length > messageMaxLength,
  );
  const validationError = computed(() => {
    if (tooLong.value || content.value.length > messageMaxLength) {
      return t("validation.contentTooLong");
    }
    return "";
  });

  function scrollToEnd(): void {
    timelineRef.value?.scrollToEnd();
  }

  function isAtEnd(): boolean {
    return timelineRef.value?.isAtEnd() ?? true;
  }

  function scrollToMessage(messageId: string): void {
    timelineRef.value?.scrollToMessage(messageId);
  }

  function rememberScroll(): void {
    timelineRef.value?.rememberScroll();
  }

  function restoreScroll(): void {
    timelineRef.value?.restoreScroll();
  }

  function capturePosition() {
    return timelineRef.value?.capturePosition();
  }

  function restorePosition(
    position: ReturnType<InstanceType<typeof MessageTimeline>["capturePosition"]>,
  ): void {
    if (position) {
      timelineRef.value?.restorePosition(position);
    }
  }

  function focus(): void {
    editorRef.value?.focus();
  }

  function insertText(text: string): boolean {
    return editorRef.value?.insertText(text) ?? false;
  }

  async function focusMember(_memberId: string): Promise<void> {
    void _memberId;
  }

  async function focusGroup(_groupId: string | null): Promise<void> {
    void _groupId;
  }

  function handleTimelineOpenActivity(member: Member): void {
    emit("openActivity", {
      sessionId: member.sessionId ?? "",
      memberId: member.id,
    });
  }

  function syncSelectionFromState(): void {
    const state = directChatStore.getState(props.channelId);
    if (!state?.runtime || !isAgentRuntime(state.runtime)) {
      return;
    }
    const runtimeChanged = state.runtime !== selection.value.runtime;
    const next: DirectModelSelection = {
      runtime: state.runtime,
      model: state.model ?? (runtimeChanged ? "" : selection.value.model),
      reasoningEffort: state.reasoningEffort ?? "",
    };
    selection.value = next;
    lastCommittedSelection.value = { ...next };
  }

  async function loadLocalSkills(force = false): Promise<void> {
    if (usesExternalCatalog.value || props.availableSkills !== undefined) {
      return;
    }
    if (!props.roomId || !props.channelId) {
      return;
    }
    if (!force && localSkillsRequested.value && !localSkillIssues.value.length) {
      return;
    }
    localSkillsRequested.value = true;
    localSkillsController?.abort();
    const controller = new AbortController();
    localSkillsController = controller;
    const version = ++localSkillsVersion;
    localSkillsLoading.value = true;
    localSkillIssues.value = [];
    try {
      const result = await fetchRoomSkills(
        props.roomId,
        force,
        controller.signal,
        props.channelId,
        [selection.value.runtime],
      );
      if (controller.signal.aborted || version !== localSkillsVersion) {
        return;
      }
      localSkills.value = result.skills;
      localSkillIssues.value = result.errors.length ? [{ key: "errors.skills" }] : [];
    } catch (caught) {
      if (controller.signal.aborted || version !== localSkillsVersion) {
        return;
      }
      localSkillIssues.value = [describeApiError(caught, "errors.skills")];
    } finally {
      if (version === localSkillsVersion) {
        localSkillsLoading.value = false;
      }
    }
  }

  function handleEnsureCapabilities(): void {
    if (usesExternalCatalog.value) {
      emit("ensureCapabilities");
      return;
    }
    if (props.availableSkills === undefined) {
      void loadLocalSkills(false);
    }
  }

  function handleRefreshCapabilities(): void {
    if (usesExternalCatalog.value) {
      emit("refreshCapabilities");
      return;
    }
    if (props.availableSkills === undefined) {
      void loadLocalSkills(true);
    }
  }

  let fetchController: AbortController | undefined;
  let unsubscribeStream: (() => void) | undefined;

  async function refreshLocalMessages(): Promise<void> {
    if (props.messages !== undefined || !props.roomId || !props.channelId) {
      return;
    }
    fetchController?.abort();
    const controller = new AbortController();
    fetchController = controller;
    loadingMessages.value = true;
    try {
      const page = await fetchRoomMessages(
        props.roomId,
        { limit: 100 },
        controller.signal,
        props.channelId,
      );
      if (controller.signal.aborted) {
        return;
      }
      localMessages.value = page.messages;
      directChatStore.reconcileMessages(props.channelId, page.messages);
      emit("messagesUpdated", page.messages);
      await nextTick();
      if (isAtEnd()) {
        scrollToEnd();
      }
    } catch (caught) {
      if (!controller.signal.aborted) {
        toasts.error(describeApiError(caught, "errors.channelLoad"));
      }
    } finally {
      if (fetchController === controller) {
        fetchController = undefined;
      }
      loadingMessages.value = false;
    }
  }

  function appendLocalMessage(msg: RoomMessage | null | undefined): void {
    if (!msg || props.messages !== undefined) {
      return;
    }
    if (localMessages.value.some((existing) => existing.id === msg.id)) {
      return;
    }
    localMessages.value = [...localMessages.value, msg];
    directChatStore.reconcileMessages(props.channelId, localMessages.value);
    emit("messagesUpdated", localMessages.value);
  }

  watch(
    [() => props.roomId, () => props.channelId, () => props.externalStream],
    ([roomId, channelId, externalStream]) => {
      unsubscribeStream?.();
      unsubscribeStream = undefined;
      fetchController?.abort();
      localSkillsController?.abort();
      localSkills.value = [];
      localSkillIssues.value = [];
      localSkillsRequested.value = false;
      localSkillsLoading.value = false;
      draftPublicationId.value = createPublicationId();
      lastAttemptedSignature.value = null;
      if (!roomId || !channelId) {
        return;
      }
      syncSelectionFromState();
      if (!externalStream) {
        void directChatStore
          .loadState(channelId, { knownMessages: effectiveMessages.value })
          .then(() => {
            syncSelectionFromState();
          })
          .catch((caught) => {
            toasts.error(describeApiError(caught, "errors.channelLoad"));
          });
        unsubscribeStream = directChatStore.subscribe(channelId, {
          getKnownMessages: () => effectiveMessages.value,
        });
      }
      if (props.messages === undefined) {
        void refreshLocalMessages();
      } else {
        directChatStore.reconcileMessages(channelId, props.messages);
      }
    },
    { immediate: true },
  );

  watch(
    () => directChatStore.getState(props.channelId),
    (state) => {
      if (state) {
        syncSelectionFromState();
      }
    },
  );

  watch(
    () => selection.value.runtime,
    () => {
      if (
        !usesExternalCatalog.value &&
        props.availableSkills === undefined &&
        localSkillsRequested.value
      ) {
        void loadLocalSkills(true);
      }
    },
  );

  watch(
    effectiveMessages,
    (messages) => {
      if (props.channelId && messages.length) {
        directChatStore.reconcileMessages(props.channelId, messages);
      }
    },
    { flush: "sync" },
  );

  watch(
    () => lastOutcome.value?.messageId,
    (messageId, prevMessageId) => {
      if (messageId && messageId !== prevMessageId && props.messages === undefined) {
        void refreshLocalMessages();
      }
    },
  );

  watch(
    () => [activeTurn.value?.content, activeTurn.value?.steps.length],
    () => {
      if (isAtEnd()) {
        void nextTick(() => {
          scrollToEnd();
        });
      }
    },
  );

  onBeforeUnmount(() => {
    unsubscribeStream?.();
    unsubscribeStream = undefined;
    fetchController?.abort();
    localSkillsController?.abort();
  });

  function handleAvailabilityChange(hasAny: boolean, checked: boolean): void {
    hasAnyAvailableRuntime.value = hasAny;
    allRuntimesChecked.value = checked;
  }

  function handlePickerModelUpdate(next: DirectModelSelection): void {
    selection.value = next;
    if (!switchingSelection.value && !lastCommittedSelection.value.model && next.model) {
      lastCommittedSelection.value = { ...next };
    }
  }

  async function handleSelectionChange(next: DirectModelSelection): Promise<void> {
    if (!props.channelId || isStreaming.value) {
      return;
    }
    const previous = { ...lastCommittedSelection.value };
    selection.value = next;
    switchingSelection.value = true;
    try {
      const response = await directChatStore.updateSelection(props.channelId, {
        runtime: next.runtime,
        model: next.model || null,
        reasoningEffort: next.reasoningEffort || null,
      });
      const committed: DirectModelSelection = {
        runtime:
          response.runtime && isAgentRuntime(response.runtime) ? response.runtime : next.runtime,
        model: response.model ?? next.model,
        reasoningEffort: response.reasoningEffort ?? next.reasoningEffort,
      };
      selection.value = committed;
      lastCommittedSelection.value = { ...committed };
      appendLocalMessage(response.noticeMessage);
      emit("selectionChanged", response);
    } catch (caught) {
      selection.value = previous;
      toasts.error(describeApiError(caught, "errors.save"));
    } finally {
      switchingSelection.value = false;
    }
  }

  function handleEditorChange(nextContent: string, nextSkills: SkillReference[]): void {
    content.value = nextContent;
    draftSkills.value = nextSkills;
    tooLong.value = false;
    const nextSignature = draftSignature(nextContent, nextSkills);
    if (lastAttemptedSignature.value !== null && nextSignature !== lastAttemptedSignature.value) {
      draftPublicationId.value = createPublicationId();
      lastAttemptedSignature.value = null;
    }
  }

  function removeSkill(capability: { type: string; id: string }): void {
    const nextSkills = draftSkills.value.filter((skill) => skill.id !== capability.id);
    draftSkills.value = nextSkills;
    const nextSignature = draftSignature(content.value, nextSkills);
    if (lastAttemptedSignature.value !== null && nextSignature !== lastAttemptedSignature.value) {
      draftPublicationId.value = createPublicationId();
      lastAttemptedSignature.value = null;
    }
  }

  function insertSelectedSkill(skill: SkillReference): void {
    editorRef.value?.insertSkill(skill);
    skillQuery.value = undefined;
  }

  function handleEditorKeydown(event: KeyboardEvent): void {
    if (autocompletePopup.value?.handleKeydown(event)) {
      return;
    }
    if (event.key === "Enter" && !event.shiftKey && !composing.value && !event.isComposing) {
      event.preventDefault();
      void submit();
    }
  }

  function uploadSelectedImages(event: Event): void {
    const input = event.currentTarget;
    if (!(input instanceof HTMLInputElement)) {
      return;
    }
    const files = Array.from(input.files ?? []);
    input.value = "";
    if (!files.length || composerDisabled.value || composing.value) {
      return;
    }
    editorRef.value?.uploadImages(files);
  }

  async function startVoiceInput(): Promise<void> {
    if (
      !showVoiceInput.value ||
      composerDisabled.value ||
      composing.value ||
      voiceListening.value
    ) {
      return;
    }
    voiceListening.value = true;
    try {
      const result = await startAndroidVoiceInput(locale.value || "zh-CN");
      if (result.status === "result" && result.text.trim()) {
        editorRef.value?.insertText(result.text);
      } else if (result.status === "error") {
        toasts.error({
          key:
            result.error === "unsupported"
              ? "composer.voiceInputUnsupported"
              : "composer.voiceInputFailed",
        });
      }
    } catch {
      toasts.error({ key: "composer.voiceInputFailed" });
    } finally {
      voiceListening.value = false;
    }
  }

  async function sendText(text: string, capabilities: SkillReference[]): Promise<boolean> {
    const trimmed = text.trim();
    if (!trimmed || !props.channelId) {
      return false;
    }
    const signature = draftSignature(trimmed, capabilities);
    if (lastAttemptedSignature.value !== null && lastAttemptedSignature.value !== signature) {
      draftPublicationId.value = createPublicationId();
    }
    const publicationId = draftPublicationId.value;
    lastAttemptedSignature.value = signature;
    lastFailedText.value = trimmed;
    try {
      const response = await directChatStore.sendMessage(
        props.channelId,
        {
          publicationId,
          content: trimmed,
          runtime: selection.value.runtime,
          model: selection.value.model || null,
          reasoningEffort: selection.value.reasoningEffort || null,
          ...(capabilities.length ? { capabilities } : {}),
          ...(props.replyTo?.id ? { replyToMessageId: props.replyTo.id } : {}),
          ...(props.contextRef ? { contextRef: props.contextRef } : {}),
        },
        effectiveMessages.value,
      );
      lastFailedText.value = "";
      lastAttemptedSignature.value = null;
      draftPublicationId.value = createPublicationId();
      appendLocalMessage(response.noticeMessage);
      appendLocalMessage(response.message);
      emit("messageSent", response);
      if (props.replyTo) {
        emit("cancelReply");
      }
      await nextTick();
      scrollToEnd();
      return true;
    } catch (caught) {
      toasts.error(describeApiError(caught, "errors.publish"));
      return false;
    }
  }

  async function submit(): Promise<void> {
    if (sendDisabled.value) {
      return;
    }
    const text = content.value;
    const caps = [...draftSkills.value];
    const ok = await sendText(text, caps);
    if (ok) {
      content.value = "";
      draftSkills.value = [];
      editorRef.value?.clear();
    }
  }

  async function handleRetryLast(): Promise<void> {
    if (!lastFailedText.value || isStreaming.value || isSending.value) {
      return;
    }
    directChatStore.clearOutcome(props.channelId);
    await sendText(lastFailedText.value, []);
  }

  async function handleInterrupt(): Promise<void> {
    if (!props.channelId || isInterrupting.value) {
      return;
    }
    try {
      await directChatStore.interrupt(props.channelId);
    } catch (caught) {
      toasts.error(describeApiError(caught, "errors.session_interrupt_unknown"));
    }
  }

  function handleOpenActivity(sessionId: string): void {
    emit("openActivity", {
      sessionId,
      memberId: directChatStore.getState(props.channelId)?.memberId ?? null,
    });
  }

  defineExpose({
    selection,
    content,
    draftPublicationId,
    submit,
    handleInterrupt,
    handleSelectionChange,
    refreshLocalMessages,
    scrollToEnd,
    scrollToBottom: scrollToEnd,
    isAtEnd,
    scrollToMessage,
    rememberScroll,
    restoreScroll,
    capturePosition,
    restorePosition,
    focus,
    insertText,
    focusMember,
    focusGroup,
  });
</script>

<style scoped>
  .direct-chat-stage {
    position: relative;
    display: flex;
    flex-direction: column;
    flex: 1 1 0;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }
  .direct-stage-header-extra {
    flex-shrink: 0;
    padding: 8px 16px;
    border-bottom: 1px solid hsl(var(--border));
  }
  .direct-empty-state {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 48px 20px;
    color: hsl(var(--muted-foreground));
    text-align: center;
  }
  .direct-empty-icon {
    width: 28px;
    height: 28px;
    opacity: 0.65;
  }
  .direct-empty-title {
    margin: 0;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 600;
    color: hsl(var(--foreground));
  }
  .direct-empty-hint {
    margin: 0;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .direct-no-runtimes-banner {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 8px;
    padding: 8px 10px;
    border: 1px solid hsl(var(--warning) / 0.45);
    border-radius: var(--radius-sm);
    background: hsl(var(--warning) / 0.08);
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .direct-no-runtimes-icon {
    flex: none;
    width: 16px;
    height: 16px;
    color: hsl(var(--warning));
  }
  .direct-no-runtimes-text {
    flex: 1 1 auto;
    min-width: 0;
  }
  .direct-composer.is-compact {
    padding: 8px 12px 12px;
  }
  .direct-composer-stop {
    min-height: 32px;
  }
</style>
