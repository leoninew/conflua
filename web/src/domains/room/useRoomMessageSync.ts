import { nextTick, onScopeDispose, type ComputedRef, type Ref } from "vue";

import type MessageTimeline from "@/domains/room/MessageTimeline.vue";
import { findLastConfirmedMessage } from "@/domains/room/optimisticMessage";
import { messageQueryKey, mergeRefreshedSnapshot } from "@/domains/room/roomMessageQuery";
import type { useRoomPanel } from "@/domains/room/useRoomPanel";
import type { MessageDescriptor } from "@/i18n";
import { ApiClientError, describeApiError } from "@/services/api";
import {
  fetchRoom,
  fetchRoomMessage,
  fetchRoomMessages,
  type MessageDraft,
  type MessageQuery,
  type RoomMessage,
  type RoomSnapshot,
} from "@/services/roomApi";
import { useRoomsStore } from "@/stores/rooms";
import { useToastsStore } from "@/stores/toasts";

export type RoomMessageSyncOptions = {
  active: Ref<boolean>;
  currentRoomId: Ref<string | undefined>;
  currentChannelId: Ref<string | undefined>;
  snapshot: ComputedRef<RoomSnapshot | undefined>;
  visibleMessages: ComputedRef<RoomMessage[]>;
  requestScope: ComputedRef<string | undefined>;
  drafts: Ref<Record<string, MessageDraft>>;
  replyTo: Ref<RoomMessage | undefined>;
  loadedQueryKey: Ref<string | undefined>;
  messagesCurrent: ComputedRef<boolean>;
  loading: Ref<boolean>;
  loadingOlder: Ref<boolean>;
  loadingNewer: Ref<boolean>;
  loadError: Ref<MessageDescriptor | null>;
  filters: () => MessageQuery;
  resetSearch: () => void;
  cancelReply: () => void;
  roomPanel: ReturnType<typeof useRoomPanel>;
  timeline: Ref<InstanceType<typeof MessageTimeline> | undefined>;
  getLoadVersion: () => number;
  getSignal: () => AbortSignal | undefined;
  cancelQueries: () => number;
  startEvents: (scope: string, roomId: string, version: number) => void;
  clearUnavailableFilters: () => boolean;
  markTasksStale: () => void;
  selectMessage: (messageId: string) => void;
  onResourceNotFound?: (
    code: "channel_not_found" | "room_not_found",
    roomId: string,
    channelId: string,
  ) => Promise<boolean>;
};

