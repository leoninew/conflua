<template>
  <form
    class="room-composer"
    :class="{
      'is-collapsed': isCollapsed,
      'is-collapsible-expanded': isExpandedCollapsible,
    }"
    :aria-label="t('composer.sendMessage')"
    novalidate
    @submit.prevent="submit"
  >
    <button
      v-if="isCollapsed"
      type="button"
      class="composer-collapsed-bar"
      :disabled="!ready || sending"
      :aria-label="collapsedBarText"
      @click="expand"
    >
      <span
        class="composer-collapsed-text"
        :class="{ 'is-placeholder': collapsedSummary.kind === 'empty' }"
      >
        {{ collapsedBarText }}
      </span>
      <AppIcon name="edit" class="composer-collapsed-icon" />
    </button>
    <div v-show="!isCollapsed" class="composer-body">
      <div v-if="replyTo" class="composer-reply">
        <AppIcon name="reply" />
        <span>
          {{ t("composer.replyTo") }}
          <strong>{{ replyToSenderName }}</strong>
          · {{ messageText(replyTo.content, replyTo.capabilities) }}
        </span>
        <button
          type="button"
          class="icon-button"
          :aria-label="t('composer.cancelReply')"
          :title="t('composer.cancelReplyHint')"
          @click="$emit('cancelReply')"
        >
          <AppIcon name="close" />
        </button>
      </div>
      <div v-if="sendFailure" class="composer-send-failure" role="alert">
        <AppIcon name="alert-circle" class="composer-send-failure-icon" />
        <span class="composer-send-failure-text">{{ sendFailureText }}</span>
        <AppButton
          type="button"
          variant="secondary"
          class="composer-send-retry"
          :disabled="sending"
          @click="$emit('retrySend')"
        >
          {{ t("composer.retrySend") }}
        </AppButton>
        <button
          type="button"
          class="icon-button composer-send-dismiss"
          :aria-label="t('composer.dismissSendFailure')"
          :title="t('composer.dismissSendFailure')"
          @click="$emit('dismissSendFailure')"
        >
          <AppIcon name="close" />
        </button>
      </div>
      <div class="composer-fields">
        <fieldset class="composer-routing" :disabled="sending">
          <legend class="sr-only">{{ t("composer.routing") }}</legend>
          <div class="routing-row">
            <div
              class="app-checkbox-group routing-options"
              role="group"
              :aria-label="t('composer.mentions')"
              :aria-disabled="sending || undefined"
            >
              <button
                v-for="member in agentMembers"
                :key="member.id"
                type="button"
                class="app-checkbox recipient-choice"
                :data-state="selectedRecipientIds.has(member.id) ? 'checked' : 'unchecked'"
                :aria-pressed="selectedRecipientIds.has(member.id)"
                :aria-label="member.name"
                :disabled="sending"
                @click="onRecipientClick(member.id, $event)"
              >
                <MemberIdentity
                  :member="member"
                  :session-name="sessionNameFor(member)"
                  :runtime="sessionRuntimeFor(member)"
                  appearance="text"
                  :show-external-badge="false"
                />
              </button>
            </div>
            <button
              v-if="isExpandedCollapsible"
              type="button"
              class="icon-button composer-collapse-button"
              :aria-label="t('composer.collapse')"
              :title="t('composer.collapse')"
              @click="collapse"
            >
              <AppIcon name="chevron-down" />
            </button>
          </div>
        </fieldset>
        <CapabilityTags
          :capabilities="headerCapabilities"
          :skill-descriptions="skillDescriptions"
          removable
          :disabled="sending"
          @remove="removeCapability"
        />
        <label for="message-content" class="sr-only">{{ t("composer.content") }}</label>
        <div class="composer-editor">
          <div class="capability-input">
            <SkillMessageEditor
              id="message-content"
              ref="editor"
              :room-id="roomId"
              :channel-id="channelId"
              :model-value="content"
              :member-mentions="draft.memberMentions"
              :available-members="agentMembers"
              :skills="draftSkills"
              :available-skills="availableSkills"
              :skill-descriptions="skillDescriptions"
              :label="t('composer.content')"
              :placeholder="t('composer.placeholder')"
              :clear-label="t('composer.clearContent')"
              :remove-label="t('composer.removeSkill')"
              :disabled="!ready || sending"
              :invalid="showContentError"
              :described-by="showContentError ? 'content-error' : undefined"
              :picker-open="Boolean(autocompletePopup?.pickerOpen)"
              :active-descendant="autocompletePopup?.activeDescendant"
              @change="updateContent"
              @uploading="uploading = $event"
              @too-long="insertionTooLong = true"
              @query="query = $event"
              @compositionstart="
                composing = true;
                query = undefined;
              "
              @compositionend="composing = false"
              @keydown="onKeydown"
            />
          </div>
          <div class="composer-toolbar">
            <div class="composer-toolbar-meta">
              <RoomModelPicker
                :room-id="roomId"
                :channel-id="channelId"
                :member="ready ? modelTarget(members, resolvedRouting.recipientIds) : undefined"
                :disabled="sending"
              />
            </div>
            <div class="composer-actions">
              <input
                ref="imageInput"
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
                  :disabled="!ready || sending || composing"
                  @mousedown.prevent
                  @click="imageInput?.click()"
                >
                  <template #icon
                    ><ImagePlus :size="20" :stroke-width="1.7" aria-hidden="true"
                  /></template>
                </AppButton>
              </AppTooltip>
              <AppTooltip
                v-if="showVoiceInput"
                :text="
                  voiceListening ? t('composer.voiceInputListening') : t('composer.voiceInput')
                "
              >
                <AppButton
                  class="icon-button composer-voice-button"
                  :class="{ 'is-listening': voiceListening }"
                  variant="plain"
                  data-testid="composer-voice-button"
                  :aria-label="
                    voiceListening ? t('composer.voiceInputListening') : t('composer.voiceInput')
                  "
                  :aria-pressed="voiceListening"
                  :disabled="!ready || sending || composing || voiceListening"
                  @mousedown.prevent
                  @click="startVoiceInput"
                >
                  <template #icon><AppIcon name="mic" /></template>
                </AppButton>
              </AppTooltip>
              <AppTooltip :text="sendDisabledReason ?? t('composer.sendHint')">
                <span
                  class="composer-send-trigger"
                  :tabindex="sendDisabledReason ? 0 : undefined"
                  :aria-label="sendDisabledReason"
                >
                  <AppButton
                    type="submit"
                    class="composer-send-button"
                    aria-keyshortcuts="Enter"
                    :aria-label="t(sending ? 'composer.sending' : 'composer.sendMessage')"
                    :loading="sending"
                    :disabled="validation.sendDisabled"
                    :loading-label="t('composer.sending')"
                  >
                    <template #icon><AppIcon name="enter" /></template>
                    <span class="composer-send-label">{{ t("composer.send") }}</span>
                  </AppButton>
                </span>
              </AppTooltip>
            </div>
          </div>
        </div>
        <p v-if="showContentError" id="content-error" class="field-error" role="alert">
          {{ contentError }}
        </p>
      </div>
      <ComposerAutocompletePopup
        ref="autocompletePopup"
        :query="query"
        :ready="ready"
        :sending="sending"
        :agent-members="agentMembers"
        :members="members"
        :sessions="sessions"
        :catalog="catalog"
        @select-member="insertSelectedMember"
        @select-skill="insertSelectedSkill"
        @dismiss="dismissAutocomplete"
        @ensure-capabilities="emit('ensureCapabilities')"
        @refresh-capabilities="emit('refreshCapabilities')"
      />
    </div>
  </form>
