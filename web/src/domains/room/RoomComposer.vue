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
    <div v-if="isExpandedCollapsible" class="composer-expanded-bar">
      <span class="composer-expanded-hint">{{ expandedHeaderHint }}</span>
      <button
        type="button"
        class="icon-button composer-collapse-button"
        :aria-label="t('composer.collapse')"
        :title="t('composer.collapse')"
        @click="collapse"
      >
        <AppIcon name="chevron-down" />
      </button>
    </div>
    <div v-show="!isCollapsed" class="composer-body">
      <div v-if="replyTo" class="composer-reply">
        <AppIcon name="reply" />
        <span>
          {{ t("composer.replyTo") }}
          <strong>{{ displayMemberName(replyToMember, replyTo.senderId) }}</strong>
          · {{ messageText(replyTo.content, replyTo.capabilities) }}
        </span>
        <button
          type="button"
          class="icon-button"
          :aria-label="t('composer.cancelReply')"
          @click="$emit('cancelReply')"
        >
          <AppIcon name="close" />
        </button>
      </div>
      <div class="composer-fields">
        <fieldset class="composer-routing" :disabled="sending">
          <legend class="sr-only">{{ t("composer.routing") }}</legend>
          <div class="routing-row">
            <AppCheckboxGroup
              v-model="routingMemberIds"
              class="routing-options"
              :aria-label="t('composer.mentions')"
              :disabled="sending"
            >
              <AppCheckbox
                v-for="member in agentMembers"
                :key="member.id"
                class="recipient-choice"
                :value="member.id"
                :aria-label="member.name"
              >
                <MemberIdentity
                  :member="member"
                  :session-name="memberSessionName(member, members, sessions)"
                  :runtime="memberSessionRuntime(member, members, sessions)"
                  appearance="text"
                />
              </AppCheckbox>
            </AppCheckboxGroup>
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
              :key="roomId"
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
              :picker-open="pickerOpen"
              :active-descendant="
                pickerOpen && options[activeIndex] ? `capability-${activeIndex}` : undefined
              "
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
            <div
              v-if="pickerOpen"
              class="capability-picker"
              :class="{ 'member-picker': memberPicker }"
            >
              <div class="capability-picker-heading">
                <span>{{
                  t(memberPicker ? "composer.selectMember" : "composer.selectSkill")
                }}</span>
                <button
                  v-if="!memberPicker"
                  type="button"
                  class="icon-button"
                  :aria-label="t('composer.refreshSkills')"
                  :disabled="catalog?.skillsLoading"
                  @mousedown.prevent
                  @click="$emit('refreshCapabilities')"
                >
                  <AppIcon name="refresh" />
                </button>
              </div>
              <div
                id="capability-options"
                role="listbox"
                :aria-label="
                  t(memberPicker ? 'composer.availableMembers' : 'composer.availableSkills')
                "
              >
                <button
                  v-for="option in options"
                  :id="`capability-${option.index}`"
                  :key="option.id"
                  type="button"
                  role="option"
                  tabindex="-1"
                  class="capability-option"
                  :aria-selected="activeIndex === option.index"
                  @mousedown.prevent
                  @mouseenter="activeIndex = option.index"
                  @click="selectOption(option)"
                >
                  <span
                    class="capability-option-label"
                    :class="{ 'member-option-label': option.type === 'member' }"
                  >
                    <AppIcon
                      v-if="option.type === 'member'"
                      :name="option.icon"
                      class="member-marker"
                    />
                    <span v-else aria-hidden="true">/</span>
                    <span class="capability-option-name">{{ option.label }}</span>
                    <span
                      v-if="option.type === 'member' && option.model"
                      class="member-option-model"
                      :title="option.model"
                    >
                      {{ option.model }}
                    </span>
                  </span>
                  <span
                    v-if="option.type === 'skill' && option.description"
                    class="capability-option-description"
                  >
                    {{ option.description }}
                  </span>
                </button>
              </div>
              <div
                v-if="memberPicker && !options.length"
                class="capability-picker-status"
                role="status"
              >
                <p>{{ t("composer.noMembers") }}</p>
              </div>
              <div v-if="!memberPicker" class="capability-picker-status" role="status">
                <p v-if="catalog?.skillsLoading">{{ t("composer.loadingSkills") }}</p>
                <p v-if="!options.length && !catalog?.skillsLoading">
                  {{ t("composer.noSkills") }}
                </p>
                <p v-for="(issue, index) in catalog?.issues" :key="index">
                  {{ translateMessage(issue) }}
                </p>
              </div>
            </div>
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
                :key="channelId"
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
    </div>
  </form>
</template>

