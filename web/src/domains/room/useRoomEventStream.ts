import { nextTick, ref, type ComputedRef, type Ref } from "vue";

import type MessageTimeline from "@/domains/room/MessageTimeline.vue";
import { findLastConfirmedMessage, isOptimisticMessage } from "@/domains/room/optimisticMessage";
import { loadRoomEventUpdates, tasksChanged } from "@/domains/room/roomEventUpdates";
import { normalizeSearchPreviewText } from "@/domains/room/roomSearchHighlight";
import type { useMessageQueue } from "@/domains/room/useMessageQueue";
import type { useRoomPanel } from "@/domains/room/useRoomPanel";
import { notifyIncomingAgentMessage } from "@/services/messageAlerts";
import type { MessageQuery, RoomEventPage, RoomMessage, RoomMetadata } from "@/services/roomApi";
import { subscribeRoomEvents, type SyncState } from "@/services/roomEvents";
import { planIncomingSpeech, useSpeechPlayback } from "@/services/speechPlayback";
import { useDirectChatStore } from "@/stores/directChat";
import { useMemberActivityStore } from "@/stores/memberActivity";
import { useRoomsStore } from "@/stores/rooms";

const RECONNECT_BANNER_DEBOUNCE_MS = 1500;
const ALERT_PREVIEW_MAX_LENGTH = 120;

function buildAlertPreview(message: RoomMessage): string {
  const normalized = normalizeSearchPreviewText(message.content, message.capabilities ?? []);
  if (normalized.length <= ALERT_PREVIEW_MAX_LENGTH) {
    return normalized;
  }
  return `${normalized.slice(0, ALERT_PREVIEW_MAX_LENGTH - 1).trimEnd()}…`;
}

export type TimelineHandle = Pick<
  InstanceType<typeof MessageTimeline>,
  | "scrollToEnd"
  | "isAtEnd"
  | "scrollToMessage"
  | "rememberScroll"
  | "restoreScroll"
  | "capturePosition"
  | "restorePosition"
>;

export type RoomEventStreamOptions = {
  active: Ref<boolean>;
  locale: Ref<string>;
  currentChannelId: Ref<string | undefined>;
  isArchivedChannel: ComputedRef<boolean>;
  replyTo: Ref<RoomMessage | undefined>;
  cancelReply: () => void;
  getDraftReplyMessageId?: () => string | undefined;
  filters: () => MessageQuery;
  roomPanel: ReturnType<typeof useRoomPanel>;
  messageQueue: ReturnType<typeof useMessageQueue>;
  queueCursor: ReturnType<ReturnType<typeof useMessageQueue>["followEvents"]>;
  timeline: Ref<TimelineHandle | undefined>;
  getLoadVersion: () => number;
  getSignal: () => AbortSignal | undefined;
  markTasksStale: () => void;
  refreshRoomChannels: (roomId: string) => Promise<void>;
  loadChannelMetadata: (
    roomId: string,
    channelId: string,
    signal?: AbortSignal,
    forceNew?: boolean,
    fromRoomEvent?: boolean,
  ) => Promise<RoomMetadata>;
  clearUnavailableFilters: () => boolean;
  loadRoom: () => Promise<boolean>;
  getChannelName?: (channelId: string) => string | undefined;
  onAlertNavigate?: (channelId: string, seq: number) => void;
  formatAlertTitle?: (senderName: string, roomName: string) => string;
};

function mergeEventPages(pages: readonly RoomEventPage[]): RoomEventPage {
  if (pages.length === 1) {
    return pages[0]!;
  }
  const events: RoomEventPage["events"] = [];
  let nextEventId = pages[0]!.nextEventId;
  let resyncRequired = false;
  for (const page of pages) {
    if (page.resyncRequired) {
      resyncRequired = true;
    }
    if (page.nextEventId > nextEventId) {
      nextEventId = page.nextEventId;
    }
    if (page.events.length) {
      events.push(...page.events);
    }
  }
  return {
    events,
    nextEventId,
    hasMore: pages[pages.length - 1]!.hasMore,
    resyncRequired,
  };
}