</template>

<script setup lang="ts">
  import { ImagePlus } from "@lucide/vue";
  import { computed, nextTick, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppTooltip from "@/components/AppTooltip.vue";
  import CapabilityTags from "@/domains/room/CapabilityTags.vue";
  import ComposerAutocompletePopup from "@/domains/room/ComposerAutocompletePopup.vue";
  import MemberIdentity from "@/domains/room/MemberIdentity.vue";
  import SkillMessageEditor from "@/domains/room/SkillMessageEditor.vue";
  import {
    updateComposerContent,
    type ComposerDraft,
    type MemberMentionRange,
  } from "@/domains/room/composerMemberMention";
  import {
    reduceComposerExpanded,
    resolveCollapsedComposerSummary,
  } from "@/domains/room/composerCollapse";
  import {
    createComposerHistory,
    humanHistoryMessages,
    type ComposerHistoryEntry,
  } from "@/domains/room/composerHistory";
  import type { ComposerQuery } from "@/domains/room/composerQuery";
  import { createComposerRouting, toggleRecipientClick } from "@/domains/room/composerRecipients";
  import { evaluateComposerValidation } from "@/domains/room/composerValidation";
  import RoomModelPicker from "@/domains/room/RoomModelPicker.vue";
  import { modelTarget } from "@/domains/room/useSessionModels";
  import type { ComposerCatalog } from "@/domains/room/useRoomCapabilities";
  import { useMemberDisplayName } from "@/domains/room/memberDisplayName";
  import { inlineSkills, messageText, referencedCapabilities } from "@/domains/room/inlineSkills";
  import type { FailedSendState } from "@/domains/room/messageSendState";
  import {
    canUseAndroidVoiceInput,
    isAndroidShell,
    startAndroidVoiceInput,
  } from "@/services/capacitorShell";
  import { useBackHandler } from "@/services/mobileBack";
  import type {
    AgentRuntime,
    CapabilityReference,
    MessageDraft,
    Member,
    MemberGroup,
    RoomMessage,
    Session,
    SkillReference,
  } from "@/services/roomApi";
  import { isAgentRuntime } from "@/services/runtimeRegistry";
  import { useToastsStore } from "@/stores/toasts";

  const props = withDefaults(
    defineProps<{
      roomId: string;
      channelId: string;
      members: Member[];
      groups?: MemberGroup[];
      messages?: RoomMessage[];
      sessions: Session[];
      replyTo?: RoomMessage;
      sending: boolean;
      sendFailure?: FailedSendState | null;
      ready?: boolean;
      collapsible?: boolean;
      catalog?: ComposerCatalog;
      skillDescriptions?: ReadonlyMap<string, string>;
    }>(),
    {
      replyTo: undefined,
      sendFailure: null,
      groups: () => [],
      messages: () => [],
      catalog: undefined,
      ready: true,
      collapsible: false,
      skillDescriptions: () => new Map(),
    },
  );
  const { t, locale } = useI18n();
  const toasts = useToastsStore();
  const displayMemberName = useMemberDisplayName();
  const voiceListening = ref(false);
  const showVoiceInput = computed(() => isAndroidShell() && canUseAndroidVoiceInput());
  const emit = defineEmits<{
    send: [message: MessageDraft];
    cancelReply: [];
    retrySend: [];
    dismissSendFailure: [];
    ensureCapabilities: [];
    refreshCapabilities: [];
  }>();

  const draft = defineModel<ComposerDraft>("draft", {
    default: () => ({ content: "", mentionedMemberIds: [] }),
  });
  const content = computed(() => draft.value.content);
  const draftSkills = computed(() =>
    (draft.value.capabilities ?? []).filter(
      (reference): reference is SkillReference => reference.type === "skill",
    ),
  );
  const availableSkills = computed(() =>
    (props.catalog?.skills ?? [])
      .filter((skill) => skill.enabled)
      .map(({ id, name, description }) => ({ type: "skill" as const, id, name, description })),
  );
  const skillDescriptions = computed(
    () =>
      props.skillDescriptions ??
      new Map((props.catalog?.skills ?? []).map((skill) => [skill.id, skill.description])),
  );
  const headerCapabilities = computed(() => {
    const inline = new Set(inlineSkills(content.value).map((reference) => reference.id));
    return draft.value.capabilities?.filter(
      (reference) => reference.type !== "skill" || !inline.has(reference.id),
    );
  });
  const routing = computed(() => createComposerRouting(props.members, props.groups));
  const agentMembers = computed(() => routing.value.eligibleMembers);
  const sessionsById = computed(
    () => new Map(props.sessions.map((session) => [session.id, session])),
  );

  function sessionNameFor(member: Member): string | undefined {
    return member.sessionId ? sessionsById.value.get(member.sessionId)?.name : undefined;
  }

  function sessionRuntimeFor(member: Member): AgentRuntime | undefined {
    const session = member.sessionId ? sessionsById.value.get(member.sessionId) : undefined;
    if (isAgentRuntime(session?.runtime)) {
      return session.runtime;
    }
    return isAgentRuntime(member.activitySource) ? member.activitySource : undefined;
  }

  const resolvedRouting = computed(() => routing.value.resolve(draft.value));
  const selectedRecipientIds = computed(() => new Set(resolvedRouting.value.recipientIds));

  function onRecipientClick(memberId: string, event: MouseEvent): void {
    if (!props.ready || props.sending) {
      return;
    }
    const nextMemberIds = toggleRecipientClick(resolvedRouting.value.recipientIds, memberId, {
      multiSelect: event.ctrlKey || event.metaKey,
    });
    draft.value = {
      ...draft.value,
      ...routing.value.editMembers(draft.value, nextMemberIds),
    };
  }
  const attempted = ref(false);
  const insertionTooLong = ref(false);
  let capabilityRoomId = props.roomId;
  const knownSkills = new Map<string, SkillReference>();
  const history = createComposerHistory();
  let cachedHistoryMessagesSource: RoomMessage[] | undefined;
  let cachedHistoryMembersSource: Member[] | undefined;
  let cachedHistoryEntries: ComposerHistoryEntry[] = [];

  function getHistoryMessages(): ComposerHistoryEntry[] {
    if (
      cachedHistoryMessagesSource !== props.messages ||
      cachedHistoryMembersSource !== props.members
    ) {
      cachedHistoryMessagesSource = props.messages;
      cachedHistoryMembersSource = props.members;
      cachedHistoryEntries = humanHistoryMessages(props.messages, props.members);
    }
    return cachedHistoryEntries;
  }

  const editor = ref<InstanceType<typeof SkillMessageEditor>>();
  const autocompletePopup = ref<InstanceType<typeof ComposerAutocompletePopup>>();
  const imageInput = ref<HTMLInputElement>();
  const composing = ref(false);
  const uploading = ref(false);
  const query = ref<ComposerQuery>();
  watch(
    () => [props.roomId, props.sending],
    () => {
      query.value = undefined;
      insertionTooLong.value = false;
    },
  );
  watch(
    () => [props.roomId, props.channelId],
    () => {
      history.reset();
      attempted.value = false;
      query.value = undefined;
      insertionTooLong.value = false;
      knownSkills.clear();
      capabilityRoomId = props.roomId;
      cachedHistoryMessagesSource = undefined;
      cachedHistoryMembersSource = undefined;
      cachedHistoryEntries = [];
    },
  );

  function capabilitiesForContent(
    content: string,
    additional: SkillReference[] = [],
  ): CapabilityReference[] {
    if (capabilityRoomId !== props.roomId) {
      knownSkills.clear();
      capabilityRoomId = props.roomId;
    }
    // Retain explicitly selected identities for editor undo after the last occurrence is deleted.
    for (const skill of [...(draft.value.capabilities ?? []), ...additional]) {
      if (skill.type === "skill") {
        knownSkills.set(skill.id, { type: "skill", id: skill.id, name: skill.name });
      }
    }
    return referencedCapabilities(content, [
      ...(draft.value.capabilities ?? []).filter((reference) => reference.type !== "skill"),
      ...knownSkills.values(),
    ]);
  }

  function updateContent(
    content: string,
    skills: SkillReference[],
    memberMentions: MemberMentionRange[],
    addedMemberIds?: string[],
  ): void {
    if (!props.ready || props.sending) {
      return;
    }
    if (props.sendFailure) {
      emit("dismissSendFailure");
    }
    history.reset();
    insertionTooLong.value = false;
    draft.value = updateComposerContent(
      draft.value,
      content,
      capabilitiesForContent(content, skills),
      memberMentions,
      addedMemberIds,
    );
  }

  function applyHistoryContent(nextContent: string, skills: SkillReference[] = []): void {
    insertionTooLong.value = false;
    draft.value = {
      ...draft.value,
      content: nextContent,
      capabilities: capabilitiesForContent(nextContent, skills),
      memberMentions: undefined,
    };
  }

  function insertSelectedMember(member: Member): void {
    editor.value?.insertMember(member);
  }

  function insertSelectedSkill(skill: SkillReference): void {
    insertionTooLong.value = false;
    editor.value?.insertSkill(skill);
  }

  function dismissAutocomplete(): void {
    editor.value?.dismissQuery();
    query.value = undefined;
  }

  function removeCapability(reference: CapabilityReference): void {
    if (props.sending) {
      return;
    }
    insertionTooLong.value = false;
    draft.value = {
      ...draft.value,
      capabilities: capabilitiesForContent(content.value).filter(
        (item) => item.type !== reference.type || item.id !== reference.id,
      ),
    };
  }
  const validation = computed(() =>
    evaluateComposerValidation({
      content: content.value,
      capabilities: draft.value.capabilities,
      recipientIds: resolvedRouting.value.recipientIds,
      mentionedGroupIds: resolvedRouting.value.mentionedGroupIds,
      insertionTooLong: insertionTooLong.value,
      uploading: uploading.value,
      ready: props.ready,
      sending: props.sending,
      attempted: attempted.value,
    }),
  );
  const contentError = computed(() =>
    validation.value.contentErrorKey ? t(validation.value.contentErrorKey) : undefined,
  );
  const showContentError = computed(() => validation.value.showContentError);
  const replyToMember = computed(() =>
    props.members.find((member) => member.id === props.replyTo?.senderId),
  );
  const replyToSenderName = computed(() =>
    props.replyTo
      ? displayMemberName(replyToMember.value, props.replyTo.senderName || props.replyTo.senderId)
      : "",
  );
  const expanded = ref(false);
  const isCollapsed = computed(() => props.collapsible && !expanded.value);
  const isExpandedCollapsible = computed(() => props.collapsible && expanded.value);
  const selectedRecipientNames = computed(() => {
    const memberById = new Map(props.members.map((member) => [member.id, member]));
    return resolvedRouting.value.recipientIds.map((memberId) =>
      displayMemberName(memberById.get(memberId), memberId),
    );
  });
  const collapsedSummary = computed(() =>
    resolveCollapsedComposerSummary({
      content: content.value,
      capabilities: draft.value.capabilities,
      replyToSenderName: props.replyTo ? replyToSenderName.value : undefined,
      recipientNames: selectedRecipientNames.value,
    }),
  );
  const collapsedBarText = computed(() => {
    const summary = collapsedSummary.value;
    if (summary.kind === "draft") {
      return summary.text;
    }
    if (summary.kind === "reply") {
      return t("composer.collapsedReply", { name: summary.sender });
    }
    if (summary.kind === "recipients") {
      return t("composer.collapsedRecipients", { targets: summary.targets });
    }
    return t("composer.tapToWrite");
  });

  watch(
    () => [props.roomId, props.channelId] as const,
    () => {
      expanded.value = reduceComposerExpanded(expanded.value, props.collapsible, "channel-change");
    },
  );
  watch(
    () => props.collapsible,
    (collapsible) => {
      if (!collapsible) {
        expanded.value = reduceComposerExpanded(expanded.value, collapsible, "viewport-desktop");
      }
    },
  );

  function expand(): void {
    if (!props.collapsible) {
      editor.value?.focus();
      return;
    }
    const alreadyExpanded = expanded.value;
    expanded.value = reduceComposerExpanded(expanded.value, props.collapsible, "expand");
    if (alreadyExpanded) {
      editor.value?.focus();
      return;
    }
    void nextTick(() => {
      editor.value?.focus();
    });
  }

  function collapse(): void {
    query.value = undefined;
    editor.value?.dismissQuery();
    editor.value?.blur();
    expanded.value = reduceComposerExpanded(expanded.value, props.collapsible, "collapse");
  }

  useBackHandler(
    () => Boolean(props.collapsible && expanded.value),
    () => collapse(),
  );

  const sendDisabledReason = computed(() =>
    validation.value.sendDisabledReasonKey ? t(validation.value.sendDisabledReasonKey) : undefined,
  );
  const sendFailureText = computed(() => {
    const error = props.sendFailure?.error;
    if (!error?.key) {
      return t("composer.sendFailed");
    }
    const text = t(error.key, error.params ?? {});
    return error.requestId
      ? `${text} (${t("common.requestId", { requestId: error.requestId })})`
      : text;
  });

  watch(
    () => [validation.value.hasContent, validation.value.hasRecipients] as const,
    ([hasContent, hasRecipients]) => {
      if (!hasContent || !hasRecipients) {
        attempted.value = false;
      }
    },
  );

  watch(
    [() => props.members, () => props.groups, () => props.ready, () => props.sending],
    () => {
      if (!props.ready || props.sending) {
        return;
      }
      const { mentionedMemberIds, mentionedGroupIds } = resolvedRouting.value;
      if (
        mentionedMemberIds.length === draft.value.mentionedMemberIds.length &&
        mentionedGroupIds.length === (draft.value.mentionedGroupIds?.length ?? 0)
      ) {
        return;
      }
      draft.value = {
        ...draft.value,
        mentionedMemberIds,
        mentionedGroupIds,
      };
    },
    { immediate: true },
  );

  function selectOnlyMember(
    memberId: string,
    options: { expandIfCollapsed?: boolean } = {},
  ): boolean {
    if (!props.ready || props.sending || !routing.value.eligibleIds.has(memberId)) {
      return false;
    }
    selectMember(memberId);
    if (options.expandIfCollapsed && props.collapsible && !expanded.value) {
      expanded.value = reduceComposerExpanded(
        expanded.value,
        props.collapsible,
        "select-timeline-member",
      );
      void nextTick(() => {
        editor.value?.focus();
      });
    }
    return true;
  }

  function selectMember(memberId: string): void {
    replaceTargets(routing.value.eligibleIds.has(memberId) ? [memberId] : []);
  }

  function selectSenderIfEmpty(memberId: string): void {
    if (!props.ready || props.sending) {
      return;
    }
    const nextTargets = routing.value.defaultSenderTarget(draft.value, memberId);
    if (nextTargets) {
      draft.value = {
        ...draft.value,
        mentionedMemberIds: nextTargets.mentionedMemberIds,
        mentionedGroupIds: nextTargets.mentionedGroupIds,
      };
    }
  }

  function clearMemberSelection(): void {
    replaceTargets([]);
  }

  function selectGroup(groupId: string | null): void {
    if (groupId === null) {
      replaceTargets([...routing.value.eligibleIds]);
      return;
    }
    replaceTargets([], [groupId]);
  }

  function replaceTargets(mentionedMemberIds: string[], mentionedGroupIds: string[] = []): void {
    if (!props.ready || props.sending) {
      return;
    }
    const targets = routing.value.resolve({ mentionedMemberIds, mentionedGroupIds });
    draft.value = {
      ...draft.value,
      mentionedMemberIds: targets.mentionedMemberIds,
      mentionedGroupIds: targets.mentionedGroupIds,
    };
  }

  async function quote(message: RoomMessage): Promise<void> {
    draft.value = {
      ...draft.value,
      replyToMessageId: message.id,
    };
    if (props.collapsible) {
      expanded.value = reduceComposerExpanded(expanded.value, props.collapsible, "quote");
    }
    await nextTick();
    editor.value?.focus();
  }

  function uploadSelectedImages(event: Event): void {
    const input = event.currentTarget;
    if (!(input instanceof HTMLInputElement)) {
      return;
    }
    const files = Array.from(input.files ?? []);
    input.value = "";
    if (!files.length || !props.ready || props.sending || composing.value) {
      return;
    }
    editor.value?.uploadImages(files);
  }

  async function startVoiceInput(): Promise<void> {
    if (
      !showVoiceInput.value ||
      !props.ready ||
      props.sending ||
      composing.value ||
      voiceListening.value
    ) {
      return;
    }
    const targetScope = `${props.roomId}:${props.channelId}`;
    voiceListening.value = true;
    try {
      const result = await startAndroidVoiceInput(locale.value || "zh-CN");
      if (`${props.roomId}:${props.channelId}` !== targetScope) {
        return;
      }
      if (result.status === "result") {
        if (result.text.trim()) {
          if (editor.value?.insertText(result.text) && props.sendFailure) {
            emit("dismissSendFailure");
          }
        }
        return;
      }
      if (result.status === "error") {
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

  function insertText(text: string): boolean {
    if (!props.ready || props.sending || composing.value || !editor.value || !text) {
      return false;
    }
    const wasCollapsed = isCollapsed.value;
    if (wasCollapsed) {
      expanded.value = reduceComposerExpanded(expanded.value, props.collapsible, "expand");
    }
    const inserted =
      typeof editor.value.insertText === "function" ? editor.value.insertText(text) : false;
    if (!inserted) {
      return false;
    }
    if (props.sendFailure) {
      emit("dismissSendFailure");
    }
    if (wasCollapsed) {
      void nextTick(() => {
        editor.value?.focus();
      });
    } else {
      editor.value.focus();
    }
    // Never invoke submit() or emit("send") for programmatic text insertion.
    return true;
  }

  function applySharedDraft(payload: { text?: string; files?: File[] }): boolean {
    if (!props.ready || props.sending || composing.value || !editor.value) {
      return false;
    }
    const sharedText = typeof payload.text === "string" ? payload.text : "";
    const sharedFiles = Array.isArray(payload.files)
      ? payload.files.filter((file) => file instanceof File)
      : [];
    if (!sharedText.trim() && sharedFiles.length === 0) {
      return false;
    }

    const wasCollapsed = isCollapsed.value;
    if (wasCollapsed) {
      expanded.value = reduceComposerExpanded(expanded.value, props.collapsible, "expand");
    }

    let insertedText = false;
    if (sharedText.trim()) {
      if (typeof editor.value.insertText === "function") {
        insertedText = editor.value.insertText(sharedText);
      } else {
        const nextContent = content.value ? `${content.value}\n${sharedText}` : sharedText;
        updateContent(nextContent, draftSkills.value, draft.value.memberMentions ?? []);
        insertedText = true;
      }
    }

    let uploadedFiles = false;
    if (sharedFiles.length > 0) {
      editor.value.uploadImages(sharedFiles);
      uploadedFiles = true;
    }

    const applied = insertedText || uploadedFiles;
    if (applied && props.sendFailure) {
      emit("dismissSendFailure");
    }
    if (applied) {
      if (wasCollapsed) {
        void nextTick(() => {
          editor.value?.focus();
        });
      } else {
        editor.value.focus();
      }
    }
    // D01: never invoke submit() or emit("send") for incoming OS share content.
    return applied;
  }

  function submit(): void {
    if (!validation.value.shouldRecordAttempt) {
      return;
    }
    attempted.value = true;
    if (!validation.value.canSubmit) {
      return;
    }
    if (props.collapsible) {
      editor.value?.blur();
    }
    const capabilities = capabilitiesForContent(content.value);
    const { mentionedMemberIds, mentionedGroupIds } = resolvedRouting.value;
    emit("send", {
      content: content.value.trim(),
      mentionedMemberIds,
      ...(mentionedGroupIds.length ? { mentionedGroupIds } : {}),
      ...(capabilities.length ? { capabilities } : {}),
      ...(draft.value.replyToMessageId ? { replyToMessageId: draft.value.replyToMessageId } : {}),
    });
  }

  function onKeydown(event: KeyboardEvent): void {
    if (composing.value || event.isComposing || event.keyCode === 229 || event.shiftKey) {
      return;
    }
    if (autocompletePopup.value?.handleKeydown(event)) {
      return;
    }
    if (
      event.key === "Escape" &&
      !event.ctrlKey &&
      !event.metaKey &&
      !event.altKey &&
      !props.sending &&
      props.replyTo
    ) {
      event.preventDefault();
      emit("cancelReply");
      return;
    }
    if (
      (event.key === "ArrowUp" || event.key === "ArrowDown") &&
      !event.ctrlKey &&
      !event.altKey &&
      !event.metaKey
    ) {
      if (!props.ready || props.sending || uploading.value) {
        return;
      }
      const result = history.step(
        event.key === "ArrowUp" ? "up" : "down",
        content.value,
        getHistoryMessages(),
      );
      if (!result.handled) {
        return;
      }
      event.preventDefault();
      if (result.action === "fill") {
        applyHistoryContent(result.entry.content, result.skills);
      } else if (result.action === "clear") {
        applyHistoryContent("");
      }
      return;
    }
    if (event.key === "Enter") {
      event.preventDefault();
      submit();
    }
  }

  function focus(): void {
    if (props.collapsible && !expanded.value) {
      expand();
      return;
    }
    editor.value?.focus();
  }

  function reset(): void {
    history.reset();
    query.value = undefined;
    attempted.value = false;
    insertionTooLong.value = false;
    if (props.collapsible) {
      expanded.value = reduceComposerExpanded(expanded.value, props.collapsible, "submit-success");
      editor.value?.blur();
      return;
    }
    editor.value?.focus();
  }

  async function focusMember(memberId: string): Promise<void> {
    selectOnlyMember(memberId);
    if (props.collapsible) {
      expanded.value = reduceComposerExpanded(expanded.value, props.collapsible, "focus-member");
    }
    await nextTick();
    editor.value?.focus();
  }

  async function focusGroup(groupId: string | null): Promise<void> {
    selectGroup(groupId);
    if (props.collapsible) {
      expanded.value = reduceComposerExpanded(expanded.value, props.collapsible, "focus-group");
    }
    await nextTick();
    editor.value?.focus();
  }

  defineExpose({
    focus,
    reset,
    quote,
    expand,
    collapse,
    selectOnlyMember,
    selectMember,
    selectSenderIfEmpty,
    clearMemberSelection,
    selectGroup,
    focusMember,
    focusGroup,
    insertText,
    applySharedDraft,
  });
</script>

<style scoped>
  .composer-collapsed-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    width: 100%;
    min-height: 40px;
    padding: 8px 12px;
    border: 1px solid hsl(var(--border));
    border-radius: 6px;
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font: inherit;
    text-align: left;
    transition:
      border-color 120ms ease,
      background-color 120ms ease;
  }
  .composer-collapsed-bar:hover:not(:disabled) {
    border-color: hsl(var(--primary) / 0.45);
    background: hsl(var(--accent) / 0.35);
  }
  .composer-collapsed-bar:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 2px;
  }
  .composer-collapsed-text {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .composer-collapsed-text.is-placeholder {
    color: hsl(var(--muted-foreground));
  }
  .composer-collapsed-icon {
    flex: none;
    width: 16px;
    height: 16px;
    color: hsl(var(--muted-foreground));
  }
  .composer-collapse-button {
    flex: none;
    align-self: center;
    margin-inline-start: auto;
    width: 28px;
    height: 28px;
    min-width: 28px;
    min-height: 28px;
    color: hsl(var(--muted-foreground));
  }
  .composer-body {
    position: relative;
    min-width: 0;
    width: 100%;
  }
  .composer-actions {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .composer-upload-button,
  .composer-voice-button {
    min-width: 44px;
    min-height: 44px;
  }
  .composer-voice-button.is-listening {
    color: hsl(var(--primary));
    background: hsl(var(--primary) / 0.12);
  }
  .capability-input {
    flex: 1;
    min-width: 0;
  }
</style>
