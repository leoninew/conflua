import {
  computed,
  nextTick,
  onActivated,
  onBeforeUnmount,
  onDeactivated,
  ref,
  watch,
  type ComputedRef,
  type Ref,
} from "vue";
import { useI18n } from "vue-i18n";
import { useRoute, useRouter } from "vue-router";

import type MessageTimeline from "@/domains/room/MessageTimeline.vue";
import { loadRoomEventUpdates, tasksChanged } from "@/domains/room/roomEventUpdates";
import { messageQueryKey, mergeRefreshedSnapshot } from "@/domains/room/roomMessageQuery";
import { createRoomMetadataLoader } from "@/domains/room/roomMetadataLoader";
import type { useMessageQueue } from "@/domains/room/useMessageQueue";
import {
  defaultMainTabForViewport,
  resolveRoomMainTab,
  type RoomMainTab,
  type useRoomPanel,
} from "@/domains/room/useRoomPanel";
import type { MessageDescriptor } from "@/i18n";
import { ApiClientError, describeApiError } from "@/services/api";
import { roomCacheKey } from "@/services/cacheKeys";
import { fetchChannel } from "@/services/channelApi";
import {
  fetchRoom,
  fetchRoomMessage,
  fetchRoomMessages,
  fetchRoomMetadata,
  fetchRoomSessions,
  type AgentRuntime,
  type Member,
  type MessageDraft,
  type MessageQuery,
  type RoomEventPage,
  type RoomMessage,
  type RoomMetadata,
  type RoomSnapshot,
} from "@/services/roomApi";
import { subscribeRoomEvents } from "@/services/roomEvents";
import { planIncomingSpeech, useSpeechPlayback } from "@/services/speechPlayback";
import { useChannelsStore } from "@/stores/channels";
import { useNavigationActivity } from "@/stores/navigationActivity";
import { usePreferencesStore } from "@/stores/preferences";
import { useRoomsStore } from "@/stores/rooms";
import { useSessionModelsStore } from "@/stores/sessionModels";
import { useToastsStore } from "@/stores/toasts";

export function channelRoute(_roomId: string, channelId: string) {
  return {
    name: "channel",
    params: { channelId },
  };
}

export type RoomDataSyncOptions = {
  getProps: () => { roomId?: string; channelId?: string };
  active: Ref<boolean>;
  mobile: Ref<boolean>;
  currentRoomId: Ref<string | undefined>;
  currentChannelId: Ref<string | undefined>;
  snapshot: ComputedRef<RoomSnapshot | undefined>;
  isArchivedChannel: ComputedRef<boolean>;
  activeMembers: ComputedRef<Member[]>;
  visibleMessages: ComputedRef<RoomMessage[]>;
  requestScope: ComputedRef<string | undefined>;
  drafts: Ref<Record<string, MessageDraft>>;
  replyTo: Ref<RoomMessage | undefined>;
  sending: Ref<boolean>;
  isClearing: () => boolean;
  filters: () => MessageQuery;
  resetSearch: () => void;
  cancelReply: () => void;
  openDraft: (scope: string) => void;
  withoutMainTabPersist: (fn: () => void) => void;
  loadMainTab: (roomId: string) => RoomMainTab | undefined;
  roomPanel: ReturnType<typeof useRoomPanel>;
  messageQueue: ReturnType<typeof useMessageQueue>;
  queueCursor: ReturnType<ReturnType<typeof useMessageQueue>["followEvents"]>;
  timeline: Ref<InstanceType<typeof MessageTimeline> | undefined>;
  markTasksStale: () => void;
  selectMessage: (messageId: string) => void;
  onBeforeOpenRoom: () => void;
  onBeforeOpenChannel: () => void;
  onPauseReads: () => void;
  onActivatedResume: () => void;
  onResetRouteEmpty: () => void;
};

