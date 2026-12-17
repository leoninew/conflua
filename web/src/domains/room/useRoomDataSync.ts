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
import { useRoute, useRouter, type LocationQuery, type LocationQueryRaw } from "vue-router";

import type MessageTimeline from "@/domains/room/MessageTimeline.vue";
import { messageQueryKey } from "@/domains/room/roomMessageQuery";
import { createRoomMetadataLoader } from "@/domains/room/roomMetadataLoader";
import type { useMessageQueue } from "@/domains/room/useMessageQueue";
import { useRoomEventStream } from "@/domains/room/useRoomEventStream";
import { useRoomMessageSync } from "@/domains/room/useRoomMessageSync";
import {
  defaultMainTabForViewport,
  resolveRoomMainTab,
  type RoomMainTab,
  type useRoomPanel,
} from "@/domains/room/useRoomPanel";
import type { MessageDescriptor } from "@/i18n";
import { describeApiError } from "@/services/api";
import { roomCacheKey } from "@/services/cacheKeys";
import { fetchChannel } from "@/services/channelApi";
import {
  fetchRoomMetadata,
  fetchRoomSessions,
  type AgentRuntime,
  type Member,
  type MessageDraft,
  type MessageQuery,
  type Room,
  type RoomMessage,
  type RoomMetadata,
  type RoomSnapshot,
} from "@/services/roomApi";
import { useSpeechPlayback } from "@/services/speechPlayback";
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

export function readRepoQuery(query: LocationQuery): string | undefined {
  const raw = Array.isArray(query.repo) ? query.repo[0] : query.repo;
  if (typeof raw !== "string") {
    return undefined;
  }
  const trimmed = raw.trim();
  return trimmed.length > 0 ? trimmed : undefined;
}

export function stripRepoQuery(query: LocationQuery): LocationQueryRaw {
  const next: LocationQueryRaw = { ...query };
  delete next.repo;
  return next;
}

export type RequestedRoomResolution =
  | { kind: "matched"; roomId: string }
  | { kind: "rematched"; roomId: string }
  | { kind: "fallback"; roomId: string | undefined }
  | { kind: "passthrough"; roomId: string };

export function resolveRequestedRoomId(options: {
  requestedRoomId: string;
  repoQuery?: string;
  rooms: readonly Room[];
  entryRoomId: () => string | undefined;
}): RequestedRoomResolution {
  if (options.rooms.some((room) => room.id === options.requestedRoomId)) {
    return { kind: "matched", roomId: options.requestedRoomId };
  }
  const repo = options.repoQuery?.trim();
  if (!repo) {
    return { kind: "passthrough", roomId: options.requestedRoomId };
  }
  const matchedByRepo = options.rooms.find((room) => room.repositoryKey?.trim() === repo);
  if (matchedByRepo) {
    return { kind: "rematched", roomId: matchedByRepo.id };
  }
  return { kind: "fallback", roomId: options.entryRoomId() };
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
  const { selectedMemberId, target: detailTarget } = roomPanel;

  let activatedBefore = false;
  let loadVersion = 0;
  let initializationVersion = 0;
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
    eventStream.stop();
    queryController?.abort();
    queryController = new AbortController();
    loadingOlder.value = false;
    loadingNewer.value = false;
    return ++loadVersion;
  }

  function stopActiveEvents(): void {
    eventStream.stop();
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
      void messageSync.loadRoom();
    }
  }

  const eventStream = useRoomEventStream({
    active,
    locale,
    currentChannelId,
    isArchivedChannel,
    replyTo,
    cancelReply: options.cancelReply,
    getDraftReplyMessageId: () =>
      requestScope.value ? drafts.value[requestScope.value]?.replyToMessageId : undefined,
    filters: options.filters,
    roomPanel,
    messageQueue,
    queueCursor,
    timeline,
    getLoadVersion: () => loadVersion,
    getSignal: () => queryController?.signal,
    markTasksStale: options.markTasksStale,
    refreshRoomChannels,
    loadChannelMetadata,
    clearUnavailableFilters,
    loadRoom: () => messageSync.loadRoom(),
  });

  const messageSync = useRoomMessageSync({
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
    filters: options.filters,
    resetSearch: options.resetSearch,
    cancelReply: options.cancelReply,
    roomPanel,
    timeline,
    getLoadVersion: () => loadVersion,
    getSignal: () => queryController?.signal,
    cancelQueries,
    startEvents: eventStream.start,
    clearUnavailableFilters,
    markTasksStale: options.markTasksStale,
    selectMessage: options.selectMessage,
  });

  const startEvents = eventStream.start;
  const { loadRoom, loadLatest, loadOlder, loadNewer, jumpToMessageContext, showReference } =
    messageSync;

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
        const resolution = resolveRequestedRoomId({
          requestedRoomId: routeProps.roomId,
          repoQuery: readRepoQuery(currentRoute.query),
          rooms: roomsStore.rooms,
          entryRoomId: () => roomsStore.entryRoomId(),
        });
        if (resolution.kind === "rematched") {
          await router.replace({
            name: "room-entry",
            params: { roomId: resolution.roomId },
            query: stripRepoQuery(currentRoute.query),
          });
          return;
        }
        if (resolution.kind === "fallback") {
          toasts.info({ key: "shuttle.fallbackToast" });
          if (resolution.roomId) {
            await router.replace({
              name: "room-entry",
              params: { roomId: resolution.roomId },
              query: stripRepoQuery(currentRoute.query),
            });
          } else {
            await router.replace({
              name: "room",
              query: stripRepoQuery(currentRoute.query),
            });
            loading.value = false;
          }
          return;
        }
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
    if (requestedChannelId !== route.params.channelId || readRepoQuery(currentRoute.query)) {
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
          const repoQuery = readRepoQuery(currentRoute.query);
          if (repoQuery && !roomsStore.rooms.some((room) => room.id === roomId)) {
            void initialize();
            return;
          }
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