<script setup lang="ts">
  import { ImagePlus } from "@lucide/vue";
  import { computed, nextTick, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";
  import { translateMessage } from "@/i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppCheckbox from "@/components/AppCheckbox.vue";
  import AppCheckboxGroup from "@/components/AppCheckboxGroup.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppTooltip from "@/components/AppTooltip.vue";
  import MemberIdentity from "@/domains/room/MemberIdentity.vue";
  import CapabilityTags from "@/domains/room/CapabilityTags.vue";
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
  import { createComposerHistory, humanHistoryMessages } from "@/domains/room/composerHistory";
  import {
    composerPickerKeyAction,
    shouldOpenComposerPicker,
    type ComposerQuery,
  } from "@/domains/room/composerQuery";
  import { createComposerRouting } from "@/domains/room/composerRecipients";
  import { evaluateComposerValidation } from "@/domains/room/composerValidation";
  import RoomModelPicker from "@/domains/room/RoomModelPicker.vue";
  import { modelTarget } from "@/domains/room/useSessionModels";
  import type { ComposerCatalog } from "@/domains/room/useRoomCapabilities";
  import {
    memberMarkerIcon,
    memberSessionModel,
    memberSessionName,
    memberSessionRuntime,
  } from "@/domains/room/memberSessionName";
  import { useMemberDisplayName } from "@/domains/room/memberDisplayName";
  import { inlineSkills, messageText, referencedCapabilities } from "@/domains/room/inlineSkills";
  import { useBackHandler } from "@/services/mobileBack";
  import type {
    CapabilityReference,
    MessageDraft,
    Member,
    MemberGroup,
    RoomMessage,
    Session,
    SkillReference,
  } from "@/services/roomApi";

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
      ready?: boolean;
      collapsible?: boolean;
      catalog?: ComposerCatalog;
      skillDescriptions?: ReadonlyMap<string, string>;
    }>(),
    {
      replyTo: undefined,
      groups: () => [],
      messages: () => [],
      catalog: undefined,
      ready: true,
      collapsible: false,
      skillDescriptions: () => new Map(),
    },
  );
  const { t } = useI18n();
  const displayMemberName = useMemberDisplayName();
  const emit = defineEmits<{
    send: [message: MessageDraft];
    cancelReply: [];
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
  const resolvedRouting = computed(() => routing.value.resolve(draft.value));
  const routingMemberIds = computed({
    get: () => resolvedRouting.value.recipientIds,
    set: (memberIds) => {
      draft.value = {
        ...draft.value,
        ...routing.value.editMembers(draft.value, memberIds),
      };
    },
  });
  const attempted = ref(false);
  const insertionTooLong = ref(false);
  let capabilityRoomId = props.roomId;
  const knownSkills = new Map<string, SkillReference>();
  const history = createComposerHistory();
  const historyMessages = computed(() => humanHistoryMessages(props.messages, props.members));
  const editor = ref<InstanceType<typeof SkillMessageEditor>>();
  const imageInput = ref<HTMLInputElement>();
  const composing = ref(false);
  const uploading = ref(false);
  const query = ref<ComposerQuery>();
  const activeIndex = ref(0);
  const pickerOpen = computed(() =>
    shouldOpenComposerPicker({
      query: query.value,
      ready: props.ready,
      sending: props.sending,
      optionCount: options.value.length,
      skillsLoading: props.catalog?.skillsLoading,
      hasSkillIssues: Boolean(props.catalog?.issues.length),
    }),
  );
  const memberPicker = computed(() => query.value?.kind === "member");
  const options = computed(() => {
    const search = query.value?.text.toLocaleLowerCase() ?? "";
    if (memberPicker.value) {
      return agentMembers.value
        .filter((member) => member.name.toLocaleLowerCase().includes(search))
        .map((member, index) => ({
          type: "member" as const,
          id: member.id,
          label: member.name,
          icon: memberMarkerIcon(
            member,
            memberSessionRuntime(member, props.members, props.sessions),
          ),
          model: memberSessionModel(member, props.members, props.sessions),
          index,
        }));
    }
    return (props.catalog?.skills ?? [])
      .filter((skill) => skill.enabled)
      .map((skill) => ({
        type: skill.type,
        id: skill.id,
        name: skill.name,
        label: skill.displayName,
        description: `${skill.source}${skill.pluginId ? ` · ${skill.pluginId}` : ""} · ${skill.description}`,
      }))
      .filter((option) =>
        `${option.name} ${option.label} ${option.description}`.toLocaleLowerCase().includes(search),
      )
      .map((option, index) => ({ ...option, index }));
  });
  const skillQueryActive = computed(
    () =>
      (pickerOpen.value && !memberPicker.value) ||
      Boolean(props.ready && !props.sending && query.value?.kind === "skill"),
  );
  watch(
    skillQueryActive,
    (active) => {
      if (active) {
        emit("ensureCapabilities");
      }
    },
    { immediate: true },
  );
  watch(options, () => {
    activeIndex.value = 0;
  });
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

  function selectOption(option: (typeof options.value)[number]): void {
    if (!pickerOpen.value) {
      return;
    }
    if (option.type === "member") {
      const member = agentMembers.value.find((candidate) => candidate.id === option.id);
      if (member) {
        editor.value?.insertMember(member);
      }
      return;
    }
    insertionTooLong.value = false;
    editor.value?.insertSkill(option);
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
      replyToSenderName: props.replyTo
        ? displayMemberName(replyToMember.value, props.replyTo.senderId)
        : undefined,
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
  const expandedHeaderHint = computed(() => {
    if (selectedRecipientNames.value.length) {
      return t("composer.collapsedRecipients", {
        targets: selectedRecipientNames.value.map((name) => `@${name}`).join(" "),
      });
    }
    return t("composer.sendMessage");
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

  function selectOnlyMember(memberId: string): void {
    if (routing.value.eligibleIds.has(memberId)) {
      selectMember(memberId);
    }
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
    const pickerAction = composerPickerKeyAction({
      pickerOpen: pickerOpen.value,
      kind: query.value?.kind,
      optionCount: options.value.length,
      key: event.key,
    });
    if (pickerAction) {
      event.preventDefault();
      if (pickerAction === "dismiss") {
        editor.value?.dismissQuery();
        query.value = undefined;
      } else if (pickerAction === "move") {
        activeIndex.value =
          (activeIndex.value + (event.key === "ArrowDown" ? 1 : -1) + options.value.length) %
          options.value.length;
        void nextTick(() =>
          document
            .getElementById(`capability-${activeIndex.value}`)
            ?.scrollIntoView?.({ block: "nearest" }),
        );
      } else if (pickerAction === "select") {
        const option = options.value[activeIndex.value];
        if (option) {
          selectOption(option);
        }
      }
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
        historyMessages.value,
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
  .composer-expanded-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    min-height: 32px;
    margin-bottom: 2px;
  }
  .composer-expanded-hint {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .composer-collapse-button {
    flex: none;
    width: 32px;
    height: 32px;
    min-width: 32px;
    min-height: 32px;
    color: hsl(var(--muted-foreground));
  }
  .composer-body {
    min-width: 0;
    width: 100%;
  }
  .composer-actions {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .composer-upload-button {
    min-width: 44px;
    min-height: 44px;
  }
  .capability-input {
    position: relative;
    flex: 1;
    min-width: 0;
  }
  .capability-picker {
    position: absolute;
    z-index: 20;
    bottom: calc(100% + 8px);
    left: 0;
    width: 100%;
    min-width: min(260px, calc(100cqw - 64px));
    max-height: 320px;
    overflow-y: auto;
    border: 1px solid hsl(var(--border));
    border-radius: 6px;
    background: hsl(var(--popover));
    color: hsl(var(--popover-foreground));
    box-shadow: 0 6px 20px hsl(var(--foreground) / 0.1);
  }
  .capability-picker.member-picker {
    width: min(100%, 240px);
    min-width: 0;
  }
  .capability-picker-heading {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 6px 12px;
  }
  .capability-picker-status {
    padding: 4px 12px;
    color: hsl(var(--muted-foreground));
  }
  .capability-option {
    display: block;
    width: 100%;
    padding: 8px 12px;
    text-align: left;
  }
  .capability-option[aria-selected="true"] {
    background: hsl(var(--accent));
    color: hsl(var(--accent-foreground));
  }
  .capability-option[aria-selected="true"] :deep(.member-marker) {
    color: currentColor;
  }
  .capability-option[aria-selected="true"] .member-option-model {
    color: currentColor;
    opacity: 0.78;
  }
  .capability-option-label,
  .capability-option-description {
    display: block;
  }
  .capability-option-label {
    overflow-wrap: anywhere;
  }
  .member-option-label {
    display: flex;
    min-width: 0;
    align-items: center;
    gap: 6px;
    overflow: hidden;
    white-space: nowrap;
  }
  .capability-option-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: inherit;
  }
  .member-option-label .capability-option-name {
    flex: 0 0 auto;
    max-width: 55%;
  }
  .member-option-model {
    flex: 1 1 0;
    min-width: 0;
    margin-inline-start: auto;
    overflow: hidden;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    text-align: right;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .member-option-label :deep(.member-marker) {
    flex-shrink: 0;
  }
  .capability-option-description {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--muted-foreground));
  }

  @container conversation (max-width: 600px) {
    .capability-picker {
      max-height: min(320px, 50dvh);
    }
  }
</style>