export function useRoomDataSync(options: RoomDataSyncOptions) {
  const { locale } = useI18n();
  const speech = useSpeechPlayback();
  const currentRoute = useRoute();
  const router = useRouter();
  const roomsStore = useRoomsStore();
  const channelsStore = useChannelsStore();
  const preferencesStore = usePreferencesStore();
  const sessionModelsStore = useSessionModelsStore();
  const activity = useNavigationActivity();
  const toasts = useToastsStore();

  const {
    active,
    mobile,
    currentRoomId,
    currentChannelId,
    snapshot,
    isArchivedChannel,
    activeMembers,
    visibleMessages,
    requestScope,
    drafts,
    replyTo,
    sending,
    roomPanel,
    messageQueue,
    queueCursor,
    timeline,
  } = options;
  const {
    selectedMemberId,
    target: detailTarget,
    message: detailMessage,
    mainTab: activeMainTab,
  } = roomPanel;

  let activatedBefore = false;
  let loadVersion = 0;
  let initializationVersion = 0;
  let stopEvents: (() => void) | undefined;
  let queryController: AbortController | undefined;
  let refreshController: AbortController | undefined;
  const metadataLoader = createRoomMetadataLoader(fetchRoomMetadata);

  const loadedQueryKey = ref<string>();
  const currentQueryKey = computed(() =>
    messageQueryKey(currentRoomId.value, currentChannelId.value, options.filters()),
  );
  const messagesCurrent = computed(
    () => Boolean(snapshot.value) && loadedQueryKey.value === currentQueryKey.value,
  );
  const loading = ref(true);
  const refreshingSessions = ref(false);
  const loadingOlder = ref(false);
  const loadingNewer = ref(false);
  const loadError = ref<MessageDescriptor | null>(null);

  function cancelQueries(): number {
    stopEvents?.();
    stopEvents = undefined;
    queryController?.abort();
    queryController = new AbortController();
    loadingOlder.value = false;
    loadingNewer.value = false;
    return ++loadVersion;
  }

  function stopActiveEvents(): void {
    stopEvents?.();
    stopEvents = undefined;
  }

  async function refreshRoomChannels(roomId: string): Promise<void> {
    await channelsStore.load(roomId, true);
    if (channelsStore.archivedLoaded(roomId)) {
      void channelsStore.refreshArchived(roomId);
    }
  }

  function loadChannelMetadata(
    roomId: string,
    channelId: string,
    signal?: AbortSignal,
    forceNew = false,
    fromRoomEvent = false,
  ): Promise<RoomMetadata> {
    return metadataLoader.load(roomId, channelId, { signal, forceNew, fromRoomEvent });
  }

  function clearUnavailableFilters(): boolean {
    let changed = false;
    const target = detailTarget.value;
    if (
      target?.kind === "member" &&
      !activeMembers.value.some((member) => member.id === target.id)
    ) {
      roomPanel.closeDetails();
    }
    if (
      target?.kind === "group" &&
      target.id !== null &&
      !(snapshot.value?.groups ?? []).some((group) => group.id === target.id)
    ) {
      roomPanel.closeDetails();
    }
    if (
      selectedMemberId.value &&
      !activeMembers.value.some((member) => member.id === selectedMemberId.value)
    ) {
      selectedMemberId.value = undefined;
      changed = true;
    }
    return changed;
  }

  function applyResourceChange(metadata: RoomMetadata, channelId: string): void {
    roomsStore.syncMetadata(metadata, channelId);
    activity.wake();
    if (
      metadata.room.id === currentRoomId.value &&
      channelId === currentChannelId.value &&
      clearUnavailableFilters()
    ) {
      void loadRoom();
    }
  }

  function startEvents(scope: string, roomId: string, version: number): void {
    const current = roomsStore.snapshots[scope];
    const channelId = currentChannelId.value;
    if (isArchivedChannel.value || !current || !channelId || version !== loadVersion) {
      return;
    }
    stopEvents = subscribeRoomEvents(
      roomId,
      queueCursor.resume(current.eventId),
      async (page: RoomEventPage) => {
        if (version !== loadVersion || isArchivedChannel.value) {
          return;
        }
        if (page.resyncRequired) {
          queueCursor.reset();
          roomPanel.closeDetails();
          replyTo.value = undefined;
          messageQueue.reset();
          try {
            await refreshRoomChannels(roomId);
          } catch {
            // Keep existing channel cache when resync channel refresh fails.
          }
          if (version !== loadVersion || isArchivedChannel.value) {
            return;
          }
          await loadRoom();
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
          await refreshRoomChannels(roomId);
          if (version !== loadVersion || isArchivedChannel.value) {
            return;
          }
        }
        const signal = queryController?.signal;
        const retainedIds = new Set(current.messages.map((message) => message.id));
        if (detailMessage.value) {
          retainedIds.add(detailMessage.value.id);
        }
        if (replyTo.value) {
          retainedIds.add(replyTo.value.id);
        }
        const { state, messages } = await loadRoomEventUpdates(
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
              loadChannelMetadata(targetRoomId, targetChannelId, eventSignal, false, hasRoomEvent),
          },
        );
        if (version !== loadVersion) {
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
        if (clearUnavailableFilters()) {
          await loadRoom();
          return;
        }
        const wasAtEnd = timeline.value?.isAtEnd();
        const previousLast = current.messages.at(-1);
        const previousSeq = previousLast?.seq ?? 0;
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
            if (version === loadVersion) {
              timeline.value?.scrollToEnd();
            }
          }
        }
      },
      undefined,
      channelId,
    );
  }

  async function refreshDetailMessage(roomId: string, version: number): Promise<void> {
    const target = detailTarget.value;
    const channelId = currentChannelId.value;
    if (target?.kind !== "message" || !channelId) {
      return;
    }
    const selected = target.message;
    try {
      const message = await fetchRoomMessage(
        roomId,
        selected.id,
        queryController?.signal,
        channelId,
      );
      if (version === loadVersion) {
        roomPanel.syncMessages([message]);
      }
    } catch (caught) {
      if (version === loadVersion) {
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
      version === loadVersion &&
      currentRoomId.value === roomId &&
      scope !== undefined &&
      drafts.value[scope]?.replyToMessageId === messageId;
    try {
      const message =
        visibleMessages.value.find((message) => message.id === messageId) ??
        (await fetchRoomMessage(roomId, messageId, queryController?.signal, channelId));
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
    const endSeq = previous?.messages.at(-1)?.seq;
    const beforeSeq =
      loadOptions.aroundSeq !== undefined
        ? undefined
        : (loadOptions.beforeSeq ??
          (endSeq !== undefined && timeline.value?.isAtEnd() === false ? endSeq + 1 : undefined));
    const version = cancelQueries();
    loading.value = true;
    loadError.value = null;
    try {
      const result = await fetchRoom(
        roomId,
        { ...query, beforeSeq, aroundSeq: loadOptions.aroundSeq },
        queryController?.signal,
        channelId,
      );
      if (version !== loadVersion) {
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
        if (version !== loadVersion) {
          return false;
        }
        timeline.value?.restorePosition(position);
      }
      if (clearUnavailableFilters()) {
        return await loadRoom();
      }
      await refreshDetailMessage(roomId, version);
      await refreshReplyTo(roomId, version);
      if (version !== loadVersion) {
        return false;
      }
      startEvents(scope, roomId, version);
      return true;
    } catch (caught) {
      if (version === loadVersion) {
        loadError.value = describeApiError(caught, "errors.messageLoad");
        toasts.error(loadError.value);
      }
      return false;
    } finally {
      if (version === loadVersion) {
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
    const scope = roomsStore.snapshotKey(roomId, channelId);
    const version = cancelQueries();
    loadingOlder.value = true;
    try {
      const page = await fetchRoomMessages(
        roomId,
        { ...options.filters(), beforeSeq },
        queryController?.signal,
        channelId,
      );
      if (version !== loadVersion) {
        return;
      }
      timeline.value?.rememberScroll();
      roomsStore.prependPage(roomId, page, channelId);
      await nextTick();
      timeline.value?.restoreScroll();
    } catch (caught) {
      if (version === loadVersion) {
        toasts.error(describeApiError(caught, "errors.historyLoad"));
      }
    } finally {
      if (version === loadVersion) {
        loadingOlder.value = false;
        startEvents(scope, roomId, version);
      }
    }
  }

  async function loadNewer(): Promise<void> {
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    const currentSnapshot = snapshot.value;
    const afterSeq = currentSnapshot?.nextAfterSeq ?? currentSnapshot?.messages.at(-1)?.seq;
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
    const scope = roomsStore.snapshotKey(roomId, channelId);
    const version = cancelQueries();
    loadingNewer.value = true;
    try {
      const page = await fetchRoomMessages(
        roomId,
        { ...options.filters(), afterSeq },
        queryController?.signal,
        channelId,
      );
      if (version !== loadVersion) {
        return;
      }
      const position = timeline.value?.capturePosition();
      roomsStore.appendPage(roomId, page, channelId);
      if (position) {
        await nextTick();
        if (version === loadVersion) {
          timeline.value?.restorePosition({ ...position, atEnd: false });
        }
      }
    } catch (caught) {
      if (version === loadVersion) {
        toasts.error(describeApiError(caught, "errors.historyLoad"));
      }
    } finally {
      if (version === loadVersion) {
        loadingNewer.value = false;
        startEvents(scope, roomId, version);
      }
    }
  }

  async function resolveRoomIdForChannel(channelId: string): Promise<string | undefined> {
    if (currentRoomId.value && channelsStore.resolveChannelId(currentRoomId.value, channelId)) {
      return currentRoomId.value;
    }
    for (const room of roomsStore.rooms) {
      if (channelsStore.resolveChannelId(room.id, channelId)) {
        return room.id;
      }
    }
    const found = await fetchChannel("", channelId);
    return found.roomId;
  }

  async function openDirectChannel(channelId: string): Promise<void> {
    const version = ++initializationVersion;
    loading.value = true;
    loadError.value = null;
    try {
      const roomId = await resolveRoomIdForChannel(channelId);
      if (!active.value || version !== initializationVersion) {
        return;
      }
      if (!roomId) {
        loadError.value = { key: "errors.channel_not_found" };
        loading.value = false;
        return;
      }
      await openRoom(roomId, channelId);
    } catch (caught) {
      if (!active.value || version !== initializationVersion) {
        return;
      }
      loadError.value = describeApiError(caught, "errors.channelLoad");
      toasts.error(loadError.value);
      loading.value = false;
    }
  }

  async function initialize(): Promise<void> {
    const version = ++initializationVersion;
    loading.value = true;
    loadError.value = null;
    try {
      await roomsStore.load();
      if (!active.value || version !== initializationVersion) {
        return;
      }
      const routeProps = options.getProps();
      if (routeProps.roomId) {
        await openRoom(routeProps.roomId, routeProps.channelId);
      } else if (routeProps.channelId) {
        await openDirectChannel(routeProps.channelId);
      } else if (roomsStore.rooms.length) {
        const targetRoomId = roomsStore.entryRoomId();
        if (targetRoomId) {
          await router.replace({
            name: "room-entry",
            params: { roomId: targetRoomId },
            query: currentRoute.query,
          });
        } else {
          loading.value = false;
        }
      } else {
        loading.value = false;
      }
    } catch (caught) {
      if (!active.value || version !== initializationVersion) {
        return;
      }
      loadError.value = describeApiError(caught, "errors.roomLoad");
      toasts.error(loadError.value);
      loading.value = false;
    }
  }

  async function openRoom(roomId: string, requestedChannelId?: string): Promise<void> {
    initializationVersion++;
    const version = cancelQueries();
    loading.value = true;
    loadError.value = null;
    options.resetSearch();
    const nextMainTab = resolveRoomMainTab(options.loadMainTab(roomId), mobile.value);
    options.withoutMainTabPersist(() => {
      roomPanel.reset(nextMainTab);
    });
    currentRoomId.value = roomId;
    currentChannelId.value = undefined;
    roomsStore.rememberRoom(roomId);
    options.onBeforeOpenRoom();
    const hadCachedChannels = Boolean(channelsStore.loadedRooms[roomCacheKey(roomId, "channels")]);
    try {
      await refreshRoomChannels(roomId);
    } catch {
      if (version !== loadVersion || !active.value) {
        return;
      }
      if (!hadCachedChannels) {
        loadError.value = channelsStore.errors[roomCacheKey(roomId, "channels")] ?? {
          key: "errors.channelLoad",
        };
        toasts.error(loadError.value);
        loading.value = false;
        return;
      }
    }
    if (version !== loadVersion || !active.value) {
      return;
    }
    let channelId = requestedChannelId
      ? channelsStore.resolveChannelId(roomId, requestedChannelId)
      : channelsStore.entryChannelId(roomId);
    if (!channelId && requestedChannelId) {
      try {
        const lookedUp = await channelsStore.lookup(roomId, requestedChannelId);
        if (version !== loadVersion || !active.value) {
          return;
        }
        if (lookedUp.roomId === roomId) {
          channelId = lookedUp.id;
        }
      } catch {
        // Fall through to channel_not_found state.
      }
    }
    if (!channelId) {
      loadError.value = { key: "errors.channel_not_found" };
      loading.value = false;
      return;
    }
    const route = channelRoute(roomId, channelId);
    if (requestedChannelId !== route.params.channelId) {
      void router.replace(route);
    }
    await openChannel(roomId, channelId);
  }

  async function openChannel(
    roomId: string,
    channelId: string,
    showDetails = false,
  ): Promise<void> {
    options.resetSearch();
    currentChannelId.value = channelId;
    queueCursor.reset();
    channelsStore.remember(roomId, channelId);
    channelsStore.retainArchived(roomId, channelId);
    cancelQueries();
    const scope = roomsStore.snapshotKey(roomId, channelId);
    loadedQueryKey.value = undefined;
    delete roomsStore.snapshots[scope];
    options.onBeforeOpenChannel();
    roomPanel.changeChannel();
    if (showDetails || isArchivedChannel.value) {
      roomPanel.selectChannel(channelId);
    }
    messageQueue.reset();
    replyTo.value = undefined;
    options.openDraft(scope);
    if (!(await loadRoom({ initial: true }))) {
      return;
    }
    await nextTick();
    if (currentRoomId.value === roomId && currentChannelId.value === channelId) {
      timeline.value?.scrollToEnd();
    }
  }

  async function selectChannel(channelId: string): Promise<void> {
    const roomId = currentRoomId.value;
    if (!roomId) {
      return;
    }
    if (channelId === currentChannelId.value) {
      roomPanel.selectChannel(channelId);
      return;
    }
    await openChannel(roomId, channelId, true);
    if (currentRoomId.value === roomId && currentChannelId.value === channelId) {
      await router.push(channelRoute(roomId, channelId));
    }
  }

  async function retry(): Promise<void> {
    if (preferencesStore.error) {
      void preferencesStore.load();
    }
    if (currentRoomId.value && !currentChannelId.value) {
      await openRoom(currentRoomId.value, options.getProps().channelId);
    } else if (currentRoomId.value) {
      await loadRoom();
    } else {
      await initialize();
    }
  }

  async function refreshRoom(): Promise<void> {
    if (
      !currentRoomId.value ||
      !currentChannelId.value ||
      refreshingSessions.value ||
      sending.value ||
      options.isClearing()
    ) {
      return;
    }
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    const version = initializationVersion;
    refreshController = new AbortController();
    refreshingSessions.value = true;
    try {
      const runtimes = Array.from(
        new Set<AgentRuntime>(
          (snapshot.value?.sessions ?? []).map((session) => session.runtime ?? "codex"),
        ),
      );
      if (!runtimes.length) {
        runtimes.push("codex");
      }
      await Promise.all([
        ...runtimes.map((runtime) =>
          fetchRoomSessions(roomId, refreshController!.signal, channelId, runtime),
        ),
        refreshRoomChannels(roomId).catch(() => undefined),
      ]);
    } catch (caught) {
      if (active.value && version === initializationVersion) {
        toasts.error(describeApiError(caught, "errors.sessionRefresh"));
      }
    } finally {
      if (version === initializationVersion) {
        refreshingSessions.value = false;
      }
    }
    if (
      !active.value ||
      version !== initializationVersion ||
      roomId !== currentRoomId.value ||
      channelId !== currentChannelId.value ||
      !(await loadRoom())
    ) {
      return;
    }
    sessionModelsStore.refreshChannel(roomId, channelId);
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
      const version = loadVersion;
      try {
        const message = await fetchRoomMessage(
          roomId,
          messageId,
          queryController?.signal,
          channelId,
        );
        if (version !== loadVersion) {
          return;
        }
        selectedMemberId.value = undefined;
        options.resetSearch();
        if (!(await loadRoom({ aroundSeq: message.seq, preservePosition: false }))) {
          return;
        }
      } catch (caught) {
        if (version === loadVersion) {
          toasts.error(describeApiError(caught, "errors.reference"));
        }
        return;
      }
    }
    options.selectMessage(messageId);
    await nextTick();
    timeline.value?.scrollToMessage(messageId);
  }

  function pauseReads(): void {
    initializationVersion++;
    cancelQueries();
    messageQueue.cancel();
    refreshController?.abort();
    refreshingSessions.value = false;
    options.onPauseReads();
    speech.stopSpeech();
  }

  watch([currentRoomId, currentChannelId], () => {
    speech.stopSpeech();
  });

  onDeactivated(() => {
    active.value = false;
    pauseReads();
  });

  onActivated(() => {
    if (!activatedBefore) {
      activatedBefore = true;
      return;
    }
    active.value = true;
    queueCursor.reset();
    options.onActivatedResume();
    if (currentRoomId.value && currentChannelId.value) {
      void loadRoom();
    } else {
      void initialize();
    }
  });

  onBeforeUnmount(pauseReads);

  watch(
    () => {
      const routeProps = options.getProps();
      return [routeProps.roomId, routeProps.channelId] as const;
    },
    ([roomId, channelId]) => {
      if (!roomId && !channelId) {
        cancelQueries();
        messageQueue.reset();
        options.withoutMainTabPersist(() => {
          roomPanel.reset(defaultMainTabForViewport(mobile.value));
        });
        options.onResetRouteEmpty();
        currentRoomId.value = undefined;
        currentChannelId.value = undefined;
        void initialize();
        return;
      }
      if (!roomId && channelId) {
        if (
          currentRoomId.value &&
          channelsStore.loadedRooms[roomCacheKey(currentRoomId.value, "channels")] &&
          channelsStore.resolveChannelId(currentRoomId.value, channelId)
        ) {
          if (channelId !== currentChannelId.value) {
            void openChannel(currentRoomId.value, channelId);
          }
          return;
        }
        void openDirectChannel(channelId);
        return;
      }
      if (
        !roomId ||
        !channelId ||
        currentRoomId.value !== roomId ||
        !currentChannelId.value ||
        !channelsStore.loadedRooms[roomCacheKey(roomId, "channels")]
      ) {
        if (roomId) {
          void openRoom(roomId, channelId);
        }
        return;
      }
      if (!channelsStore.resolveChannelId(roomId, channelId)) {
        cancelQueries();
        messageQueue.reset();
        options.withoutMainTabPersist(() => {
          roomPanel.reset(defaultMainTabForViewport(mobile.value));
        });
        currentChannelId.value = undefined;
        loadError.value = { key: "errors.channel_not_found" };
        loading.value = false;
        return;
      }
      if (channelId !== currentChannelId.value) {
        void openChannel(roomId, channelId);
      }
    },
  );

  return {
    loadedQueryKey,
    currentQueryKey,
    messagesCurrent,
    loading,
    refreshingSessions,
    loadingOlder,
    loadingNewer,
    loadError,
    metadataLoader,
    getLoadVersion: () => loadVersion,
    getInitializationVersion: () => initializationVersion,
    cancelQueries,
    stopActiveEvents,
    refreshRoomChannels,
    loadChannelMetadata,
    clearUnavailableFilters,
    applyResourceChange,
    startEvents,
    loadRoom,
    loadLatest,
    loadOlder,
    loadNewer,
    refreshRoom,
    initialize,
    openRoom,
    openChannel,
    selectChannel,
    retry,
    jumpToMessageContext,
    showReference,
    pauseReads,
  };
}
