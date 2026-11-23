<template>
  <form
    class="room-composer"
    :aria-label="t('composer.sendMessage')"
    novalidate
    @submit.prevent="submit"
  >
    <div v-if="replyTo" class="composer-reply">
      <AppIcon name="reply" />
      <span>
        {{ t("composer.replyTo") }}
        <strong>{{ memberDisplayName(replyToMember, replyTo.senderId, t("member.you")) }}</strong>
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
        <div v-if="topics.length" class="routing-row">
          <span class="routing-label">{{ t("sidebar.topics") }}</span>
          <AppCheckboxGroup
            v-model="topicIds"
            class="routing-options"
            :aria-label="t('composer.topics')"
            :disabled="sending"
            :invalid="showRecipientError"
            :described-by="showRecipientError ? 'routing-error' : undefined"
          >
            <AppCheckbox
              v-for="topic in topics"
              :key="topic.id"
              class="routing-choice"
              :data-topic="topic.id"
              :value="topic.id"
              :aria-label="t('composer.topic', { name: topic.name })"
              :aria-invalid="showRecipientError"
              :aria-describedby="showRecipientError ? 'routing-error' : undefined"
            >
              <span># {{ topic.name }}</span>
            </AppCheckbox>
          </AppCheckboxGroup>
        </div>
        <div class="routing-row">
          <span class="routing-label">{{ t("sidebar.members") }}</span>
          <AppCheckboxGroup
            v-model="mentionedMemberIds"
            class="routing-options"
            :aria-label="t('composer.mentions')"
            :disabled="sending"
            :invalid="showRecipientError"
            :described-by="showRecipientError ? 'routing-error' : undefined"
          >
            <AppCheckbox
              v-for="member in agentMembers"
              :key="member.id"
              class="recipient-choice"
              :value="member.id"
              :aria-label="`@ ${member.name}`"
              :aria-invalid="showRecipientError"
              :aria-describedby="showRecipientError ? 'routing-error' : undefined"
            >
              <MemberIdentity
                :member="member"
                :session-name="memberSessionName(member, members, sessions)"
                appearance="text"
              />
            </AppCheckbox>
          </AppCheckboxGroup>
        </div>
        <RoomModelPicker
          :room-id="roomId"
          :channel-id="channelId"
          :member="ready ? modelTarget(members, mentionedMemberIds) : undefined"
          :disabled="sending"
        />
        <p
          v-if="showRecipientError"
          id="routing-error"
          class="field-error routing-error"
          role="alert"
          :title="routingError"
        >
          {{ routingError }}
        </p>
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
          <div v-if="pickerOpen" class="capability-picker">
            <div class="capability-picker-heading">
              <span>{{ t(memberPicker ? "composer.selectMember" : "composer.selectSkill") }}</span>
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
                  <span aria-hidden="true">{{ option.type === "member" ? "@" : "$" }}</span>
                  <span class="capability-option-name">{{ option.label }}</span>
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
              <p v-if="!options.length && !catalog?.skillsLoading">{{ t("composer.noSkills") }}</p>
              <p v-for="(issue, index) in catalog?.issues" :key="index">
                {{ translateMessage(issue) }}
              </p>
            </div>
          </div>
        </div>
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
              :disabled="!ready || sending || Boolean(sendDisabledReason)"
              :loading-label="t('composer.sending')"
            >
              <template #icon><AppIcon name="enter" /></template>
              <span class="composer-send-label">{{ t("composer.send") }}</span>
            </AppButton>
          </span>
        </AppTooltip>
      </div>
      <p v-if="showContentError" id="content-error" class="field-error" role="alert">
        {{ contentError }}
      </p>
    </div>
  </form>
</template>

