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
      <div v-else-if="messages.length === 0" class="timeline-placeholder">
        <span class="empty-icon"><AppIcon name="chat" /></span>
        <h3>{{ t(searching ? "timeline.noMatches" : "timeline.empty") }}</h3>
      </div>
      <div v-else ref="timelineContent" class="message-timeline-content">
        <div v-if="hasMore" class="timeline-page-actions">
          <AppButton
            variant="plain"
            :loading="loadingOlder"
            :loading-label="t('common.loading')"
            @click="$emit('loadOlder')"
          >
            {{ t("timeline.older") }}
          </AppButton>
        </div>
        <template
          v-for="(
            {
              key,
              message,
              isOptimistic,
              status,
              renderedContent,
              remainingCapabilities,
              isCollapsed,
              showCollapseToggle,
            },
            index
          ) in rows"
          :key="key"
        >
          <div v-if="startsNewDay(index)" class="timeline-date">
            <span>{{ formatDate(message.createdAt) }}</span>
          </div>
          <div v-if="startsNewMinute(index)" class="timeline-time">
            <time :datetime="message.createdAt">{{ formatMinute(message.createdAt) }}</time>
          </div>
          <article
            class="message"
            :data-message-id="message.id"
            :class="{
              'is-selected': !isOptimistic && message.id === selectedMessageId,
              'is-speaking': !isOptimistic && speech.speakingMessageId.value === message.id,
              'is-menu-open': !isOptimistic && openMessageMenuId === message.id,
              'is-collapsed': isCollapsed,
              'is-user': findMember(message.senderId)?.kind === 'human',
              'is-jump-target': !isOptimistic && message.id === jumpTargetMessageId,
              'is-optimistic': isOptimistic,
            }"
            :tabindex="isOptimistic ? undefined : 0"
            :aria-label="t('timeline.authorMessage', { name: memberName(message.senderId) })"
            @click="!isOptimistic && $emit('select', message.id)"
            @keydown.enter.self.prevent="!isOptimistic && $emit('select', message.id)"
            @keydown.space.self.prevent="!isOptimistic && $emit('select', message.id)"
          >
            <div class="message-body">
              <div class="message-main">
                <div class="message-heading">
                  <div class="message-heading-main">
                    <MemberActionMenuButton
                      :member="identityMember(message.senderId)"
                      :action-member="findMember(message.senderId)"
                      :session-name="sessionName(message.senderId)"
                      :runtime="sessionRuntime(message.senderId)"
                      appearance="author"
                      :readonly="readonly"
                      :busy="busy"
                      :interrupting-member-ids="interruptingMemberIds"
                      :resuming-member-ids="resumingMemberIds"
                      :closing-session-member-ids="closingSessionMemberIds"
                      @message-member="$emit('messageMember', $event)"
                      @filter-member-messages="$emit('filterMemberMessages', $event)"
                      @view-member-details="$emit('viewMemberDetails', $event)"
                      @open-terminal="$emit('openTerminal', $event)"
                      @interrupt-member="$emit('interruptMember', $event)"
                      @resume-member="$emit('resumeMember', $event)"
                      @toggle-hosting-mode="$emit('toggleHostingMode', $event)"
                      @edit-member="$emit('editMember', $event)"
                      @close-member-session="$emit('closeMemberSession', $event)"
                      @delete-member="$emit('deleteMember', $event)"
                    />
                    <div
                      v-if="recipientIds(message).length"
                      class="message-mentions"
                      :aria-label="t('timeline.mentions')"
                    >
                      <AppIcon name="arrow" class="message-route-arrow" />
                      <MemberActionMenuButton
                        v-for="memberId in recipientIds(message)"
                        :key="memberId"
                        class="mention-chip"
                        :member="identityMember(memberId)"
                        :action-member="findMember(memberId)"
                        :session-name="sessionName(memberId)"
                        :runtime="sessionRuntime(memberId)"
                        appearance="text"
                        :readonly="readonly"
                        :busy="busy"
                        :interrupting-member-ids="interruptingMemberIds"
                        :resuming-member-ids="resumingMemberIds"
                        :closing-session-member-ids="closingSessionMemberIds"
                        @message-member="$emit('messageMember', $event)"
                        @filter-member-messages="$emit('filterMemberMessages', $event)"
                        @view-member-details="$emit('viewMemberDetails', $event)"
                        @open-terminal="$emit('openTerminal', $event)"
                        @interrupt-member="$emit('interruptMember', $event)"
                        @resume-member="$emit('resumeMember', $event)"
                        @toggle-hosting-mode="$emit('toggleHostingMode', $event)"
                        @edit-member="$emit('editMember', $event)"
                        @close-member-session="$emit('closeMemberSession', $event)"
                        @delete-member="$emit('deleteMember', $event)"
                      />
                    </div>
                  </div>
                  <div class="message-heading-meta">
                    <div
                      v-if="isOptimistic"
                      class="message-delivery-summary message-sending-indicator"
                      role="status"
                      :aria-label="t('delivery.sending')"
                    >
                      <AppIcon name="loader" class="message-sending-spinner" aria-hidden="true" />
                      <span class="message-delivery-status" data-tone="muted">
                        {{ t("delivery.sending") }}
                      </span>
                    </div>
                    <div
                      v-else-if="status"
                      class="message-delivery-summary"
                      :aria-label="t('timeline.delivery')"
                    >
                      <span class="message-delivery-status" :data-tone="status.tone">
                        {{ t(`delivery.${status.stage}`) }}
                      </span>
                    </div>
                    <div v-if="!isOptimistic" class="message-actions">
                      <button
                        type="button"
                        class="message-copy icon-button"
                        :aria-label="t('timeline.copyMessage', { seq: message.seq })"
                        :title="t('timeline.copy')"
                        @click.stop="copyMessage(message)"
                      >
                        <AppIcon name="copy" />
                      </button>
                      <button
                        v-if="!readonly"
                        type="button"
                        class="message-reply icon-button"
                        :aria-label="t('timeline.replyMessage', { seq: message.seq })"
                        :title="t('timeline.reply')"
                        @click.stop="$emit('reply', message)"
                      >
                        <AppIcon name="reply" />
                      </button>
                      <button
                        v-if="speech.isSupported()"
                        type="button"
                        class="message-speak icon-button"
                        :class="{ 'is-active': speech.speakingMessageId.value === message.id }"
                        :aria-label="
                          t(
                            speech.speakingMessageId.value === message.id
                              ? 'timeline.stopSpeakMessage'
                              : 'timeline.speakMessage',
                            { seq: message.seq },
                          )
                        "
                        :aria-pressed="speech.speakingMessageId.value === message.id"
                        :title="
                          t(
                            speech.speakingMessageId.value === message.id
                              ? 'timeline.stopSpeak'
                              : 'timeline.speak',
                          )
                        "
                        @click.stop="toggleSpeakMessage(message)"
                      >
                        <AppIcon
                          :name="speech.speakingMessageId.value === message.id ? 'stop' : 'volume'"
                        />
                      </button>
                      <DropdownMenuRoot
                        :modal="false"
                        :open="openMessageMenuId === message.id"
                        @update:open="setMessageMenuOpen(message.id, $event)"
                      >
                        <DropdownMenuTrigger as-child>
                          <button
                            type="button"
                            class="message-more icon-button"
                            :aria-label="t('details.manageMessage', { seq: message.seq })"
                            :title="t('details.manageMessage', { seq: message.seq })"
                            @click.stop
                          >
                            <AppIcon name="more" />
                          </button>
                        </DropdownMenuTrigger>
                        <DropdownMenuPortal>
                          <DropdownMenuContent
                            class="room-switcher-menu"
                            :aria-label="t('details.manageMessage', { seq: message.seq })"
                            side="bottom"
                            align="end"
                            :side-offset="4"
                            :collision-padding="12"
                            @close-auto-focus="handleMessageMenuCloseAutoFocus"
                          >
                            <DropdownMenuItem
                              class="room-menu-action"
                              @select="handleViewMessageDetails(message)"
                            >
                              <AppIcon name="info" />{{ t("timeline.view") }}
                            </DropdownMenuItem>
                            <DropdownMenuItem
                              class="room-menu-action"
                              @select="$emit('copyLink', message)"
                            >
                              <AppIcon name="link" />{{ t("timeline.copyLink") }}
                            </DropdownMenuItem>
                            <DropdownMenuItem
                              class="room-menu-action"
                              :disabled="busy"
                              @select="$emit('exportMessage', message)"
                            >
                              <AppIcon name="download" />{{ t("channel.exportMarkdown") }}
                            </DropdownMenuItem>
                            <DropdownMenuItem
                              v-if="!readonly"
                              class="room-menu-action room-menu-danger"
                              :disabled="busy"
                              @select="$emit('deleteMessage', message)"
                            >
                              <AppIcon name="trash" />{{ t("common.delete") }}
                            </DropdownMenuItem>
                          </DropdownMenuContent>
                        </DropdownMenuPortal>
                      </DropdownMenuRoot>
                    </div>
                  </div>
                </div>
                <button
                  v-if="message.replyToMessageId"
                  type="button"
                  class="message-reference"
                  @click.stop="$emit('reference', message.replyToMessageId)"
                >
                  <AppIcon name="reply" />
                  <span>{{
                    t("timeline.reference", { reference: referenceLabel(message.replyToMessageId) })
                  }}</span>
                </button>
                <CapabilityTags
                  :capabilities="remainingCapabilities"
                  :skill-descriptions="skillDescriptions"
                />
                <div class="message-content-shell" :class="{ 'is-collapsed': isCollapsed }">
                  <div
                    class="message-content"
                    @click="onMessageContentClick"
                    @keydown.enter="onMessageContentKeydown"
                    @keydown.space="onMessageContentKeydown"
                    v-html="renderedContent"
                  ></div>
                  <button
                    v-if="showCollapseToggle"
                    type="button"
                    class="message-collapse-toggle"
                    :aria-expanded="!isCollapsed"
                    @click.stop="toggleMessageCollapsed(message.id)"
                  >
                    {{ isCollapsed ? t("timeline.expandMessage") : t("timeline.collapseMessage") }}
                  </button>
                </div>
              </div>
            </div>
          </article>
        </template>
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
  import {
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuPortal,
    DropdownMenuRoot,
    DropdownMenuTrigger,
  } from "reka-ui";
  import CapabilityTags from "@/domains/room/CapabilityTags.vue";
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
  import MessageTimelineSkeleton from "@/domains/room/MessageTimelineSkeleton.vue";
  import MemberActionMenuButton from "@/domains/room/MemberActionMenuButton.vue";
  import { deliveryStage } from "@/domains/room/deliveryStage";
  import { useMemberDisplayName } from "@/domains/room/memberDisplayName";
  import { orderResourceIds } from "@/domains/room/orderResourceIds";
  import { messageText } from "@/domains/room/inlineSkills";
  import { isOptimisticMessage, lastConfirmedSeq } from "@/domains/room/optimisticMessage";
  import { renderMessage, type WorkspaceImageContext } from "@/domains/room/messageMarkdown";
  import type { HighlightKeywordInput } from "@/domains/room/roomSearchHighlight";
  import type { AgentRuntime, Member, RoomMessage, Session } from "@/services/roomApi";
  import { isAgentRuntime } from "@/services/runtimeRegistry";
  import { useSpeechPlayback } from "@/services/speechPlayback";
  import { useToastsStore } from "@/stores/toasts";
  import { formatDate, formatMinute, sameLocalDay } from "@/utils/time";

  const props = withDefaults(
    defineProps<{
      readonly?: boolean;
      channelKey?: string;
      jumpTargetMessageId?: string;
      messages: RoomMessage[];
      members: Member[];
      sessions: Session[];
      skillDescriptions?: ReadonlyMap<string, string>;
      selectedMessageId?: string;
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
    }>(),
    {
      channelKey: undefined,
      jumpTargetMessageId: undefined,
      selectedMessageId: undefined,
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
    openTerminal: [member: Member];
    interruptMember: [member: Member];
    resumeMember: [member: Member];
    toggleHostingMode: [member: Member];
    editMember: [member: Member];
    closeMemberSession: [member: Member];
    deleteMember: [member: Member];
    loadOlder: [];
    loadNewer: [];
    latest: [];
    openWorkspaceFile: [payload: { path: string; line?: number; column?: number }];
  }>();

  const timeline = ref<HTMLElement>();
  const timelineContent = ref<HTMLElement>();
  const lightboxOpen = ref(false);
  const lightboxImages = ref<LightboxImage[]>([]);
  const lightboxIndex = ref(0);
  const collapsedIds = ref<Set<string>>(new Set());
  const openMessageMenuId = ref<string | null>(null);
  let skipMessageMenuCloseAutoFocus = false;
  const unreadCount = ref(0);

  function setMessageMenuOpen(messageId: string, open: boolean): void {
    if (open) {
      skipMessageMenuCloseAutoFocus = false;
      openMessageMenuId.value = messageId;
    } else if (openMessageMenuId.value === messageId) {
      openMessageMenuId.value = null;
    }
  }

  function handleMessageMenuCloseAutoFocus(event: Event): void {
    if (!skipMessageMenuCloseAutoFocus) {
      return;
    }
    skipMessageMenuCloseAutoFocus = false;
    event.preventDefault();
  }

  function handleViewMessageDetails(message: RoomMessage): void {
    skipMessageMenuCloseAutoFocus = true;
    emit("viewMessageDetails", message);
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
      !props.loading && props.messages.length > 0 && (sticky.isScrolledAway(120) || props.hasNewer),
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
  const rows = computed(() => {
    const confirmedPublicationCounts = new Map<string, number>();
    for (const message of props.messages) {
      if (!isOptimisticMessage(message) && message.publicationId) {
        confirmedPublicationCounts.set(
          message.publicationId,
          (confirmedPublicationCounts.get(message.publicationId) ?? 0) + 1,
        );
      }
    }
    return props.messages.map((message) => {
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
      const isJumpTarget = !isOptimistic && message.id === props.jumpTargetMessageId;
      const isCollapsed =
        collapsibleByContent && collapsedIds.value.has(message.id) && !isJumpTarget;
      const showCollapseToggle = collapsibleByContent;
      return {
        key,
        message,
        isOptimistic,
        status: isOptimistic ? undefined : deliverySummary(message),
        renderedContent: rendered.html,
        remainingCapabilities: rendered.remainingCapabilities,
        isCollapsed,
        showCollapseToggle,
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
  const sessionsById = computed(
    () => new Map(props.sessions.map((session) => [session.id, session])),
  );
  const messagesById = computed(
    () => new Map(props.messages.map((message) => [message.id, message])),
  );

  function findMember(memberId: string | null): Member | undefined {
    return memberId ? membersById.value.get(memberId) : undefined;
  }

  function memberName(memberId: string): string {
    return displayMemberName(findMember(memberId), memberId);
  }

  function identityMember(memberId: string) {
    return findMember(memberId) ?? { id: memberId, name: memberId };
  }

  function sessionName(memberId: string): string | undefined {
    const sessionId = membersById.value.get(memberId)?.sessionId;
    return sessionId ? sessionsById.value.get(sessionId)?.name : undefined;
  }

  function sessionRuntime(memberId: string): AgentRuntime | undefined {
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
    return message ? `#${message.seq} · ${memberName(message.senderId)}` : messageId;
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

  onMounted(() => {
    sticky.observe();
  });

  onBeforeUnmount(() => {
    sticky.disconnect();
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