export function useRoomMessageSync(options: RoomMessageSyncOptions) {
  const roomsStore = useRoomsStore();
  const toasts = useToastsStore();
  const {
    active,
    currentRoomId,
    currentChannelId,
    snapshot,
    visibleMessages,
    requestScope,
    drafts,
    replyTo,
    loadedQueryKey,
    messagesCurrent,
    loading,
    loadingOlder,
    loadingNewer,
    loadError,
    roomPanel,
    timeline,
  } = options;
  const { selectedMemberId, target: detailTarget } = roomPanel;
  let paginationController: AbortController | undefined;

  function cancelPagination(): void {
    paginationController?.abort();
    paginationController = undefined;
    loadingOlder.value = false;
    loadingNewer.value = false;
  }

  onScopeDispose(() => {
    cancelPagination();
  });

  async function refreshDetailMessage(
    roomId: string,
    version: number,
    loadedMessages?: readonly RoomMessage[],
  ): Promise<void> {
    const target = detailTarget.value;
    const channelId = currentChannelId.value;
    if (target?.kind !== "message" || !channelId) {
      return;
    }
    const selected = target.message;
    if (loadedMessages?.some((message) => message.id === selected.id)) {
      return;
    }
    try {
      const message = await fetchRoomMessage(roomId, selected.id, options.getSignal(), channelId);
      if (version === options.getLoadVersion()) {
        roomPanel.syncMessages([message]);
      }
    } catch (caught) {
      if (version === options.getLoadVersion()) {
        if (caught instanceof ApiClientError && caught.status === 404) {
          roomPanel.closeDetails();
          return;
        }
        toasts.error(describeApiError(caught, "errors.detailLoad"));
      }
    }
  }

  async function refreshReplyTo(roomId: string, version: number): Promise<void> {
    const scope = requestScope.value;
    const channelId = currentChannelId.value;
    const draft = scope ? drafts.value[scope] : undefined;
    const messageId = draft?.replyToMessageId;
    if (!messageId || !channelId) {
      return;
    }
    const current = () =>
      version === options.getLoadVersion() &&
      currentRoomId.value === roomId &&
      scope !== undefined &&
      drafts.value[scope]?.replyToMessageId === messageId;
    try {
      const message =
        visibleMessages.value.find((item) => item.id === messageId) ??
        (await fetchRoomMessage(roomId, messageId, options.getSignal(), channelId));
      if (current()) {
        replyTo.value = message;
      }
    } catch (caught) {
      if (!current()) {
        return;
      }
      if (caught instanceof ApiClientError && caught.status === 404) {
        options.cancelReply();
      }
      toasts.error(describeApiError(caught, "errors.detailLoad"));
    }
  }

  async function loadRoom(
    loadOptions: {
      beforeSeq?: number;
      aroundSeq?: number;
      preservePosition?: boolean;
      initial?: boolean;
      skipNotFoundRecovery?: boolean;
    } = {},
  ): Promise<boolean> {
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    if (!roomId || !channelId || !active.value) {
      return false;
    }
    const scope = roomsStore.snapshotKey(roomId, channelId);
    const query = options.filters();
    const queryKey = messageQueryKey(roomId, channelId, query);
    const previous =
      loadOptions.beforeSeq === undefined &&
      loadOptions.aroundSeq === undefined &&
      loadOptions.preservePosition !== false &&
      messagesCurrent.value
        ? snapshot.value
        : undefined;
    const endSeq = previous ? findLastConfirmedMessage(previous.messages)?.seq : undefined;
    const beforeSeq =
      loadOptions.aroundSeq !== undefined
        ? undefined
        : (loadOptions.beforeSeq ??
          (endSeq !== undefined && timeline.value?.isAtEnd() === false ? endSeq + 1 : undefined));
    cancelPagination();
    const version = options.cancelQueries();
    loading.value = true;
    loadError.value = null;
    let recovered = false;
    try {
      const result = await fetchRoom(
        roomId,
        { ...query, beforeSeq, aroundSeq: loadOptions.aroundSeq },
        options.getSignal(),
        channelId,
      );
      if (version !== options.getLoadVersion()) {
        return false;
      }
      const position = previous ? timeline.value?.capturePosition() : undefined;
      roomsStore.sync(previous ? mergeRefreshedSnapshot(previous, result) : result, channelId);
      if (!loadOptions.initial) {
        options.markTasksStale();
      }
      loadedQueryKey.value = queryKey;
      roomPanel.syncMessages(result.messages);
      if (position) {
        await nextTick();
        if (version !== options.getLoadVersion()) {
          return false;
        }
        timeline.value?.restorePosition(position);
      }
      if (options.clearUnavailableFilters()) {
        return await loadRoom();
      }
      await Promise.all([
        refreshDetailMessage(roomId, version, result.messages),
        refreshReplyTo(roomId, version),
      ]);
      if (version !== options.getLoadVersion()) {
        return false;
      }
      options.startEvents(scope, roomId, version);
      return true;
    } catch (caught) {
      if (version === options.getLoadVersion()) {
        if (
          !loadOptions.skipNotFoundRecovery &&
          options.onResourceNotFound &&
          caught instanceof ApiClientError &&
          caught.kind === "http_error" &&
          (caught.code === "channel_not_found" || caught.code === "room_not_found")
        ) {
          recovered = await options.onResourceNotFound(caught.code, roomId, channelId);
          if (recovered || version !== options.getLoadVersion()) {
            return false;
          }
        }
        loadError.value = describeApiError(caught, "errors.messageLoad");
        toasts.error(loadError.value);
      }
      return false;
    } finally {
      if (!recovered && version === options.getLoadVersion()) {
        loading.value = false;
      }
    }
  }

  async function loadLatest(): Promise<void> {
    if (!(await loadRoom({ preservePosition: false }))) {
      return;
    }
    await nextTick();
    timeline.value?.scrollToEnd();
  }

  async function loadOlder(): Promise<void> {
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    const beforeSeq = snapshot.value?.nextBeforeSeq;
    if (
      !roomId ||
      !channelId ||
      !beforeSeq ||
      loadingOlder.value ||
      loadingNewer.value ||
      loading.value
    ) {
      return;
    }
    const version = options.getLoadVersion();
    paginationController?.abort();
    const controller = new AbortController();
    paginationController = controller;
    loadingOlder.value = true;
    try {
      const page = await fetchRoomMessages(
        roomId,
        { ...options.filters(), beforeSeq },
        controller.signal,
        channelId,
      );
      if (version !== options.getLoadVersion() || controller.signal.aborted) {
        return;
      }
      timeline.value?.rememberScroll();
      roomsStore.prependPage(roomId, page, channelId);
      await nextTick();
      if (version === options.getLoadVersion() && !controller.signal.aborted) {
        timeline.value?.restoreScroll();
      }
    } catch (caught) {
      if (version === options.getLoadVersion() && !controller.signal.aborted) {
        toasts.error(describeApiError(caught, "errors.historyLoad"));
      }
    } finally {
      if (paginationController === controller) {
        paginationController = undefined;
      }
      if (version === options.getLoadVersion()) {
        loadingOlder.value = false;
      }
    }
  }

  async function loadNewer(): Promise<void> {
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    const currentSnapshot = snapshot.value;
    const afterSeq =
      currentSnapshot?.nextAfterSeq ??
      (currentSnapshot ? findLastConfirmedMessage(currentSnapshot.messages)?.seq : undefined);
    if (
      !roomId ||
      !channelId ||
      !currentSnapshot?.hasNewer ||
      !afterSeq ||
      loadingNewer.value ||
      loadingOlder.value ||
      loading.value
    ) {
      return;
    }
    const version = options.getLoadVersion();
    paginationController?.abort();
    const controller = new AbortController();
    paginationController = controller;
    loadingNewer.value = true;
    try {
      const page = await fetchRoomMessages(
        roomId,
        { ...options.filters(), afterSeq },
        controller.signal,
        channelId,
      );
      if (version !== options.getLoadVersion() || controller.signal.aborted) {
        return;
      }
      const position = timeline.value?.capturePosition();
      roomsStore.appendPage(roomId, page, channelId);
      if (position) {
        await nextTick();
        if (version === options.getLoadVersion() && !controller.signal.aborted) {
          timeline.value?.restorePosition({ ...position, atEnd: false });
        }
      }
    } catch (caught) {
      if (version === options.getLoadVersion() && !controller.signal.aborted) {
        toasts.error(describeApiError(caught, "errors.historyLoad"));
      }
    } finally {
      if (paginationController === controller) {
        paginationController = undefined;
      }
      if (version === options.getLoadVersion()) {
        loadingNewer.value = false;
      }
    }
  }

  async function jumpToMessageContext(target: { id: string; seq: number }): Promise<void> {
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    if (!roomId || !channelId) {
      return;
    }
    if (!visibleMessages.value.some((message) => message.id === target.id)) {
      if (!(await loadRoom({ aroundSeq: target.seq, preservePosition: false }))) {
        return;
      }
      if (currentRoomId.value !== roomId || currentChannelId.value !== channelId) {
        return;
      }
    }
    options.selectMessage(target.id);
    await nextTick();
    timeline.value?.scrollToMessage(target.id);
  }

  async function showReference(messageId: string): Promise<void> {
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    if (!roomId || !channelId) {
      return;
    }
    if (!visibleMessages.value.some((message) => message.id === messageId)) {
      const version = options.getLoadVersion();
      try {
        const message = await fetchRoomMessage(roomId, messageId, options.getSignal(), channelId);
        if (version !== options.getLoadVersion()) {
          return;
        }
        selectedMemberId.value = undefined;
        options.resetSearch();
        if (!(await loadRoom({ aroundSeq: message.seq, preservePosition: false }))) {
          return;
        }
      } catch (caught) {
        if (version === options.getLoadVersion()) {
          toasts.error(describeApiError(caught, "errors.reference"));
        }
        return;
      }
    }
    options.selectMessage(messageId);
    await nextTick();
    timeline.value?.scrollToMessage(messageId);
  }

  return {
    cancelPagination,
    loadRoom,
    loadLatest,
    loadOlder,
    loadNewer,
    jumpToMessageContext,
    showReference,
  };
}
