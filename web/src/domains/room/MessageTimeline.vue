<template>
  <span v-if="loading || refreshing" class="sr-only" role="status">{{
    t(loading ? "timeline.loading" : "timeline.refreshing")
  }}</span>
  <div class="message-timeline-shell">
    <div
      ref="timeline"
      class="message-timeline"
      :aria-busy="loading || refreshing || loadingOlder || loadingNewer"
      :aria-label="t('timeline.label')"
      @scroll="sticky.scheduleSyncPinned"
      @load.capture="onImageLoad"
      @error.capture="onImageError"
    >
      <MessageTimelineSkeleton v-if="loading" :visible="skeletonVisible" />
      <div v-else-if="unavailable" class="timeline-placeholder">
        {{ t("timeline.unavailable") }}
      </div>
      <div v-else-if="messages.length === 0 && !hasAfterMessages" class="timeline-placeholder">
        <slot name="empty">
          <span class="empty-icon"><AppIcon name="chat" /></span>
          <h3>{{ t(searching ? "timeline.noMatches" : "timeline.empty") }}</h3>
        </slot>
      </div>
      <div
        v-else
        ref="timelineContent"
        class="message-timeline-content"
        @contextmenu="handleTimelineContextMenu"
      >
        <div v-if="hasMore && messages.length > 0" class="timeline-page-actions">
          <AppButton
            variant="plain"
            :loading="loadingOlder"
            :loading-label="t('common.loading')"
            @click="$emit('loadOlder')"
          >
            {{ t("timeline.older") }}
          </AppButton>
        </div>
        <MessageRow
          v-for="row in rows"
          :key="row.key"
          v-memo="[
            row.message,
            row.message.directMeta,
            row.message.directMeta?.steps?.length,
            row.message.directMeta?.durationMs,
            row.isOptimistic,
            row.authorName,
            row.sourceChannel?.id,
            row.sourceChannel?.label,
            row.sourceChannel?.navigable,
            row.status?.stage,
            row.status?.tone,
            row.showDateDivider,
            row.showMinuteDivider,
            row.dateLabel,
            row.minuteLabel,
            row.isSelected,
            Boolean(
              activeActivityMemberId && row.authorActionMember?.id === activeActivityMemberId,
            ),
            row.recipientLiveSignature,
            row.isSpeaking,
            row.isMenuOpen,
            row.isCollapsed,
            row.showCollapseToggle,
            row.isJumpTarget,
            row.renderedContent,
            row.referenceLabel,
            locale,
            speechSupported,
            readonly,
            busy,
            directMode,
            showDirectFilterAction,
            showDetailsAction,
            showDeleteAction,
            membersById,
            sessionsById,
            skillDescriptions,
            interruptingMemberIds,
            resumingMemberIds,
            closingSessionMemberIds,
          ]"
          :message="row.message"
          :is-optimistic="row.isOptimistic"
          :show-date-divider="row.showDateDivider"
          :date-label="row.dateLabel"
          :show-minute-divider="row.showMinuteDivider"
          :minute-label="row.minuteLabel"
          :is-selected="row.isSelected"
          :is-activity-open="
            Boolean(activeActivityMemberId && row.authorActionMember?.id === activeActivityMemberId)
          "
          :is-speaking="row.isSpeaking"
          :is-menu-open="row.isMenuOpen"
          :is-collapsed="row.isCollapsed"
          :show-collapse-toggle="row.showCollapseToggle"
          :is-jump-target="row.isJumpTarget"
          :is-user="row.isUser"
          :author-name="row.authorName"
          :author-member="row.authorMember"
          :author-action-member="row.authorActionMember"
          :author-session-name="row.authorSessionName"
          :author-runtime="row.authorRuntime"
          :source-channel="row.sourceChannel"
          :recipients="row.recipients"
          :status="row.status"
          :rendered-content="row.renderedContent"
          :remaining-capabilities="row.remainingCapabilities"
          :skill-descriptions="skillDescriptions"
          :reference-label="row.referenceLabel"
          :readonly="Boolean(readonly)"
          :busy="busy"
          :direct-mode="directMode"
          :show-direct-filter-action="showDirectFilterAction"
          :show-details-action="showDetailsAction"
          :show-delete-action="showDeleteAction"
          :speech-supported="speechSupported"
          :interrupting-member-ids="interruptingMemberIds"
          :resuming-member-ids="resumingMemberIds"
          :closing-session-member-ids="closingSessionMemberIds"
          @select="$emit('select', $event)"
          @copy="copyMessage"
          @reply="$emit('reply', $event)"
          @toggle-speak="toggleSpeakMessage"
          @menu-open-change="setMessageMenuOpen"
          @view-message-details="$emit('viewMessageDetails', $event)"
          @copy-link="$emit('copyLink', $event)"
          @export-message="$emit('exportMessage', $event)"
          @delete-message="$emit('deleteMessage', $event)"
          @reference="$emit('reference', $event)"
          @toggle-collapse="toggleMessageCollapsed"
          @content-click="onMessageContentClick"
          @content-keydown="onMessageContentKeydown"
          @message-member="$emit('messageMember', $event)"
          @filter-member-messages="$emit('filterMemberMessages', $event)"
          @view-member-details="$emit('viewMemberDetails', $event)"
          @open-activity="$emit('openActivity', $event)"
          @toggle-activity="$emit('toggleActivity', $event)"
          @interrupt-member="$emit('interruptMember', $event)"
          @resume-member="$emit('resumeMember', $event)"
          @toggle-hosting-mode="$emit('toggleHostingMode', $event)"
          @edit-member="$emit('editMember', $event)"
          @close-member-session="$emit('closeMemberSession', $event)"
          @delete-member="$emit('deleteMember', $event)"
          @select-channel="$emit('selectChannel', $event)"
        />
        <slot name="after-messages" />
        <div v-if="hasNewer" class="timeline-page-actions">
          <AppButton
            variant="plain"
            :loading="loadingNewer"
            :loading-label="t('common.loading')"
            @click="$emit('loadNewer')"
          >
            {{ t("timeline.newer") }}
          </AppButton>
          <AppButton variant="plain" :disabled="loadingNewer" @click="$emit('latest')">{{
            t("timeline.latest")
          }}</AppButton>
        </div>
      </div>
    </div>
    <button
      v-if="showScrollToBottom"
      type="button"
      class="timeline-scroll-bottom-btn"
      :class="{ 'has-new': unreadCount > 0 || hasNewer }"
      :aria-label="scrollToBottomLabel"
      @click="handleScrollToBottomClick"
    >
      <span
        v-if="unreadCount > 0 || hasNewer"
        class="timeline-scroll-bottom-dot"
        aria-hidden="true"
      />
      <AppIcon name="arrow-down" />
      <span>{{ scrollToBottomLabel }}</span>
    </button>
  </div>
  <ImageLightbox
    :open="lightboxOpen"
    :images="lightboxImages"
    :initial-index="lightboxIndex"
    @close="lightboxOpen = false"
  />