<script setup lang="ts">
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
  import type { ComposerQuery } from "@/domains/room/composerQuery";
  import RoomModelPicker from "@/domains/room/RoomModelPicker.vue";
  import { modelTarget } from "@/domains/room/useSessionModels";
  import type { ComposerCatalog } from "@/domains/room/useRoomCapabilities";
  import { memberSessionName } from "@/domains/room/memberSessionName";
  import { memberDisplayName } from "@/domains/room/memberDisplayName";
  import {
    inlineSkills,
    messageText,
    referencedCapabilities,
    withoutInlineSkills,
  } from "@/domains/room/inlineSkills";
  import type {
    CapabilityReference,
    MessageDraft,
    Member,
    RoomMessage,
    Session,
    SkillReference,
    Topic,
  } from "@/services/roomApi";

  const props = withDefaults(
    defineProps<{
      roomId: string;
      channelId: string;
      topics: Topic[];
      members: Member[];
      sessions: Session[];
      replyTo?: RoomMessage;
      sending: boolean;
      ready?: boolean;
      catalog?: ComposerCatalog;
      skillDescriptions?: ReadonlyMap<string, string>;
    }>(),
    {
      replyTo: undefined,
      catalog: undefined,
      ready: true,
      skillDescriptions: () => new Map(),
    },
  );
  const { t } = useI18n();
  const emit = defineEmits<{
    send: [message: MessageDraft];
    cancelReply: [];
    refreshCapabilities: [];
  }>();

  const draft = defineModel<ComposerDraft>("draft", {
    default: () => ({ content: "", topicIds: [], mentionedMemberIds: [] }),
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
  const topicIds = computed({
    get: () => draft.value.topicIds,
    set: (topicIds) => {
      draft.value = { ...draft.value, topicIds };
    },
  });
  const mentionedMemberIds = computed({
    get: () => draft.value.mentionedMemberIds,
    set: (mentionedMemberIds) => {
      draft.value = { ...draft.value, mentionedMemberIds };
    },
  });
  const attempted = ref(false);
  const insertionTooLong = ref(false);
  let capabilityRoomId = props.roomId;
  const knownSkills = new Map<string, SkillReference>();
  const editor = ref<InstanceType<typeof SkillMessageEditor>>();
  const composing = ref(false);
  const uploading = ref(false);
  const query = ref<ComposerQuery>();
  const activeIndex = ref(0);
  const pickerOpen = computed(() => Boolean(query.value && props.ready && !props.sending));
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
    insertionTooLong.value = false;
    draft.value = updateComposerContent(
      draft.value,
      content,
      capabilitiesForContent(content, skills),
      memberMentions,
      addedMemberIds,
    );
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
  const contentError = computed(() => {
    if (insertionTooLong.value || content.value.length > 6000) {
      return t("validation.contentTooLong");
    }
    const skills = new Set(
      draft.value.capabilities
        ?.filter((reference) => reference.type === "skill")
        .map((item) => item.id),
    );
    const inline = inlineSkills(content.value);
    if (inline.some((reference) => !skills.has(reference.id))) {
      return t("validation.skillReference");
    }
    if (!withoutInlineSkills(content.value).trim() && !inline.length) {
      return t("validation.content");
    }
    return undefined;
  });
  const showContentError = computed(
    () => Boolean(contentError.value) && (attempted.value || insertionTooLong.value),
  );
  const replyToMember = computed(() =>
    props.members.find((member) => member.id === props.replyTo?.senderId),
  );
  const agentMembers = computed(() =>
    props.members.filter((member) => member.kind === "agent" && !member.deletedAt),
  );
  const recipients = computed(() =>
    agentMembers.value.filter(
      (member) =>
        mentionedMemberIds.value.includes(member.id) ||
        member.topicIds.some((topicId) => topicIds.value.includes(topicId)),
    ),
  );
  const hasRecipients = computed(() => recipients.value.length > 0);
  const showRecipientError = computed(() => attempted.value && !hasRecipients.value);
  const routingError = computed(() =>
    topicIds.value.length || mentionedMemberIds.value.length
      ? t("validation.noRecipients")
      : t("validation.recipients"),
  );
  const sendDisabledReason = computed(() => {
    if (uploading.value) {
      return t("composer.imagesUploading");
    }
    if (contentError.value) {
      return contentError.value;
    }
    if (!hasRecipients.value) {
      return routingError.value;
    }
    return undefined;
  });

  watch(
    [() => props.topics, () => props.members, () => props.ready, () => props.sending],
    () => {
      if (!props.ready || props.sending) {
        return;
      }
      const validTopicIds = topicIds.value.filter((id) =>
        props.topics.some((topic) => topic.id === id),
      );
      const validMemberIds = mentionedMemberIds.value.filter((id) =>
        agentMembers.value.some((member) => member.id === id),
      );
      if (
        validTopicIds.length === topicIds.value.length &&
        validMemberIds.length === mentionedMemberIds.value.length
      ) {
        return;
      }
      draft.value = {
        ...draft.value,
        topicIds: validTopicIds,
        mentionedMemberIds: validMemberIds,
      };
    },
    { immediate: true },
  );

  function addTopic(topicId: string): void {
    if (props.sending || topicIds.value.includes(topicId)) {
      return;
    }
    if (!props.topics.some((topic) => topic.id === topicId && !topic.deletedAt)) {
      return;
    }
    topicIds.value = [...topicIds.value, topicId];
  }

  function selectOnlyMember(memberId: string): void {
    if (!props.ready || props.sending) {
      return;
    }
    if (!agentMembers.value.some((member) => member.id === memberId)) {
      return;
    }
    draft.value = { ...draft.value, topicIds: [], mentionedMemberIds: [memberId] };
  }

  function selectTopic(topicId?: string): void {
    if (props.sending) {
      return;
    }
    topicIds.value =
      topicId && props.topics.some((topic) => topic.id === topicId && !topic.deletedAt)
        ? [topicId]
        : [];
  }

  function selectMember(memberId?: string): void {
    if (props.sending) {
      return;
    }
    mentionedMemberIds.value =
      memberId && agentMembers.value.some((member) => member.id === memberId) ? [memberId] : [];
  }

  async function quote(message: RoomMessage): Promise<void> {
    draft.value = {
      ...draft.value,
      replyToMessageId: message.id,
      topicIds: message.topicIds.filter((id) => props.topics.some((topic) => topic.id === id)),
      mentionedMemberIds: message.mentionedMemberIds.filter((id) =>
        agentMembers.value.some((member) => member.id === id),
      ),
    };
    await nextTick();
    editor.value?.focus();
  }

  function submit(): void {
    if (!props.ready || props.sending || uploading.value) {
      return;
    }
    attempted.value = true;
    if (showContentError.value || showRecipientError.value) {
      return;
    }
    const capabilities = capabilitiesForContent(content.value);
    emit("send", {
      content: content.value.trim(),
      topicIds: [...topicIds.value],
      mentionedMemberIds: [...mentionedMemberIds.value],
      ...(capabilities.length ? { capabilities } : {}),
      ...(draft.value.replyToMessageId ? { replyToMessageId: draft.value.replyToMessageId } : {}),
    });
  }

  function onKeydown(event: KeyboardEvent): void {
    if (composing.value || event.isComposing || event.keyCode === 229 || event.shiftKey) {
      return;
    }
    if (pickerOpen.value) {
      if (event.key === "Escape") {
        event.preventDefault();
        editor.value?.dismissQuery();
        query.value = undefined;
        return;
      }
      if (["ArrowDown", "ArrowUp"].includes(event.key)) {
        event.preventDefault();
        activeIndex.value =
          (activeIndex.value + (event.key === "ArrowDown" ? 1 : -1) + options.value.length) %
          (options.value.length || 1);
        void nextTick(() =>
          document
            .getElementById(`capability-${activeIndex.value}`)
            ?.scrollIntoView?.({ block: "nearest" }),
        );
        return;
      }
      if (event.key === "Enter" || (event.key === "Tab" && options.value.length)) {
        event.preventDefault();
        const option = options.value[activeIndex.value];
        if (option) {
          selectOption(option);
        }
        return;
      }
    }
    if (event.key === "Enter") {
      event.preventDefault();
      submit();
    }
  }

  function reset(): void {
    query.value = undefined;
    attempted.value = false;
    insertionTooLong.value = false;
    editor.value?.focus();
  }

  defineExpose({ reset, quote, addTopic, selectOnlyMember, selectTopic, selectMember });
</script>

<style scoped>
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
