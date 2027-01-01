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

import { readSeqQuery, stripSeqQuery } from "@/domains/room/messageDeepLink";
import { messageQueryKey } from "@/domains/room/roomMessageQuery";
import { createRoomMetadataLoader } from "@/domains/room/roomMetadataLoader";
import { resolveEntryRoomId } from "@/domains/room/roomSelection";
import type { useMessageQueue } from "@/domains/room/useMessageQueue";
import { useRoomEventStream, type TimelineHandle } from "@/domains/room/useRoomEventStream";
import { useRoomMessageSync } from "@/domains/room/useRoomMessageSync";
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
import { onNetworkReconnect } from "@/services/networkStatus";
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
import { useDirectChatStore } from "@/stores/directChat";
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

type MissingResourceCode = "channel_not_found" | "room_not_found";

function isMissingResourceError(
  caught: unknown,
  codes: readonly MissingResourceCode[],
): caught is ApiClientError & { code: MissingResourceCode } {
  return (
    caught instanceof ApiClientError &&
    caught.kind === "http_error" &&
    caught.code !== undefined &&
    (codes as readonly string[]).includes(caught.code)
  );
}

function stripTransientRouteQueries(query: LocationQuery): LocationQueryRaw {
  const next = stripSeqQuery(query);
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

export function hasRoomWorkbenchContext(input: {
  hasSnapshot: boolean;
  roomId: string | undefined;
  channelId: string | undefined;
  hasRoom: boolean;
  channelsLoaded: boolean;
}): boolean {
  return Boolean(
    input.hasSnapshot ||
    (input.roomId && input.channelId && (input.hasRoom || input.channelsLoaded)),
  );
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
  removeMainTab?: (roomId: string) => void;
  roomPanel: ReturnType<typeof useRoomPanel>;
  messageQueue: ReturnType<typeof useMessageQueue>;
  queueCursor: ReturnType<ReturnType<typeof useMessageQueue>["followEvents"]>;
  timeline: Ref<TimelineHandle | undefined>;
  markTasksStale: () => void;
  selectMessage: (messageId: string) => void;
  onBeforeOpenRoom: () => void;
  onBeforeOpenChannel: () => void;
  onPauseReads: () => void;
  onActivatedResume: () => void;
  onResetRouteEmpty: () => void;
};

export function useRoomDataSync(options: RoomDataSyncOptions) {
  const { locale, t } = useI18n();
  const speech = useSpeechPlayback();
  const currentRoute = useRoute();
  const router = useRouter();
  const roomsStore = useRoomsStore();
  const channelsStore = useChannelsStore();
  const directChatStore = useDirectChatStore();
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
  let pendingOpenRoomReplace: { channelId: string; version: number } | undefined;
  let queryController: AbortController | undefined;
  let refreshController: AbortController | undefined;
  const paginationControl: { cancel?: () => void } = {};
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
  const jumpTargetMessageId = ref<string>();
  const JUMP_HIGHLIGHT_DURATION_MS = 2200;
  let jumpHighlightTimer: ReturnType<typeof setTimeout> | undefined;

  function clearJumpHighlight(): void {
    clearTimeout(jumpHighlightTimer);
    jumpHighlightTimer = undefined;
    jumpTargetMessageId.value = undefined;
  }

  function triggerJumpHighlight(messageId: string): void {
    clearTimeout(jumpHighlightTimer);
    jumpTargetMessageId.value = messageId;
    jumpHighlightTimer = setTimeout(() => {
      jumpHighlightTimer = undefined;
      if (jumpTargetMessageId.value === messageId) {
        jumpTargetMessageId.value = undefined;
      }
    }, JUMP_HIGHLIGHT_DURATION_MS);
  }

  function cancelQueries(): number {
    eventStream.stop();
    paginationControl.cancel?.();
    queryController?.abort();
    queryController = new AbortController();
    loadingOlder.value = false;
    loadingNewer.value = false;
    return ++loadVersion;
  }

  function stopActiveEvents(): void {
    eventStream.stop();
  }

  async function refreshRoomChannels(
    roomId: string,
    refreshOptions?: { background?: boolean },
  ): Promise<void> {
    await channelsStore.load(roomId, true, refreshOptions);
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
    getChannelName: (targetChannelId) =>
      currentRoomId.value
        ? channelsStore.channel(currentRoomId.value, targetChannelId)?.name
        : undefined,
    onAlertNavigate: (targetChannelId, seq) => {
      void router.push({
        ...channelRoute(currentRoomId.value ?? "", targetChannelId),
        query: { seq: String(seq) },
      });
    },
    formatAlertTitle: (sender, room) => t("alerts.notificationTitle", { sender, room }),
  });

  const messageSync = useRoomMessageSync({
    active,
    currentRoomId,
    currentChannelId,
    snapshot,
    isArchivedChannel,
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
    refreshRoomChannels,
    loadChannelMetadata,
    clearUnavailableFilters,
    markTasksStale: options.markTasksStale,
    selectMessage: options.selectMessage,
    onResourceNotFound: async (code, roomId, channelId) => {
      if (code === "room_not_found") {
        return fallbackToEntryRoom({
          ensureRoomsLoaded: true,
          evictRoomId: roomId,
          checkCurrent: () => active.value,
        });
      }
      try {
        await refreshRoomChannels(roomId);
      } catch (caught) {
        if (isMissingResourceError(caught, ["room_not_found", "channel_not_found"])) {
          return fallbackToEntryRoom({
            ensureRoomsLoaded: true,
            evictRoomId: roomId,
            checkCurrent: () => active.value,
          });
        }
        return false;
      }
      if (!active.value || currentRoomId.value !== roomId) {
        return true;
      }
      const nextChannelId = channelsStore.entryChannelId(roomId);
      if (!nextChannelId || nextChannelId === channelId) {
        return false;
      }
      await openRoom(roomId, nextChannelId);
      return true;
    },
  });

  paginationControl.cancel = messageSync.cancelPagination;
  const startEvents = eventStream.start;
  const {
    canIncrementalCatchUp,
    catchUpRoom,
    loadRoom,
    loadLatest,
    loadOlder,
    loadNewer,
    jumpToMessageContext,
    showReference,
  } = messageSync;

  async function reconnectNow(): Promise<boolean> {
    if (!currentRoomId.value || !currentChannelId.value) {
      return false;
    }
    eventStream.stop();
    return loadRoom();
  }

  const unsubscribeNetworkReconnect = onNetworkReconnect(() => {
    if (active.value && currentRoomId.value && currentChannelId.value) {
      void reconnectNow();
    }
  });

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

  async function fallbackToEntryRoom(fallbackOptions?: {
    ensureRoomsLoaded?: boolean;
    evictRoomId?: string;
    checkCurrent?: () => boolean;
  }): Promise<boolean> {
    const isCurrent = fallbackOptions?.checkCurrent ?? (() => active.value);
    if (fallbackOptions?.evictRoomId) {
      roomsStore.evictRoom(fallbackOptions.evictRoomId);
    }
    if (fallbackOptions?.ensureRoomsLoaded && !roomsStore.rooms.length) {
      try {
        await roomsStore.load();
      } catch {
        return false;
      }
      if (!isCurrent()) {
        return false;
      }
      if (fallbackOptions.evictRoomId) {
        roomsStore.evictRoom(fallbackOptions.evictRoomId);
      }
    }
    const cleanedQuery = stripTransientRouteQueries(currentRoute.query);
    const fallbackRoomId = roomsStore.entryRoomId();
    currentRoomId.value = undefined;
    currentChannelId.value = undefined;
    loadError.value = null;
    if (fallbackRoomId) {
      await router.replace({
        name: "room-entry",
        params: { roomId: fallbackRoomId },
        query: cleanedQuery,
      });
      return true;
    }
    await router.replace({
      name: "room",
      query: cleanedQuery,
    });
    if (isCurrent()) {
      loading.value = false;
    }
    return true;
  }

  async function openDirectChannel(
    channelId: string,
    openOptions?: { roomsLoaded?: boolean },
  ): Promise<void> {
    const version = ++initializationVersion;
    const isCurrent = () => active.value && version === initializationVersion;
    loading.value = true;
    loadError.value = null;
    try {
      const roomId = await resolveRoomIdForChannel(channelId);
      if (!isCurrent()) {
        return;
      }
      if (!roomId) {
        if (
          await fallbackToEntryRoom({
            ensureRoomsLoaded: !openOptions?.roomsLoaded,
            checkCurrent: isCurrent,
          })
        ) {
          return;
        }
        if (!isCurrent()) {
          return;
        }
        loadError.value = { key: "errors.channel_not_found" };
        loading.value = false;
        return;
      }
      await openRoom(roomId, channelId);
    } catch (caught) {
      if (!isCurrent()) {
        return;
      }
      if (isMissingResourceError(caught, ["channel_not_found", "room_not_found"])) {
        if (
          await fallbackToEntryRoom({
            ensureRoomsLoaded: !openOptions?.roomsLoaded,
            checkCurrent: isCurrent,
          })
        ) {
          return;
        }
        if (!isCurrent()) {
          return;
        }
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
        await openDirectChannel(routeProps.channelId, { roomsLoaded: true });
      } else if (roomsStore.rooms.length) {
        const targetRoomId = roomsStore.entryRoomId() ?? resolveEntryRoomId(roomsStore.rooms);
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
    clearJumpHighlight();
    const version = cancelQueries();
    loading.value = true;
    loadError.value = null;
    options.resetSearch();
    const nextMainTab = resolveRoomMainTab(options.loadMainTab(roomId), mobile.value);
    options.withoutMainTabPersist(() => {
      roomPanel.reset(nextMainTab);
    });
    const hadCachedChannels = Boolean(channelsStore.loadedRooms[roomCacheKey(roomId, "channels")]);
    const cachedCandidateChannelId = hadCachedChannels
      ? requestedChannelId
        ? channelsStore.resolveChannelId(roomId, requestedChannelId)
        : channelsStore.entryChannelId(roomId)
      : undefined;

    currentRoomId.value = roomId;
    if (cachedCandidateChannelId) {
      currentChannelId.value = cachedCandidateChannelId;
      options.onBeforeOpenRoom();
      // SWR: keep workbench mounted on cached room and refresh channel list in the background.
      void refreshRoomChannels(roomId, { background: true }).then(
        () => {
          if (!active.value || currentRoomId.value !== roomId) {
            return;
          }
          if (
            currentChannelId.value &&
            !channelsStore.resolveChannelId(roomId, currentChannelId.value)
          ) {
            const fallbackId = channelsStore.entryChannelId(roomId);
            if (fallbackId) {
              void openChannel(roomId, fallbackId, false);
            }
          }
        },
        async (caught) => {
          if (!active.value || currentRoomId.value !== roomId) {
            return;
          }
          if (isMissingResourceError(caught, ["room_not_found", "channel_not_found"])) {
            await fallbackToEntryRoom({
              ensureRoomsLoaded: true,
              evictRoomId: roomId,
              checkCurrent: () => active.value && currentRoomId.value === roomId,
            });
          }
        },
      );
    } else {
      currentChannelId.value = undefined;
      options.onBeforeOpenRoom();
      try {
        await refreshRoomChannels(roomId);
      } catch (caught) {
        if (version !== loadVersion || !active.value) {
          return;
        }
        if (isMissingResourceError(caught, ["room_not_found", "channel_not_found"])) {
          if (
            await fallbackToEntryRoom({
              ensureRoomsLoaded: true,
              evictRoomId: roomId,
              checkCurrent: () => version === loadVersion && active.value,
            })
          ) {
            return;
          }
          if (version !== loadVersion || !active.value) {
            return;
          }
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
    }
    roomsStore.rememberRoom(roomId);
    const isProjectEntryCacheMiss =
      !requestedChannelId && !channelsStore.cachedActiveChannelId(roomId);
    if (isProjectEntryCacheMiss) {
      channelsStore.clearSelection(roomId);
      options.removeMainTab?.(roomId);
      options.withoutMainTabPersist(() => {
        roomPanel.reset(defaultMainTabForViewport(mobile.value));
      });
    }
    let channelId =
      cachedCandidateChannelId ??
      (requestedChannelId
        ? channelsStore.resolveChannelId(roomId, requestedChannelId)
        : channelsStore.entryChannelId(roomId));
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
        // Fall through to room entry channel fallback / channel_not_found state.
      }
    }
    if (!channelId && requestedChannelId) {
      channelId = channelsStore.entryChannelId(roomId);
    }
    if (!channelId) {
      loadError.value = { key: "errors.channel_not_found" };
      loading.value = false;
      return;
    }
    const route = channelRoute(roomId, channelId);
    const currentRouteChannelId =
      typeof currentRoute.params.channelId === "string" ? currentRoute.params.channelId : undefined;
    const requestedSeq = readSeqQuery(currentRoute.query);
    const hasRepoQuery = Boolean(readRepoQuery(currentRoute.query));
    const hasSeqParam = Object.prototype.hasOwnProperty.call(currentRoute.query, "seq");
    const shouldReplaceRoute =
      currentRoute.name !== route.name ||
      currentRouteChannelId !== route.params.channelId ||
      requestedChannelId !== route.params.channelId ||
      hasRepoQuery ||
      hasSeqParam;
    const cleanedQuery = shouldReplaceRoute ? stripSeqQuery(currentRoute.query) : undefined;
    if (cleanedQuery) {
      delete cleanedQuery.repo;
    }
    const openChannelPromise = openChannel(roomId, channelId, false, requestedSeq, {
      rememberSelection: !(isProjectEntryCacheMiss && mobile.value),
    });
    let replacePromise: Promise<unknown> | undefined;
    if (shouldReplaceRoute) {
      const replaceToken = { channelId, version: loadVersion };
      pendingOpenRoomReplace = replaceToken;
      replacePromise = router
        .replace({
          ...route,
          ...(cleanedQuery && Object.keys(cleanedQuery).length ? { query: cleanedQuery } : {}),
        })
        .catch(() => undefined)
        .finally(() => {
          void nextTick().then(() => {
            if (pendingOpenRoomReplace === replaceToken) {
              pendingOpenRoomReplace = undefined;
            }
          });
        });
    }
    await openChannelPromise;
    await replacePromise;
  }

  async function focusRequestedSeqMessage(
    roomId: string,
    channelId: string,
    requestedSeq: number,
  ): Promise<void> {
    const found = visibleMessages.value.find((message) => message.seq === requestedSeq);
    if (found) {
      if (roomPanel.mainTab.value !== "chat") {
        roomPanel.mainTab.value = "chat";
      }
      options.selectMessage(found.id);
      triggerJumpHighlight(found.id);
      await nextTick();
      if (currentRoomId.value === roomId && currentChannelId.value === channelId) {
        timeline.value?.scrollToMessage(found.id);
      }
      return;
    }
    toasts.info({ key: "timeline.messageNotFound", params: { seq: requestedSeq } });
    await loadLatest();
  }

  function replaceWithoutSeqQuery(): void {
    const cleanedQuery = stripSeqQuery(currentRoute.query);
    delete cleanedQuery.repo;
    if (currentRoute.name) {
      void router.replace({
        name: currentRoute.name,
        params: currentRoute.params,
        query: cleanedQuery,
      });
      return;
    }
    void router.replace({
      path: currentRoute.path,
      query: cleanedQuery,
    });
  }

  async function jumpToSeqInCurrentChannel(requestedSeq: number): Promise<void> {
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    if (!roomId || !channelId || !active.value) {
      return;
    }
    clearJumpHighlight();
    replaceWithoutSeqQuery();
    if (roomPanel.mainTab.value !== "chat") {
      roomPanel.mainTab.value = "chat";
    }
    const existing = visibleMessages.value.find((message) => message.seq === requestedSeq);
    if (existing) {
      options.selectMessage(existing.id);
      triggerJumpHighlight(existing.id);
      await nextTick();
      if (currentRoomId.value === roomId && currentChannelId.value === channelId) {
        timeline.value?.scrollToMessage(existing.id);
      }
      return;
    }
    options.resetSearch();
    if (!(await loadRoom({ aroundSeq: requestedSeq, preservePosition: false }))) {
      return;
    }
    if (currentRoomId.value !== roomId || currentChannelId.value !== channelId) {
      return;
    }
    await focusRequestedSeqMessage(roomId, channelId, requestedSeq);
  }

  async function openChannel(
    roomId: string,
    channelId: string,
    showDetails = false,
    explicitSeq?: number,
    openOptions?: { rememberSelection?: boolean },
  ): Promise<void> {
    const requestedSeq = explicitSeq ?? readSeqQuery(currentRoute.query);
    if (
      explicitSeq === undefined &&
      Object.prototype.hasOwnProperty.call(currentRoute.query, "seq")
    ) {
      replaceWithoutSeqQuery();
    }
    clearJumpHighlight();
    options.resetSearch();
    currentChannelId.value = channelId;
    queueCursor.reset();
    if (openOptions?.rememberSelection !== false) {
      channelsStore.remember(roomId, channelId);
    }
    channelsStore.retainArchived(roomId, channelId);
    cancelQueries();
    const scope = roomsStore.snapshotKey(roomId, channelId);
    const hasCachedSnapshot = Boolean(roomsStore.snapshots[scope]);
    loadedQueryKey.value =
      hasCachedSnapshot && requestedSeq === undefined ? currentQueryKey.value : undefined;
    options.onBeforeOpenChannel();
    roomPanel.changeChannel();
    if (showDetails || isArchivedChannel.value) {
      roomPanel.selectChannel(channelId);
    }
    messageQueue.reset();
    replyTo.value = undefined;
    options.openDraft(scope);
    if (requestedSeq !== undefined) {
      if (!(await loadRoom({ aroundSeq: requestedSeq, initial: true, preservePosition: false }))) {
        return;
      }
      if (currentRoomId.value !== roomId || currentChannelId.value !== channelId) {
        return;
      }
      await focusRequestedSeqMessage(roomId, channelId, requestedSeq);
      return;
    }
    const loadPromise = canIncrementalCatchUp(roomId, channelId)
      ? catchUpRoom({ initial: true })
      : loadRoom({ initial: true, preservePosition: false });
    if (hasCachedSnapshot) {
      await nextTick();
      if (currentRoomId.value === roomId && currentChannelId.value === channelId) {
        timeline.value?.scrollToEnd();
      }
    }
    const isDirect = roomsStore.rooms.some(
      (room) => room.id === roomId && room.roomKind === "direct",
    );
    if (isDirect) {
      void directChatStore
        .loadState(channelId, {
          knownMessages: roomsStore.snapshots[scope]?.messages,
        })
        .catch(() => undefined);
    }
    if (!(await loadPromise)) {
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
      channelsStore.remember(roomId, channelId);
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
    } else if (currentRoomId.value && currentChannelId.value) {
      const roomId = currentRoomId.value;
      const channelId = currentChannelId.value;
      const wasInitialEmpty = !messagesCurrent.value;
      if (!(await loadRoom(wasInitialEmpty ? { preservePosition: false } : {}))) {
        return;
      }
      if (wasInitialEmpty) {
        await nextTick();
        if (currentRoomId.value === roomId && currentChannelId.value === channelId) {
          timeline.value?.scrollToEnd();
        }
      }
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
    clearJumpHighlight();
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

  watch(
    visibleMessages,
    (messages) => {
      const channelId = currentChannelId.value;
      if (!channelId || !messages.length) {
        return;
      }
      const isDirect = roomsStore.rooms.some(
        (room) => room.id === currentRoomId.value && room.roomKind === "direct",
      );
      if (isDirect) {
        directChatStore.reconcileMessages(channelId, messages);
      }
    },
    { flush: "sync" },
  );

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
      if (canIncrementalCatchUp(currentRoomId.value, currentChannelId.value)) {
        void catchUpRoom({ initial: false });
      } else {
        void loadRoom();
      }
    } else {
      void initialize();
    }
  });

  onBeforeUnmount(() => {
    unsubscribeNetworkReconnect();
    pauseReads();
  });

  watch(
    () => currentRoute.query.seq,
    (nextSeq) => {
      const requestedSeq = readSeqQuery({ seq: nextSeq });
      if (requestedSeq === undefined) {
        return;
      }
      const routeProps = options.getProps();
      if (
        !active.value ||
        !currentRoomId.value ||
        !currentChannelId.value ||
        (routeProps.channelId && routeProps.channelId !== currentChannelId.value)
      ) {
        return;
      }
      void jumpToSeqInCurrentChannel(requestedSeq);
    },
  );

  watch(
    () => {
      const routeProps = options.getProps();
      return [routeProps.roomId, routeProps.channelId] as const;
    },
    ([roomId, channelId]) => {
      if (!roomId && !channelId) {
        clearJumpHighlight();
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
          if (
            pendingOpenRoomReplace &&
            pendingOpenRoomReplace.channelId === channelId &&
            pendingOpenRoomReplace.version !== loadVersion
          ) {
            pendingOpenRoomReplace = undefined;
            return;
          }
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
    jumpTargetMessageId,
    metadataLoader,
    syncState: eventStream.syncState,
    showReconnectBanner: eventStream.showReconnectBanner,
    getLoadVersion: () => loadVersion,
    getInitializationVersion: () => initializationVersion,
    cancelQueries,
    stopActiveEvents,
    refreshRoomChannels,
    loadChannelMetadata,
    clearUnavailableFilters,
    applyResourceChange,
    startEvents,
    reconnectNow,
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
    triggerJumpHighlight,
    showReference,
    pauseReads,
  };
}