</template>

<script setup lang="ts">
  import { copyText } from "@/utils/clipboard";
  import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
  import { constrainMessageClickSelection } from "@/domains/room/messageTextSelection";
  import { isMessageCollapsible } from "@/domains/room/messageCollapse";
  import { isTimelineAtEnd, useTimelineStickyBottom } from "@/domains/room/useTimelineStickyBottom";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import ImageLightbox from "@/components/ImageLightbox.vue";
  import {
    collectMessageLightboxImages,
    type LightboxImage,
  } from "@/components/imageLightboxState";
  import MessageRow from "@/domains/room/MessageRow.vue";
  import MessageTimelineSkeleton from "@/domains/room/MessageTimelineSkeleton.vue";
  import { deliveryStage } from "@/domains/room/deliveryStage";
  import { useMemberDisplayName } from "@/domains/room/memberDisplayName";
  import {
    buildMessageContextMenuItems,
    downloadSafeMessageImage,
    normalizeTargetElement,
    openSafeExternalLink,
    resolveMessageContextHit,
    type WorkspaceFileLinkPayload,
  } from "@/domains/room/messageContextMenu";
  import type { MemberMenuActionKey } from "@/domains/room/memberSidebarAction";
  import { orderResourceIds } from "@/domains/room/orderResourceIds";
  import { messageText } from "@/domains/room/inlineSkills";
  import { isOptimisticMessage, lastConfirmedSeq } from "@/domains/room/optimisticMessage";
  import { renderMessage, type WorkspaceImageContext } from "@/domains/room/messageMarkdown";
  import type { HighlightKeywordInput } from "@/domains/room/roomSearchHighlight";
  import type { Channel } from "@/services/channelApi";
  import { onContextMenuOpen, openContextMenuFromEvent } from "@/services/contextMenu";
  import type { AgentRuntime, Member, RoomMessage, Session } from "@/services/roomApi";
  import { resolveRecipientLiveActivities } from "@/domains/room/recipientLiveActivity";
  import { isAgentRuntime } from "@/services/runtimeRegistry";
  import { useSpeechPlayback } from "@/services/speechPlayback";
  import type { LiveMemberActivityProgress } from "@/stores/memberActivity";
  import { usePreferencesStore } from "@/stores/preferences";
  import { useToastsStore } from "@/stores/toasts";
  import { formatDate, formatMinute, sameLocalDay } from "@/utils/time";

  const props = withDefaults(
    defineProps<{
      readonly?: boolean;
      directMode?: boolean;
      showDirectFilterAction?: boolean;
      showDetailsAction?: boolean;
      showDeleteAction?: boolean;
      hasAfterMessages?: boolean;
      channelId?: string;
      channels?: Channel[];
      channelKey?: string;
      jumpTargetMessageId?: string;
      messages: RoomMessage[];
      members: Member[];
      sessions: Session[];
      skillDescriptions?: ReadonlyMap<string, string>;
      selectedMessageId?: string;
      activeActivityMemberId?: string;
      liveProgressBySession?: Readonly<Record<string, LiveMemberActivityProgress>>;
      highlightKeyword?: HighlightKeywordInput;
      loading: boolean;
      skeletonVisible?: boolean;
      refreshing?: boolean;
      searching?: boolean;
      unavailable: boolean;
      hasMore: boolean;
      hasNewer: boolean;
      loadingOlder: boolean;
      loadingNewer?: boolean;
      busy?: boolean;
      interruptingMemberIds?: readonly string[];
      resumingMemberIds?: readonly string[];
      closingSessionMemberIds?: readonly string[];
      workspaceLinksEnabled?: boolean;
      workspaceImageContext?: WorkspaceImageContext;
      canOpenLocalActions?: boolean;
    }>(),
    {
      directMode: false,
      showDirectFilterAction: true,
      showDetailsAction: true,
      showDeleteAction: true,
      hasAfterMessages: false,
      channelId: "",
      channels: () => [],
      channelKey: undefined,
      jumpTargetMessageId: undefined,
      selectedMessageId: undefined,
      activeActivityMemberId: undefined,
      liveProgressBySession: () => ({}),
      highlightKeyword: undefined,
      searching: false,
      refreshing: false,
      loadingNewer: false,
      skeletonVisible: true,
      skillDescriptions: () => new Map(),
      busy: false,
      interruptingMemberIds: () => [],
      resumingMemberIds: () => [],
      closingSessionMemberIds: () => [],
      workspaceLinksEnabled: false,
      workspaceImageContext: undefined,
      canOpenLocalActions: false,
    },
  );
  const emit = defineEmits<{
    reply: [message: RoomMessage];
    copyLink: [message: RoomMessage];
    reference: [messageId: string];
    select: [messageId: string];
    viewMessageDetails: [message: RoomMessage];
    exportMessage: [message: RoomMessage];
    deleteMessage: [message: RoomMessage];
    messageMember: [member: Member];
    filterMemberMessages: [member: Member];
    viewMemberDetails: [member: Member];
    openActivity: [member: Member];
    toggleActivity: [member: Member];
    interruptMember: [member: Member];
    resumeMember: [member: Member];
    toggleHostingMode: [member: Member];
    editMember: [member: Member];
    closeMemberSession: [member: Member];
    deleteMember: [member: Member];
    selectChannel: [channelId: string];
    loadOlder: [];
    loadNewer: [];
    latest: [];
    openWorkspaceFile: [payload: WorkspaceFileLinkPayload];
    openWorkspaceFileExternal: [payload: WorkspaceFileLinkPayload];
  }>();

  const timeline = ref<HTMLElement>();
  const timelineContent = ref<HTMLElement>();
  const lightboxOpen = ref(false);
  const lightboxImages = ref<LightboxImage[]>([]);
  const lightboxIndex = ref(0);
  const collapsedIds = ref<Set<string>>(new Set());
  const openMessageMenuId = ref<string | null>(null);
  const unreadCount = ref(0);

  function setMessageMenuOpen(messageId: string, open: boolean): void {
    if (open) {
      openMessageMenuId.value = messageId;
    } else if (openMessageMenuId.value === messageId) {
      openMessageMenuId.value = null;
    }
  }
  const sticky = useTimelineStickyBottom(
    () => timeline.value,
    scrollToEnd,
    () => timelineContent.value,
  );
  watch(
    timelineContent,
    () => {
      sticky.syncContentObserver();
    },
    { flush: "post" },
  );
  const { locale, t } = useI18n();
  const displayMemberName = useMemberDisplayName();
  const preferences = usePreferencesStore();
  const speech = useSpeechPlayback();
  const toasts = useToastsStore();
  const codeCopyTimers = new Map<HTMLButtonElement, ReturnType<typeof setTimeout>>();

  function latestMessageSeq(messages: readonly RoomMessage[]): number {
    return lastConfirmedSeq(messages);
  }

  let lastChannelKey = props.channelKey;
  let lastTailSeq = latestMessageSeq(props.messages);

  watch(
    () => [props.channelKey, props.messages] as const,
    ([channelKey, messages]) => {
      const nextTailSeq = latestMessageSeq(messages);
      if (channelKey !== lastChannelKey) {
        lastChannelKey = channelKey;
        collapsedIds.value = new Set();
        openMessageMenuId.value = null;
        lightboxOpen.value = false;
        unreadCount.value = 0;
        sticky.markPinned(true);
        lastTailSeq = nextTailSeq;
        return;
      }
      if (
        openMessageMenuId.value !== null &&
        !messages.some((item) => item.id === openMessageMenuId.value)
      ) {
        openMessageMenuId.value = null;
      }
      if (messages.length === 0) {
        unreadCount.value = 0;
        lastTailSeq = 0;
        return;
      }
      if (lastTailSeq === 0) {
        lastTailSeq = nextTailSeq;
        return;
      }
      if (nextTailSeq > lastTailSeq) {
        const added = messages.filter(
          (item) => !isOptimisticMessage(item) && item.seq > lastTailSeq,
        ).length;
        if (added > 0 && (!sticky.pinned.value || props.hasNewer)) {
          unreadCount.value += added;
        }
        lastTailSeq = nextTailSeq;
      } else if (nextTailSeq < lastTailSeq && props.loading) {
        lastTailSeq = nextTailSeq;
      }
    },
  );

  watch(
    () => props.jumpTargetMessageId,
    (targetId) => {
      if (targetId && collapsedIds.value.has(targetId)) {
        const next = new Set(collapsedIds.value);
        next.delete(targetId);
        collapsedIds.value = next;
      }
    },
    { immediate: true },
  );

  watch(
    () => sticky.pinned.value && !props.hasNewer,
    (atLatestEnd) => {
      if (atLatestEnd) {
        unreadCount.value = 0;
      }
    },
  );

  const showScrollToBottom = computed(
    () =>
      !props.loading &&
      (props.messages.length > 0 || props.hasAfterMessages) &&
      (sticky.isScrolledAway(120) || props.hasNewer),
  );

  const scrollToBottomLabel = computed(() => {
    if (unreadCount.value > 0) {
      return t("timeline.scrollToBottomNewCount", { count: unreadCount.value });
    }
    if (props.hasNewer) {
      return t("timeline.scrollToBottomNew");
    }
    return t("timeline.scrollToBottom");
  });

  function toggleMessageCollapsed(messageId: string): void {
    const next = new Set(collapsedIds.value);
    if (next.has(messageId)) {
      next.delete(messageId);
    } else {
      next.add(messageId);
    }
    collapsedIds.value = next;
  }

  function handleScrollToBottomClick(): void {
    unreadCount.value = 0;
    if (props.hasNewer) {
      emit("latest");
      return;
    }
    scrollToEnd();
  }

  function toggleSpeakMessage(message: RoomMessage): void {
    speech.toggleMessageSpeech(message.id, message.content, locale.value);
  }
  const speechSupported = computed(() => speech.isSupported());
  const baseRows = computed(() => {
    void locale.value;
    const confirmedPublicationCounts = new Map<string, number>();
    for (const message of props.messages) {
      if (!isOptimisticMessage(message) && message.publicationId) {
        confirmedPublicationCounts.set(
          message.publicationId,
          (confirmedPublicationCounts.get(message.publicationId) ?? 0) + 1,
        );
      }
    }
    return props.messages.map((message, index) => {
      const isOptimistic = isOptimisticMessage(message);
      const pubId = message.publicationId;
      const key =
        pubId && (isOptimistic || confirmedPublicationCounts.get(pubId) === 1)
          ? `pub:${pubId}`
          : message.id;
      const rendered = renderMessage(message.content, message.capabilities, {
        imageFailureText: t("timeline.imageFailed"),
        skillDescriptions: props.skillDescriptions,
        highlightKeyword: props.highlightKeyword,
        copyCodeLabel: t("timeline.copyCode"),
        copyCodeAriaLabel: t("timeline.copyCodeAria"),
        enableWorkspaceFileLinks: props.workspaceLinksEnabled,
        workspaceImageContext: props.workspaceImageContext,
      });
      const collapsibleByContent = isMessageCollapsible(message.content, {
        highlightKeyword: props.highlightKeyword,
      });
      const showDateDivider = startsNewDay(index);
      const showMinuteDivider = startsNewMinute(index);
      const authorActionMember = findMember(message.senderId);
      const recipients = recipientIds(message).map((memberId) => ({
        id: memberId,
        member: identityMember(memberId),
        actionMember: findMember(memberId),
        sessionName: sessionName(memberId),
        runtime: sessionRuntime(memberId),
      }));
      return {
        key,
        message,
        isOptimistic,
        showDateDivider,
        dateLabel: showDateDivider ? formatDate(message.createdAt) : "",
        showMinuteDivider,
        minuteLabel: showMinuteDivider ? formatMinute(message.createdAt) : "",
        isUser:
          authorActionMember?.kind === "human" ||
          Boolean(
            props.directMode &&
            !message.directMeta?.runtime &&
            message.messageKind !== "system_notice",
          ),
        authorName: senderMemberName(message),
        authorMember: senderIdentityMember(message),
        authorActionMember,
        authorSessionName: sessionName(message.senderId),
        authorRuntime: sessionRuntime(message.senderId, message),
        sourceChannel: resolveSourceChannel(message),
        recipients,
        status: isOptimistic ? undefined : deliverySummary(message),
        renderedContent: rendered.html,
        remainingCapabilities: rendered.remainingCapabilities,
        collapsibleByContent,
        referenceLabel: message.replyToMessageId ? referenceLabel(message.replyToMessageId) : "",
      };
    });
  });

  const recipientLiveActivities = computed(() =>
    resolveRecipientLiveActivities({
      directMode: props.directMode,
      channelId: props.channelId,
      messages: props.messages,
      members: props.members,
      liveProgressBySession: props.liveProgressBySession,
    }),
  );

  const rows = computed(() => {
    const selectedId = props.selectedMessageId;
    const activeMemberId = props.activeActivityMemberId;
    const speakingId = speech.speakingMessageId.value;
    const openMenuId = openMessageMenuId.value;
    const jumpTargetId = props.jumpTargetMessageId;
    const collapsed = collapsedIds.value;
    const liveActivitiesByMessage = recipientLiveActivities.value;
    return baseRows.value.map((base) => {
      const id = base.message.id;
      const isJumpTarget = !base.isOptimistic && id === jumpTargetId;
      const isCollapsed = base.collapsibleByContent && collapsed.has(id) && !isJumpTarget;
      const liveForMessage = liveActivitiesByMessage.get(id);
      let recipients = base.recipients;
      let recipientLiveSignature = "";
      if (liveForMessage && liveForMessage.size > 0 && base.recipients.length > 0) {
        const signatureParts: string[] = [];
        recipients = base.recipients.map((recipient) => {
          const liveActivity = liveForMessage.get(recipient.id);
          if (!liveActivity) {
            return recipient;
          }
          const isActivityOpen = Boolean(
            activeMemberId && recipient.actionMember?.id === activeMemberId,
          );
          signatureParts.push(
            `${recipient.id}:${liveActivity.stepCount}@${liveActivity.startedAt}:${isActivityOpen ? 1 : 0}`,
          );
          return {
            ...recipient,
            liveActivity,
            isActivityOpen,
          };
        });
        recipientLiveSignature = signatureParts.join("|");
      }
      return {
        ...base,
        recipients,
        recipientLiveSignature,
        isSelected: !base.isOptimistic && id === selectedId,
        isSpeaking: !base.isOptimistic && speakingId === id,
        isMenuOpen: !base.isOptimistic && openMenuId === id,
        isJumpTarget,
        isCollapsed,
        showCollapseToggle: base.collapsibleByContent,
      };
    });
  });
  let previousScroll = 0;

  function resetCodeCopyButton(button: HTMLButtonElement): void {
    const existingTimer = codeCopyTimers.get(button);
    if (existingTimer !== undefined) {
      clearTimeout(existingTimer);
      codeCopyTimers.delete(button);
    }
    delete button.dataset.copied;
    const label = button.querySelector<HTMLElement>(".message-code-copy-label");
    if (label) {
      label.textContent = t("timeline.copyCode");
    }
  }

  async function copyCodeBlock(button: HTMLButtonElement): Promise<void> {
    const codeText =
      button.closest(".message-code-block")?.querySelector("pre code")?.textContent ?? "";
    try {
      await copyText(codeText);
      const existingTimer = codeCopyTimers.get(button);
      if (existingTimer !== undefined) {
        clearTimeout(existingTimer);
      }
      button.dataset.copied = "true";
      const label = button.querySelector<HTMLElement>(".message-code-copy-label");
      if (label) {
        label.textContent = t("timeline.codeCopied");
      }
      const timer = setTimeout(() => {
        resetCodeCopyButton(button);
      }, 1800);
      codeCopyTimers.set(button, timer);
      toasts.success({ key: "notice.copied" });
    } catch {
      toasts.error({ key: "notice.copyFailed" });
    }
  }

  function tryEmitWorkspaceFileLink(event: Event): boolean {
    const fileLink =
      props.workspaceLinksEnabled && event.target instanceof Element
        ? event.target.closest<HTMLElement>("[data-workspace-file-path]")
        : null;
    if (!fileLink) {
      return false;
    }
    const path = fileLink.dataset.workspaceFilePath;
    if (!path) {
      return false;
    }
    event.preventDefault();
    event.stopPropagation();
    const rawLine = fileLink.dataset.workspaceFileLine;
    const rawCol = fileLink.dataset.workspaceFileColumn;
    const line = rawLine ? Number(rawLine) : undefined;
    const column = rawCol ? Number(rawCol) : undefined;
    emit("openWorkspaceFile", {
      path,
      ...(line && Number.isInteger(line) && line >= 1 ? { line } : {}),
      ...(column && Number.isInteger(column) && column >= 1 ? { column } : {}),
    });
    return true;
  }

  function onMessageContentKeydown(event: KeyboardEvent): void {
    tryEmitWorkspaceFileLink(event);
  }

  function onMessageContentClick(event: MouseEvent): void {
    const copyButton =
      event.target instanceof Element
        ? event.target.closest<HTMLButtonElement>("button[data-code-copy]")
        : null;
    if (copyButton) {
      event.stopPropagation();
      void copyCodeBlock(copyButton);
      return;
    }
    if (tryEmitWorkspaceFileLink(event)) {
      return;
    }
    if (event.target instanceof HTMLImageElement && event.target.closest(".message-image-frame")) {
      const article = event.target.closest("article");
      if (article) {
        const collected = collectMessageLightboxImages(article, event.target);
        if (collected) {
          event.stopPropagation();
          lightboxImages.value = collected.images;
          lightboxIndex.value = collected.index;
          lightboxOpen.value = true;
          return;
        }
      }
    }
    constrainMessageClickSelection(event);
  }

  function onImageLoad(event: Event): void {
    if (!(event.target instanceof HTMLImageElement)) {
      return;
    }
    sticky.handleContentResize();
  }

  function onImageError(event: Event): void {
    if (!(event.target instanceof HTMLImageElement)) {
      return;
    }
    const frame = event.target.closest(".message-image-frame");
    const failure = frame?.querySelector<HTMLElement>(".message-image-failure");
    if (failure) {
      event.target.hidden = true;
      failure.hidden = false;
    }
  }
  let previousHeight = 0;

  function rememberScroll(): void {
    previousScroll = timeline.value?.scrollTop ?? 0;
    previousHeight = timeline.value?.scrollHeight ?? 0;
  }

  function restoreScroll(): void {
    if (timeline.value) {
      timeline.value.scrollTop = previousScroll + timeline.value.scrollHeight - previousHeight;
      sticky.markPinned(isAtEnd());
    }
  }

  function capturePosition() {
    const element = timeline.value;
    if (!element) {
      return undefined;
    }
    const top = element.getBoundingClientRect().top;
    const anchor = Array.from(element.querySelectorAll<HTMLElement>("article")).find(
      (article) => article.getBoundingClientRect().bottom > top,
    );
    return {
      messageId: anchor?.dataset.messageId,
      offset: anchor ? anchor.getBoundingClientRect().top - top : 0,
      scrollTop: element.scrollTop,
      atEnd: isAtEnd(),
    };
  }

  function restorePosition(position: NonNullable<ReturnType<typeof capturePosition>>): void {
    const element = timeline.value;
    if (!element) {
      return;
    }
    if (position.atEnd) {
      scrollToEnd();
      return;
    }
    const anchor = Array.from(element.querySelectorAll<HTMLElement>("article")).find(
      (article) => article.dataset.messageId === position.messageId,
    );
    if (anchor) {
      element.scrollTop +=
        anchor.getBoundingClientRect().top - element.getBoundingClientRect().top - position.offset;
      sticky.markPinned(isAtEnd());
    } else {
      element.scrollTop = position.scrollTop;
      sticky.markPinned(isAtEnd());
    }
  }

  const membersById = computed(() => new Map(props.members.map((member) => [member.id, member])));
  const channelsById = computed(
    () => new Map(props.channels.map((channel) => [channel.id, channel])),
  );
  const sessionsById = computed(
    () => new Map(props.sessions.map((session) => [session.id, session])),
  );
  const messagesById = computed(
    () => new Map(props.messages.map((message) => [message.id, message])),
  );
  const rowsById = computed(() => new Map(rows.value.map((row) => [row.message.id, row])));

  async function copyValueWithToast(text: string, successKey = "notice.copied"): Promise<void> {
    try {
      await copyText(text);
      toasts.success({ key: successKey });
    } catch {
      toasts.error({ key: "notice.copyFailed" });
    }
  }

  async function copyMemberSessionId(member: Member): Promise<void> {
    const sessionId = member.sessionId?.trim();
    if (!sessionId) {
      return;
    }
    await copyValueWithToast(sessionId, "sidebar.sessionIdCopied");
  }

  function handleMemberContextAction(key: MemberMenuActionKey, member: Member): void {
    switch (key) {
      case "viewDetails":
        emit("viewMemberDetails", member);
        return;
      case "sendMessage":
        emit("messageMember", member);
        return;
      case "filterMessages":
        emit("filterMemberMessages", member);
        return;
      case "copySessionId":
        void copyMemberSessionId(member);
        return;
      case "activity":
        emit("openActivity", member);
        return;
      case "interrupt":
        emit("interruptMember", member);
        return;
      case "toggleHostingMode":
        emit("toggleHostingMode", member);
        return;
      case "edit":
        emit("editMember", member);
        return;
      case "resume":
        emit("resumeMember", member);
        return;
      case "closeSession":
        emit("closeMemberSession", member);
        return;
      case "delete":
        emit("deleteMember", member);
        return;
    }
  }

  async function handleDownloadImage(src: string, alt: string): Promise<void> {
    try {
      await downloadSafeMessageImage(src, alt);
    } catch {
      toasts.error({ key: "timeline.downloadImageFailed" });
    }
  }

  function handleTimelineContextMenu(event: MouseEvent): void {
    const target = normalizeTargetElement(event.target);
    const article =
      target && typeof target.closest === "function" ? target.closest("[data-message-id]") : null;
    if (!article) {
      return;
    }
    const messageId =
      (article as HTMLElement).dataset?.messageId ?? article.getAttribute?.("data-message-id");
    const row = messageId ? rowsById.value.get(messageId) : undefined;
    if (!row) {
      return;
    }
    const selection =
      typeof window !== "undefined" && typeof window.getSelection === "function"
        ? window.getSelection()
        : null;
    const hit = resolveMessageContextHit({
      target: event.target,
      articleEl: article,
      selection,
      workspaceLinksEnabled: props.workspaceLinksEnabled,
    });
    const targetMember = hit.kind === "member" ? membersById.value.get(hit.memberId) : undefined;
    const items = buildMessageContextMenuItems({
      hit,
      message: row.message,
      isOptimistic: row.isOptimistic,
      readonly: Boolean(props.readonly),
      directMode: Boolean(props.directMode),
      showDirectFilterAction: Boolean(props.showDirectFilterAction),
      showDetailsAction: props.showDetailsAction,
      showDeleteAction: props.showDeleteAction,
      busy: Boolean(props.busy),
      speechSupported: speechSupported.value,
      isSpeaking: row.isSpeaking,
      showCollapseToggle: row.showCollapseToggle,
      isCollapsed: row.isCollapsed,
      canOpenLocalActions: Boolean(props.canOpenLocalActions),
      targetMember,
      memberActionOptions: {
        busy: Boolean(props.busy),
        resumingMemberIds: props.resumingMemberIds,
        interruptingMemberIds: props.interruptingMemberIds,
        closingSessionMemberIds: props.closingSessionMemberIds,
      },
      t,
      callbacks: {
        copySelection: (text) => copyValueWithToast(text),
        copyCode: (code) => copyValueWithToast(code),
        copyPath: (path) => copyValueWithToast(path, "timeline.pathCopied"),
        copyUrl: (url) => copyValueWithToast(url, "timeline.urlCopied"),
        copyImageUrl: (src) => copyValueWithToast(src, "timeline.urlCopied"),
        openWorkspaceFile: (payload) => emit("openWorkspaceFile", payload),
        openWorkspaceFileExternal: (payload) => emit("openWorkspaceFileExternal", payload),
        openExternalLink: openSafeExternalLink,
        viewFullImage: (imageEl) => {
          const collected = collectMessageLightboxImages(article, imageEl);
          if (collected) {
            lightboxImages.value = collected.images;
            lightboxIndex.value = collected.index;
            lightboxOpen.value = true;
          }
        },
        downloadImage: handleDownloadImage,
        reply: (message) => emit("reply", message),
        copyMessage: copyMessage,
        toggleSpeak: toggleSpeakMessage,
        viewDetails: (message) => emit("viewMessageDetails", message),
        copyLink: (message) => emit("copyLink", message),
        exportMessage: (message) => emit("exportMessage", message),
        toggleCollapse: toggleMessageCollapsed,
        deleteMessage: (message) => emit("deleteMessage", message),
        onMemberAction: handleMemberContextAction,
      },
    });
    if (items.length === 0) {
      return;
    }
    openContextMenuFromEvent(event, {
      targetEl: article as HTMLElement,
      ariaLabel: t("timeline.authorMessage", { name: row.authorName }),
      items,
    });
  }

  function findMember(memberId: string | null): Member | undefined {
    return memberId ? membersById.value.get(memberId) : undefined;
  }

  function senderMemberName(message: RoomMessage): string {
    const found = findMember(message.senderId);
    if (found) {
      return displayMemberName(found, message.senderId);
    }
    if (
      props.directMode &&
      !message.directMeta?.runtime &&
      message.messageKind !== "system_notice"
    ) {
      return preferences.userName || t("member.you");
    }
    return message.senderName || message.senderId;
  }

  function senderIdentityMember(message: RoomMessage) {
    const found = findMember(message.senderId);
    if (found) {
      return found;
    }
    if (props.directMode && message.messageKind !== "system_notice") {
      return {
        id: message.senderId,
        name: message.senderName || message.senderId,
        kind: message.directMeta?.runtime ? ("agent" as const) : ("human" as const),
      };
    }
    return {
      id: message.senderId,
      name: message.senderName || message.senderId,
    };
  }

  function resolveSourceChannel(
    message: RoomMessage,
  ): { id: string; label: string; navigable: boolean } | undefined {
    const srcId = message.senderChannelId?.trim();
    if (!srcId || (props.channelId && srcId === props.channelId)) {
      return undefined;
    }
    const live = channelsById.value.get(srcId);
    const label = live
      ? live.isDefault
        ? t("channel.default")
        : live.name
      : message.senderChannelName?.trim() || srcId;
    return { id: srcId, label, navigable: Boolean(live) };
  }

  function identityMember(memberId: string) {
    return findMember(memberId) ?? { id: memberId, name: memberId };
  }

  function sessionName(memberId: string): string | undefined {
    const sessionId = membersById.value.get(memberId)?.sessionId;
    return sessionId ? sessionsById.value.get(sessionId)?.name : undefined;
  }

  function sessionRuntime(memberId: string, message?: RoomMessage): AgentRuntime | undefined {
    if (props.directMode && isAgentRuntime(message?.directMeta?.runtime)) {
      return message.directMeta.runtime;
    }
    const member = membersById.value.get(memberId);
    const session = member?.sessionId ? sessionsById.value.get(member.sessionId) : undefined;
    if (isAgentRuntime(session?.runtime)) {
      return session.runtime;
    }
    if (isAgentRuntime(member?.activitySource)) {
      return member.activitySource;
    }
    return undefined;
  }

  function recipientIds(message: RoomMessage): string[] {
    const ids = message.recipientIds.length ? message.recipientIds : message.mentionedMemberIds;
    return orderResourceIds(ids, props.members);
  }

  function deliverySummary(message: RoomMessage):
    | {
        stage: Exclude<NonNullable<ReturnType<typeof deliveryStage>>, "received">;
        tone: "info" | "error" | "warning";
      }
    | undefined {
    const deliveries = message.deliveries.filter((delivery) => !delivery.deletedAt);
    const stage = deliveryStage(deliveries);
    if (!stage || stage === "received") {
      return undefined;
    }
    if (stage === "failed") {
      return { stage, tone: "error" };
    }
    if (stage === "unknown") {
      return { stage, tone: "warning" };
    }
    return { stage, tone: "info" };
  }

  async function copyMessage(message: RoomMessage): Promise<void> {
    try {
      await copyText(messageText(message.content, message.capabilities));
      toasts.success({ key: "notice.copied" });
    } catch {
      toasts.error({ key: "notice.copyFailed" });
    }
  }

  function startsNewDay(index: number): boolean {
    return (
      index === 0 ||
      !sameLocalDay(props.messages[index - 1].createdAt, props.messages[index].createdAt)
    );
  }

  function startsNewMinute(index: number): boolean {
    if (index === 0) {
      return true;
    }
    const previousMinute = Math.floor(
      new Date(props.messages[index - 1].createdAt).getTime() / 60000,
    );
    const currentMinute = Math.floor(new Date(props.messages[index].createdAt).getTime() / 60000);
    return previousMinute !== currentMinute;
  }

  function referenceLabel(messageId: string): string {
    const message = messagesById.value.get(messageId);
    return message ? `#${message.seq} · ${senderMemberName(message)}` : messageId;
  }

  function scrollToEnd(): void {
    unreadCount.value = 0;
    if (timeline.value) {
      timeline.value.scrollTop = timeline.value.scrollHeight;
      sticky.markPinned(true);
    }
  }

  function isAtEnd(): boolean {
    return isTimelineAtEnd(timeline.value);
  }

  let scrollRequest = 0;

  function centerMessage(messageId: string): boolean {
    const element = timeline.value;
    if (!element) {
      return false;
    }
    const article = Array.from(element.querySelectorAll<HTMLElement>("article")).find(
      (item) => item.dataset.messageId === messageId,
    );
    if (!article) {
      return false;
    }
    if (element.clientHeight > 0) {
      const elementRect = element.getBoundingClientRect();
      const articleRect = article.getBoundingClientRect();
      const targetTop =
        element.scrollTop +
        (articleRect.top - elementRect.top) -
        (element.clientHeight - articleRect.height) / 2;
      const maxScroll = Math.max(0, element.scrollHeight - element.clientHeight);
      element.scrollTop = Math.min(Math.max(0, targetTop), maxScroll);
    } else {
      article.scrollIntoView?.({ behavior: "auto", block: "center" });
    }
    article.focus({ preventScroll: true });
    sticky.markPinned(isAtEnd());
    return element.clientHeight > 0;
  }

  function scrollToMessage(messageId: string): void {
    const token = ++scrollRequest;
    const positioned = centerMessage(messageId);
    if (typeof requestAnimationFrame !== "function") {
      return;
    }
    requestAnimationFrame(() => {
      if (token !== scrollRequest) {
        return;
      }
      if (!positioned) {
        centerMessage(messageId);
        return;
      }
      const element = timeline.value;
      if (!element) {
        return;
      }
      const article = Array.from(element.querySelectorAll<HTMLElement>("article")).find(
        (item) => item.dataset.messageId === messageId,
      );
      if (!article) {
        return;
      }
      const elementRect = element.getBoundingClientRect();
      const articleRect = article.getBoundingClientRect();
      const visible = articleRect.bottom > elementRect.top && articleRect.top < elementRect.bottom;
      if (!visible) {
        centerMessage(messageId);
      }
    });
  }

  let stopContextMenuOpen: (() => void) | undefined;

  onMounted(() => {
    sticky.observe();
    stopContextMenuOpen = onContextMenuOpen(() => {
      openMessageMenuId.value = null;
    });
  });

  onBeforeUnmount(() => {
    sticky.disconnect();
    stopContextMenuOpen?.();
    stopContextMenuOpen = undefined;
    scrollRequest++;
    for (const timer of codeCopyTimers.values()) {
      clearTimeout(timer);
    }
    codeCopyTimers.clear();
  });

  defineExpose({
    scrollToEnd,
    isAtEnd,
    scrollToMessage,
    rememberScroll,
    restoreScroll,
    capturePosition,
    restorePosition,
  });
</script>