export function useRoomEventStream(options: RoomEventStreamOptions) {
  const roomsStore = useRoomsStore();
  const directChatStore = useDirectChatStore();
  const memberActivityStore = useMemberActivityStore();
  const speech = useSpeechPlayback();
  const {
    active,
    locale,
    currentChannelId,
    isArchivedChannel,
    replyTo,
    roomPanel,
    messageQueue,
    queueCursor,
    timeline,
  } = options;
  const { message: detailMessage, mainTab: activeMainTab } = roomPanel;

  const syncState = ref<SyncState>("connected");
  const showReconnectBanner = ref(false);
  let reconnectBannerTimer: ReturnType<typeof setTimeout> | undefined;
  let stopEvents: (() => void) | undefined;
  let streamGeneration = 0;

  function clearReconnectBannerTimer(): void {
    if (reconnectBannerTimer !== undefined) {
      clearTimeout(reconnectBannerTimer);
      reconnectBannerTimer = undefined;
    }
  }

  function handleSyncStatus(state: SyncState): void {
    syncState.value = state;
    if (state === "connected") {
      clearReconnectBannerTimer();
      showReconnectBanner.value = false;
      return;
    }
    if (state === "reconnecting") {
      if (showReconnectBanner.value || reconnectBannerTimer !== undefined) {
        return;
      }
      reconnectBannerTimer = setTimeout(() => {
        reconnectBannerTimer = undefined;
        if (syncState.value === "reconnecting") {
          showReconnectBanner.value = true;
        }
      }, RECONNECT_BANNER_DEBOUNCE_MS);
    }
  }

  function stop(): void {
    streamGeneration++;
    stopEvents?.();
    stopEvents = undefined;
    clearReconnectBannerTimer();
    syncState.value = "connected";
    showReconnectBanner.value = false;
  }

  function start(scope: string, roomId: string, version: number): void {
    const current = roomsStore.snapshots[scope];
    const resolvedChannelId = currentChannelId.value;
    if (
      isArchivedChannel.value ||
      !current ||
      !resolvedChannelId ||
      version !== options.getLoadVersion()
    ) {
      return;
    }
    const channelId: string = resolvedChannelId;
    const activeStreamGeneration = ++streamGeneration;
    clearReconnectBannerTimer();
    syncState.value = "connecting";
    showReconnectBanner.value = false;

    let processingBatch = false;
    let pendingPages: RoomEventPage[] = [];
    let pendingWaiters: Array<{ resolve: () => void; reject: (error: unknown) => void }> = [];

    async function processPage(page: RoomEventPage): Promise<void> {
      if (
        activeStreamGeneration !== streamGeneration ||
        version !== options.getLoadVersion() ||
        isArchivedChannel.value
      ) {
        return;
      }
      if (page.resyncRequired) {
        queueCursor.reset();
        roomPanel.closeDetails();
        replyTo.value = undefined;
        messageQueue.reset();
        try {
          await options.refreshRoomChannels(roomId);
        } catch {
          // Keep existing channel cache when resync channel refresh fails.
        }
        if (
          activeStreamGeneration !== streamGeneration ||
          version !== options.getLoadVersion() ||
          isArchivedChannel.value
        ) {
          return;
        }
        await options.loadRoom();
        return;
      }
      const events = page.events.filter((event) => event.eventId > current.eventId);
      if (tasksChanged(events)) {
        options.markTasksStale();
      }
      if (!events.length) {
        queueCursor.advance(page);
        return;
      }
      const hasRoomEvent = events.some((event) => event.kind === "room");
      if (hasRoomEvent) {
        await options.refreshRoomChannels(roomId);
        if (
          activeStreamGeneration !== streamGeneration ||
          version !== options.getLoadVersion() ||
          isArchivedChannel.value
        ) {
          return;
        }
      }
      const signal = options.getSignal();
      const retainedIds = new Set(
        current.messages
          .filter((message) => !isOptimisticMessage(message))
          .map((message) => message.id),
      );
      if (detailMessage.value && !isOptimisticMessage(detailMessage.value)) {
        retainedIds.add(detailMessage.value.id);
      }
      if (replyTo.value && !isOptimisticMessage(replyTo.value)) {
        retainedIds.add(replyTo.value.id);
      }
      const { state, messages, deletedMessageIds } = await loadRoomEventUpdates(
        roomId,
        channelId,
        events,
        options.filters(),
        retainedIds,
        signal,
        {
          metadataEventId: roomsStore.metadataVersion(roomId, channelId),
          fetchMetadata: (targetRoomId, eventSignal, targetChannelId) =>
            options.loadChannelMetadata(
              targetRoomId,
              targetChannelId,
              eventSignal,
              false,
              hasRoomEvent,
            ),
        },
      );
      if (activeStreamGeneration !== streamGeneration || version !== options.getLoadVersion()) {
        return;
      }
      if (state) {
        roomsStore.syncMetadata(state, channelId);
      }
      queueCursor.advance(page);
      if (options.clearUnavailableFilters()) {
        await options.loadRoom();
        return;
      }
      const wasAtEnd = timeline.value?.isAtEnd();
      const previousLast = findLastConfirmedMessage(current.messages);
      const previousSeq = previousLast?.seq ?? 0;
      if (deletedMessageIds.length > 0) {
        const deletedSet = new Set(deletedMessageIds);
        roomsStore.removeMessages(roomId, deletedMessageIds, channelId);
        if (speech.speakingMessageId.value && deletedSet.has(speech.speakingMessageId.value)) {
          speech.stopSpeech();
        }
        const activeReplyId = replyTo.value?.id ?? options.getDraftReplyMessageId?.();
        if (activeReplyId && deletedSet.has(activeReplyId)) {
          options.cancelReply();
        }
        if (
          roomPanel.target.value?.kind === "message" &&
          deletedSet.has(roomPanel.target.value.message.id)
        ) {
          roomPanel.closeDetails();
        }
      }
      roomsStore.applyMessages(roomId, messages, options.filters(), channelId);
      roomPanel.syncMessages(messages);
      const updatedReply = messages.find((message) => message.id === replyTo.value?.id);
      if (updatedReply) {
        replyTo.value = updatedReply;
      }
      current.eventId = page.nextEventId;
      const newest = findLastConfirmedMessage(current.messages);
      if (newest && newest.seq > previousSeq) {
        const confirmedMessages = current.messages.filter(
          (message) => !isOptimisticMessage(message),
        );
        const speechPlan = planIncomingSpeech(
          confirmedMessages,
          previousSeq,
          (senderId) => current.members.find((member) => member.id === senderId)?.kind,
        );
        if (speechPlan.stopCurrent) {
          speech.stopSpeech();
        }
        if (
          speechPlan.enqueueMessages.length > 0 &&
          speech.autoReadEnabled.value &&
          active.value &&
          activeMainTab.value === "chat" &&
          !isArchivedChannel.value &&
          (typeof document === "undefined" || document.visibilityState === "visible")
        ) {
          for (const item of speechPlan.enqueueMessages) {
            speech.enqueueMessageSpeech(item.id, item.content, locale.value);
          }
        }
        if (activeMainTab.value !== "tasks") {
          roomPanel.followLatestMessage(newest, previousLast?.id);
        }
        if (wasAtEnd) {
          await nextTick();
          if (activeStreamGeneration === streamGeneration && version === options.getLoadVersion()) {
            timeline.value?.scrollToEnd();
          }
        }
        const humanMemberIds = new Set(
          current.members.filter((member) => member.kind === "human").map((member) => member.id),
        );
        const channelName = options.getChannelName?.(channelId);
        for (const item of confirmedMessages) {
          if (item.seq <= previousSeq) {
            continue;
          }
          const sender = current.members.find((member) => member.id === item.senderId);
          if (sender?.kind === "human") {
            continue;
          }
          const mentionsUser =
            item.recipientIds.some((id) => humanMemberIds.has(id)) ||
            item.mentionedMemberIds.some((id) => humanMemberIds.has(id));
          notifyIncomingAgentMessage(
            {
              roomId,
              roomName: current.room.name,
              channelId,
              channelName,
              seq: item.seq,
              messageId: item.id,
              senderName: sender?.name || item.senderName,
              preview: buildAlertPreview(item),
              mentionsUser,
              createdAt: item.createdAt,
            },
            {
              isAppVisible:
                typeof document === "undefined" ? true : document.visibilityState !== "hidden",
              isViewingChannel: active.value && activeMainTab.value === "chat",
              onNavigate: options.onAlertNavigate,
              formatTitle: options.formatAlertTitle
                ? (payload) => options.formatAlertTitle!(payload.senderName, payload.roomName)
                : undefined,
            },
          );
        }
      }
    }

    async function handlePage(page: RoomEventPage): Promise<void> {
      if (processingBatch) {
        pendingPages.push(page);
        return new Promise<void>((resolve, reject) => {
          pendingWaiters.push({ resolve, reject });
        });
      }
      processingBatch = true;
      try {
        await processPage(page);
        while (pendingPages.length > 0 && activeStreamGeneration === streamGeneration) {
          const nextPages = pendingPages;
          const nextWaiters = pendingWaiters;
          pendingPages = [];
          pendingWaiters = [];
          try {
            await processPage(mergeEventPages(nextPages));
            for (const waiter of nextWaiters) {
              waiter.resolve();
            }
          } catch (caught) {
            for (const waiter of nextWaiters) {
              waiter.reject(caught);
            }
          }
        }
      } finally {
        processingBatch = false;
        if (pendingWaiters.length > 0) {
          const staleWaiters = pendingWaiters;
          pendingPages = [];
          pendingWaiters = [];
          for (const waiter of staleWaiters) {
            waiter.resolve();
          }
        }
      }
    }

    stopEvents = subscribeRoomEvents(
      roomId,
      queueCursor.resume(current.eventId),
      handlePage,
      (state) => {
        if (version !== options.getLoadVersion() || isArchivedChannel.value) {
          return;
        }
        handleSyncStatus(state);
      },
      channelId,
      (directEvent) => {
        if (
          activeStreamGeneration !== streamGeneration ||
          version !== options.getLoadVersion() ||
          isArchivedChannel.value
        ) {
          return;
        }
        directChatStore.applyStreamEvent(directEvent, roomsStore.snapshots[scope]?.messages);
      },
      (progressEvent) => {
        if (
          activeStreamGeneration !== streamGeneration ||
          version !== options.getLoadVersion() ||
          isArchivedChannel.value
        ) {
          return;
        }
        memberActivityStore.applyLiveProgress(progressEvent);
      },
    );
  }

  return {
    start,
    stop,
    syncState,
    showReconnectBanner,
  };
}
