import { nextTick, type ComputedRef, type Ref } from "vue";

import type MessageTimeline from "@/domains/room/MessageTimeline.vue";
import { loadRoomEventUpdates, tasksChanged } from "@/domains/room/roomEventUpdates";
import type { useMessageQueue } from "@/domains/room/useMessageQueue";
import type { useRoomPanel } from "@/domains/room/useRoomPanel";
import type { MessageQuery, RoomEventPage, RoomMessage, RoomMetadata } from "@/services/roomApi";
import { subscribeRoomEvents } from "@/services/roomEvents";
import { planIncomingSpeech, useSpeechPlayback } from "@/services/speechPlayback";
import { useRoomsStore } from "@/stores/rooms";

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
  timeline: Ref<InstanceType<typeof MessageTimeline> | undefined>;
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
};

export function useRoomEventStream(options: RoomEventStreamOptions) {
  const roomsStore = useRoomsStore();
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

  let stopEvents: (() => void) | undefined;

  function stop(): void {
    stopEvents?.();
    stopEvents = undefined;
  }

  function start(scope: string, roomId: string, version: number): void {
    const current = roomsStore.snapshots[scope];
    const channelId = currentChannelId.value;
    if (isArchivedChannel.value || !current || !channelId || version !== options.getLoadVersion()) {
      return;
    }
    stopEvents = subscribeRoomEvents(
      roomId,
      queueCursor.resume(current.eventId),
      async (page: RoomEventPage) => {
        if (version !== options.getLoadVersion() || isArchivedChannel.value) {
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
          if (version !== options.getLoadVersion() || isArchivedChannel.value) {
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
          if (version !== options.getLoadVersion() || isArchivedChannel.value) {
            return;
          }
        }
        const signal = options.getSignal();
        const retainedIds = new Set(current.messages.map((message) => message.id));
        if (detailMessage.value) {
          retainedIds.add(detailMessage.value.id);
        }
        if (replyTo.value) {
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
            activityEventId: roomsStore.activityVersion(roomId, channelId),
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
        if (version !== options.getLoadVersion()) {
          return;
        }
        if (state) {
          if ("room" in state) {
            roomsStore.syncMetadata(state, channelId);
          } else {
            roomsStore.syncActivity(roomId, state, channelId);
          }
        }
        queueCursor.advance(page);
        if (options.clearUnavailableFilters()) {
          await options.loadRoom();
          return;
        }
        const wasAtEnd = timeline.value?.isAtEnd();
        const previousLast = current.messages.at(-1);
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
        const newest = current.messages.at(-1);
        if (newest && newest.seq > previousSeq) {
          const speechPlan = planIncomingSpeech(
            current.messages,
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
            if (version === options.getLoadVersion()) {
              timeline.value?.scrollToEnd();
            }
          }
        }
      },
      undefined,
      channelId,
    );
  }

  return {
    start,
    stop,
  };
}
