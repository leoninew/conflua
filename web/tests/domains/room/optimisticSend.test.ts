import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { computed, createRenderer, defineComponent, h, nextTick, ref, ssrContextKey } from "vue";

import type MessageTimeline from "@/domains/room/MessageTimeline.vue";
import type RoomComposer from "@/domains/room/RoomComposer.vue";
import type RoomDialogsHost from "@/domains/room/RoomDialogsHost.vue";
import { createMessagePublication } from "@/domains/room/messagePublication";
import { isOptimisticMessage } from "@/domains/room/optimisticMessage";
import type { useComposerFocus } from "@/domains/room/useComposerFocus";
import type { useMessageQueue } from "@/domains/room/useMessageQueue";
import type { useRoomDataSync } from "@/domains/room/useRoomDataSync";
import { useRoomDraft } from "@/domains/room/useRoomDraft";
import { useRoomEventStream } from "@/domains/room/useRoomEventStream";
import { useRoomInteractions } from "@/domains/room/useRoomInteractions";
import { useRoomPanel } from "@/domains/room/useRoomPanel";
import type { useRoomResourceMutations } from "@/domains/room/useRoomResourceMutations";
import type { useRoomSearch } from "@/domains/room/useRoomSearch";
import { createAppI18n } from "@/i18n";
import { ApiClientError } from "@/services/api";
import { channelCacheKey } from "@/services/cacheKeys";
import type * as roomApi from "@/services/roomApi";
import {
  fetchRoom,
  fetchRoomActivity,
  fetchRoomMessageUpdates,
  postRoomMessage,
  type Delivery,
  type Member,
  type MessageDraft,
  type RoomEventPage,
  type RoomMessage,
  type RoomSnapshot,
} from "@/services/roomApi";
import { subscribeRoomEvents } from "@/services/roomEvents";
import { createMessageDraftStorage } from "@/stores/messageDrafts";
import { useRoomsStore } from "@/stores/rooms";
import { useToastsStore } from "@/stores/toasts";

vi.mock("@/services/roomApi", async (importOriginal) => ({
  ...(await importOriginal<typeof roomApi>()),
  fetchRoom: vi.fn(),
  fetchRoomActivity: vi.fn(),
  fetchRoomMessageUpdates: vi.fn(),
  fetchRoomMetadata: vi.fn(),
  postRoomMessage: vi.fn(),
}));

vi.mock("@/services/roomEvents", () => ({
  subscribeRoomEvents: vi.fn(),
}));

interface MockNode {
  tag: string;
  parent: MockNode | null;
  children: MockNode[];
}

const testRenderer = createRenderer<MockNode, MockNode>({
  patchProp: () => undefined,
  insert(child, parent) {
    child.parent = parent;
    parent.children.push(child);
  },
  remove(child) {
    const parent = child.parent;
    if (parent) {
      const idx = parent.children.indexOf(child);
      if (idx !== -1) {
        parent.children.splice(idx, 1);
      }
      child.parent = null;
    }
  },
  createElement: (tag) => ({ tag, parent: null, children: [] }),
  createText: () => ({ tag: "#text", parent: null, children: [] }),
  createComment: () => ({ tag: "#comment", parent: null, children: [] }),
  setText: () => undefined,
  setElementText: () => undefined,
  parentNode: (node) => node.parent,
  nextSibling: () => null,
});

function memoryStorage() {
  const map = new Map<string, string>();
  return {
    getItem: (key: string) => map.get(key) ?? null,
    setItem: (key: string, value: string) => {
      map.set(key, value);
    },
    removeItem: (key: string) => {
      map.delete(key);
    },
  };
}

function makeMembers(): Member[] {
  return [
    {
      id: "human-1",
      name: "Alex",
      kind: "human",
      sessionId: null,
      groupId: null,
      initials: "AL",
      presence: "available",
      activity: "",
      activitySource: "human",
      observedAt: null,
      deletedAt: null,
    },
    {
      id: "agent-1",
      name: "Coder",
      kind: "agent",
      sessionId: "sess-1",
      groupId: null,
      initials: "CO",
      presence: "available",
      activity: "",
      activitySource: "codex",
      observedAt: null,
      deletedAt: null,
    },
  ];
}

function makeDelivery(
  id: string,
  status: Delivery["status"],
  updatedAt = "2026-12-31T08:00:01Z",
): Delivery {
  return {
    id,
    targetMemberId: "agent-1",
    targetSessionId: "sess-1",
    clientMessageId: `cm-${id}`,
    status,
    submissionMethod: status === "queued" ? "queue" : "prompt",
    steeredTurnId: null,
    updatedAt,
    deletedAt: null,
    queuedAt: status === "queued" ? updatedAt : null,
    receivedAt: status === "received" ? updatedAt : null,
    receivedItemId: status === "received" ? "item-1" : null,
    receivedTurnId: status === "received" ? "turn-1" : null,
    activationAttemptedAt: null,
    note: null,
    queuedSubmissionId: null,
    receipt: null,
    error: null,
  };
}

function makeSnapshot(overrides: Partial<RoomSnapshot> = {}): RoomSnapshot {
  return {
    room: {
      id: "room-1",
      name: "Conflua",
      workspacePath: "/work/conflua",
      rawWorkspacePath: "/work/conflua",
      description: "",
    },
    members: makeMembers(),
    groups: [],
    sessions: [],
    messages: [
      {
        id: "msg-1",
        publicationId: "pub-1",
        seq: 1,
        senderId: "human-1",
        senderName: "Alex",
        content: "Earlier message",
        mentionedMemberIds: ["agent-1"],
        recipientIds: ["agent-1"],
        replyToMessageId: null,
        createdAt: "2026-12-31T07:59:00Z",
        deliveries: [],
      },
    ],
    hasMore: false,
    nextBeforeSeq: null,
    hasNewer: false,
    nextAfterSeq: null,
    eventId: 10,
    summary: {
      totalMessages: 1,
      queuedCount: 0,
      receivedCount: 0,
      pendingCount: 0,
      submittingCount: 0,
      rejectedCount: 0,
      unknownCount: 0,
    },
    ...overrides,
  };
}

function setupHarness(options?: {
  hasNewer?: boolean;
  memberFilterInvalidatesMessagesCurrent?: boolean;
}) {
  const pinia = createPinia();
  setActivePinia(pinia);
  const roomsStore = useRoomsStore(pinia);
  const toasts = useToastsStore(pinia);
  const storage = memoryStorage();
  const roomId = "room-1";
  const channelId = "ch-1";
  const scope = channelCacheKey(roomId, channelId);
  const initialSnapshot = makeSnapshot({ hasNewer: options?.hasNewer ?? false });
  roomsStore.sync(initialSnapshot, channelId);

  const currentRoomId = ref<string | undefined>(roomId);
  const currentChannelId = ref<string | undefined>(channelId);
  const active = ref(true);
  const mobile = ref(false);
  const sending = ref(false);
  const replyTo = ref<RoomMessage | undefined>(undefined);
  const snapshot = computed(() =>
    currentRoomId.value && currentChannelId.value
      ? roomsStore.snapshots[roomsStore.snapshotKey(currentRoomId.value, currentChannelId.value)]
      : undefined,
  );
  const requestScope = computed(() =>
    currentRoomId.value && currentChannelId.value
      ? channelCacheKey(currentRoomId.value, currentChannelId.value)
      : undefined,
  );
  const visibleMessages = computed(() => snapshot.value?.messages ?? []);
  const roomPanel = useRoomPanel(() => visibleMessages.value);

  const scrollToEnd = vi.fn();
  const composerReset = vi.fn();
  const loadRoom = vi.fn().mockResolvedValue(true);
  const markTasksStale = vi.fn();
  const stopWs = vi.fn();
  let wsOnPage!: (page: RoomEventPage) => Promise<void>;
  vi.mocked(subscribeRoomEvents).mockImplementation((_room, _after, handler) => {
    wsOnPage = handler;
    return stopWs;
  });

  const initialSelectedMember = options?.memberFilterInvalidatesMessagesCurrent
    ? "agent-1"
    : undefined;
  if (initialSelectedMember) {
    roomPanel.selectMember(initialSelectedMember);
  }
  const messagesCurrent = computed(() => {
    if (!snapshot.value) {
      return false;
    }
    if (options?.memberFilterInvalidatesMessagesCurrent) {
      return roomPanel.selectedMemberId.value === initialSelectedMember;
    }
    return true;
  });

  const timelineRef = ref<InstanceType<typeof MessageTimeline> | undefined>({
    scrollToEnd,
    isAtEnd: () => true,
    scrollToMessage: vi.fn(),
    capturePosition: () => undefined,
    restorePosition: () => undefined,
  } as unknown as InstanceType<typeof MessageTimeline>);

  let interactions!: ReturnType<typeof useRoomInteractions>;
  let eventStream!: ReturnType<typeof useRoomEventStream>;
  let drafts!: ReturnType<typeof useRoomDraft>["drafts"];

  const Harness = defineComponent({
    setup() {
      const draftApi = useRoomDraft(createMessageDraftStorage(storage));
      drafts = draftApi.drafts;
      draftApi.open(scope);
      draftApi.drafts.value[scope] = {
        content: "Instant hello",
        mentionedMemberIds: ["agent-1"],
      };
      const publication = createMessagePublication(
        storage,
        toasts,
        (targetScope, sent, draftCopy) => {
          if (draftApi.finish(targetScope, sent, draftCopy) && targetScope === requestScope.value) {
            composerReset();
            replyTo.value = undefined;
          }
        },
      );

      eventStream = useRoomEventStream({
        active,
        locale: ref("zh-CN"),
        currentChannelId,
        isArchivedChannel: computed(() => false),
        replyTo,
        cancelReply: vi.fn(),
        filters: () => ({}),
        roomPanel,
        messageQueue: { reset: vi.fn() } as unknown as ReturnType<typeof useMessageQueue>,
        queueCursor: {
          reset: vi.fn(),
          resume: (eventId: number) => eventId,
          advance: vi.fn(),
        },
        timeline: timelineRef,
        getLoadVersion: () => 1,
        getSignal: () => undefined,
        markTasksStale,
        refreshRoomChannels: vi.fn().mockResolvedValue(undefined),
        loadChannelMetadata: vi.fn().mockResolvedValue(initialSnapshot),
        clearUnavailableFilters: () => false,
        loadRoom,
      });
      eventStream.start(roomsStore.snapshotKey(roomId, channelId), roomId, 1);

      interactions = useRoomInteractions({
        routeChannelId: () => currentChannelId.value,
        active,
        mobile,
        currentRoomId,
        currentChannelId,
        snapshot,
        isArchivedChannel: computed(() => false),
        composerScope: computed(() => requestScope.value ?? ""),
        requestScope,
        activeAgents: computed(() =>
          (snapshot.value?.members ?? []).filter((member) => member.kind === "agent"),
        ),
        activeMembers: computed(() => snapshot.value?.members ?? []),
        visibleMessages,
        queueMessages: ref([]),
        drafts: draftApi.drafts,
        sending,
        replyTo,
        composer: ref<InstanceType<typeof RoomComposer> | undefined>({
          reset: composerReset,
          selectSenderIfEmpty: vi.fn(),
        } as unknown as InstanceType<typeof RoomComposer>),
        dialogsHost: ref<InstanceType<typeof RoomDialogsHost> | undefined>(),
        timeline: timelineRef,
        composerFocus: {
          clear: vi.fn(),
          focusInChat: vi.fn(),
        } as unknown as ReturnType<typeof useComposerFocus>,
        roomPanel,
        search: {
          keyword: ref(""),
          searchOpen: ref(false),
          timelineFilterActive: computed(() => false),
          closeResults: vi.fn(),
          resetSearch: vi.fn(),
        } as unknown as ReturnType<typeof useRoomSearch>,
        dataSync: {
          loading: ref(false),
          loadError: ref(null),
          messagesCurrent,
          loadedQueryKey: ref("q"),
          loadRoom,
          selectChannel: vi.fn(),
        } as unknown as ReturnType<typeof useRoomDataSync>,
        mutations: {
          clearing: ref(false),
        } as unknown as ReturnType<typeof useRoomResourceMutations>,
        publication,
        withoutMainTabPersist: (fn) => fn(),
        isMainTabPersistSuspended: () => false,
        saveMainTab: vi.fn(),
      });

      return () => null;
    },
  });

  const container: MockNode = { tag: "root", parent: null, children: [] };
  const app = testRenderer.createApp({ render: () => h(Harness) });
  app.provide(ssrContextKey, { modules: new Set() });
  app.use(pinia);
  app.use(createAppI18n("zh-CN"));
  app.mount(container);

  return {
    app,
    roomId,
    channelId,
    currentChannelId,
    scope,
    roomsStore,
    roomPanel,
    interactions,
    drafts,
    sending,
    visibleMessages,
    scrollToEnd,
    composerReset,
    loadRoom,
    markTasksStale,
    stopWs,
    triggerWsPage: (page: RoomEventPage) => wsOnPage(page),
  };
}

describe("0ms optimistic send and routine loadRoom elimination", () => {
  beforeEach(() => {
    vi.resetAllMocks();
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("renders optimistic message at 0ms while POST is pending, replaces in-place on 201 without loadRoom/fetchRoom or WS reconnect, and merges subsequent WS updates cleanly", async () => {
    const h = setupHarness();
    const draft: MessageDraft = {
      content: "Instant hello",
      mentionedMemberIds: ["agent-1"],
    };

    let resolvePost!: (message: RoomMessage) => void;
    vi.mocked(postRoomMessage).mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolvePost = resolve;
        }),
    );

    // 1. 0ms optimistic render while POST is pending
    const sendPromise = h.interactions.sendMessage(draft);
    expect(h.sending.value).toBe(true);
    expect(h.visibleMessages.value).toHaveLength(2);
    const optimistic = h.visibleMessages.value[1]!;
    expect(isOptimisticMessage(optimistic)).toBe(true);
    expect(optimistic.id).toBe(`optimistic:${optimistic.publicationId}`);
    expect(optimistic.senderId).toBe("human-1");
    expect(optimistic.content).toBe("Instant hello");
    expect(optimistic.recipientIds).toEqual(["agent-1"]);
    expect(optimistic.deliveries).toEqual([]);
    // Detail panel does not jump to unconfirmed optimistic placeholder
    expect(h.roomPanel.message.value?.id).toBe("msg-1");

    await nextTick();
    expect(h.scrollToEnd).toHaveBeenCalledTimes(1);

    // 2. 201 response replaces optimistic placeholder in-place with zero loadRoom / fetchRoom and intact WS
    const confirmedMessage: RoomMessage = {
      id: "msg-2",
      publicationId: optimistic.publicationId,
      seq: 2,
      senderId: "human-1",
      senderName: "Alex",
      content: "Instant hello",
      mentionedMemberIds: ["agent-1"],
      recipientIds: ["agent-1"],
      replyToMessageId: null,
      createdAt: "2026-12-31T08:00:01Z",
      deliveries: [makeDelivery("del-2", "pending", "2026-12-31T08:00:01Z")],
    };
    resolvePost(confirmedMessage);
    await sendPromise;

    expect(h.sending.value).toBe(false);
    expect(h.visibleMessages.value).toHaveLength(2);
    expect(h.visibleMessages.value[1]).toEqual(confirmedMessage);
    expect(h.roomPanel.message.value?.id).toBe("msg-2");
    expect(h.loadRoom).not.toHaveBeenCalled();
    expect(fetchRoom).not.toHaveBeenCalled();
    expect(h.markTasksStale).not.toHaveBeenCalled();
    expect(h.stopWs).not.toHaveBeenCalled();
    expect(subscribeRoomEvents).toHaveBeenCalledTimes(1);
    expect(h.composerReset).toHaveBeenCalledTimes(1);

    // 3. Subsequent WS message & delivery events with same id/publicationId merge in-place without duplicates
    const wsDelivered: RoomMessage = {
      ...confirmedMessage,
      deliveries: [makeDelivery("del-2", "received", "2026-12-31T08:00:02Z")],
    };
    vi.mocked(fetchRoomActivity).mockResolvedValueOnce({
      summary: {
        totalMessages: 2,
        queuedCount: 0,
        receivedCount: 1,
        pendingCount: 0,
        submittingCount: 0,
        rejectedCount: 0,
        unknownCount: 0,
      },
      eventId: 12,
    });
    vi.mocked(fetchRoomMessageUpdates).mockResolvedValueOnce([wsDelivered]);

    await h.triggerWsPage({
      events: [
        { eventId: 11, kind: "message", entityId: "msg-2", messageId: "msg-2" },
        { eventId: 12, kind: "delivery", entityId: "del-2", messageId: "msg-2" },
      ],
      nextEventId: 12,
      hasMore: false,
      resyncRequired: false,
    });

    expect(h.visibleMessages.value).toHaveLength(2);
    expect(h.visibleMessages.value.map((m) => m.id)).toEqual(["msg-1", "msg-2"]);
    expect(h.visibleMessages.value[1]!.deliveries[0]!.status).toBe("received");
    expect(h.roomPanel.message.value?.deliveries[0]?.status).toBe("received");
    expect(h.loadRoom).not.toHaveBeenCalled();

    h.app.unmount();
  });

  it("removes optimistic placeholder on failure while retaining sendFailure and draft for one-click retry", async () => {
    const h = setupHarness();
    const draft: MessageDraft = {
      content: "Instant hello",
      mentionedMemberIds: ["agent-1"],
    };

    let rejectPost!: (error: unknown) => void;
    vi.mocked(postRoomMessage).mockImplementationOnce(
      () =>
        new Promise((_resolve, reject) => {
          rejectPost = reject;
        }),
    );

    const sendPromise = h.interactions.sendMessage(draft);
    expect(h.visibleMessages.value).toHaveLength(2);
    const optimisticPubId = h.visibleMessages.value[1]!.publicationId;
    expect(isOptimisticMessage(h.visibleMessages.value[1])).toBe(true);

    rejectPost(new ApiClientError("network down", "timeout"));
    await sendPromise;

    // Optimistic placeholder removed, draft intact, sendFailure recorded
    expect(h.visibleMessages.value.map((m) => m.id)).toEqual(["msg-1"]);
    expect(h.drafts.value[h.scope]?.content).toBe("Instant hello");
    expect(h.interactions.sendFailure.value?.draft.content).toBe("Instant hello");
    expect(h.composerReset).not.toHaveBeenCalled();
    expect(h.loadRoom).not.toHaveBeenCalled();

    // One-click retry reuses publicationId and confirms cleanly in-place
    vi.mocked(postRoomMessage).mockResolvedValueOnce({
      id: "msg-2",
      publicationId: optimisticPubId,
      seq: 2,
      senderId: "human-1",
      senderName: "Alex",
      content: "Instant hello",
      mentionedMemberIds: ["agent-1"],
      recipientIds: ["agent-1"],
      replyToMessageId: null,
      createdAt: "2026-12-31T08:00:05Z",
      deliveries: [],
    });

    await h.interactions.retryFailedSend();
    expect(vi.mocked(postRoomMessage).mock.calls[1]?.[1].publicationId).toBe(optimisticPubId);
    expect(h.interactions.sendFailure.value).toBeNull();
    expect(h.visibleMessages.value.map((m) => m.id)).toEqual(["msg-1", "msg-2"]);
    expect(h.loadRoom).not.toHaveBeenCalled();

    h.app.unmount();
  });

  it("falls back to loadRoom({ preservePosition: false }) when viewing historical page (hasNewer === true)", async () => {
    const h = setupHarness({ hasNewer: true });
    const draft: MessageDraft = {
      content: "Instant hello",
      mentionedMemberIds: ["agent-1"],
    };

    let resolvePost!: (message: RoomMessage) => void;
    vi.mocked(postRoomMessage).mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolvePost = resolve;
        }),
    );

    const sendPromise = h.interactions.sendMessage(draft);
    // Does not inject optimistic message into historical pagination page
    expect(h.visibleMessages.value.map((m) => m.id)).toEqual(["msg-1"]);

    resolvePost({
      id: "msg-99",
      publicationId: "pub-99",
      seq: 99,
      senderId: "human-1",
      senderName: "Alex",
      content: "Instant hello",
      mentionedMemberIds: ["agent-1"],
      recipientIds: ["agent-1"],
      replyToMessageId: null,
      createdAt: "2026-12-31T08:00:10Z",
      deliveries: [],
    });
    await sendPromise;

    expect(h.loadRoom).toHaveBeenCalledOnce();
    expect(h.loadRoom).toHaveBeenCalledWith({ preservePosition: false });
    h.app.unmount();
  });

  it("falls back to loadRoom({ preservePosition: false }) when clearing member filter invalidates messagesCurrent", async () => {
    const h = setupHarness({ memberFilterInvalidatesMessagesCurrent: true });
    const draft: MessageDraft = {
      content: "Instant hello",
      mentionedMemberIds: ["agent-1"],
    };

    vi.mocked(postRoomMessage).mockResolvedValueOnce({
      id: "msg-2",
      publicationId: "pub-2",
      seq: 2,
      senderId: "human-1",
      senderName: "Alex",
      content: "Instant hello",
      mentionedMemberIds: ["agent-1"],
      recipientIds: ["agent-1"],
      replyToMessageId: null,
      createdAt: "2026-12-31T08:00:10Z",
      deliveries: [],
    });

    await h.interactions.sendMessage(draft);

    expect(h.roomPanel.selectedMemberId.value).toBeUndefined();
    expect(h.loadRoom).toHaveBeenCalledOnce();
    expect(h.loadRoom).toHaveBeenCalledWith({ preservePosition: false });
    expect(h.visibleMessages.value.some((message) => isOptimisticMessage(message))).toBe(false);
    h.app.unmount();
  });

  it("keeps roomPanel details synced with WS received status when WS arrives before POST 201", async () => {
    const h = setupHarness();
    const draft: MessageDraft = {
      content: "Instant hello",
      mentionedMemberIds: ["agent-1"],
    };

    let resolvePost!: (message: RoomMessage) => void;
    vi.mocked(postRoomMessage).mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolvePost = resolve;
        }),
    );

    const sendPromise = h.interactions.sendMessage(draft);
    expect(h.visibleMessages.value).toHaveLength(2);
    const pubId = h.visibleMessages.value[1]!.publicationId!;

    // Simulate WS <5ms push delivering message + received delivery BEFORE POST 201 resolves
    const wsMessage: RoomMessage = {
      id: "msg-2",
      publicationId: pubId,
      seq: 2,
      senderId: "human-1",
      senderName: "Alex",
      content: "Instant hello",
      mentionedMemberIds: ["agent-1"],
      recipientIds: ["agent-1"],
      replyToMessageId: null,
      createdAt: "2026-12-31T08:00:01Z",
      deliveries: [makeDelivery("del-1", "received", "2026-12-31T08:00:02Z")],
    };
    vi.mocked(fetchRoomActivity).mockResolvedValueOnce({
      eventId: 12,
      summary: {
        totalMessages: 2,
        queuedCount: 0,
        receivedCount: 1,
        pendingCount: 0,
        submittingCount: 0,
        rejectedCount: 0,
        unknownCount: 0,
      },
    });
    vi.mocked(fetchRoomMessageUpdates).mockResolvedValueOnce([wsMessage]);

    await h.triggerWsPage({
      events: [
        {
          eventId: 11,
          kind: "message",
          entityId: "msg-2",
          messageId: "msg-2",
        },
        {
          eventId: 12,
          kind: "delivery",
          entityId: "del-1",
          messageId: "msg-2",
        },
      ],
      nextEventId: 12,
      hasMore: false,
      resyncRequired: false,
    });

    // Late POST 201 resolves with stale pending snapshot
    resolvePost({
      ...wsMessage,
      deliveries: [makeDelivery("del-1", "pending", "2026-12-31T08:00:01Z")],
    });
    await sendPromise;

    expect(h.visibleMessages.value).toHaveLength(2);
    expect(h.visibleMessages.value[1]!.deliveries[0]!.status).toBe("received");
    expect(h.roomPanel.message.value?.id).toBe("msg-2");
    expect(h.roomPanel.message.value?.deliveries[0]!.status).toBe("received");
    expect(h.loadRoom).not.toHaveBeenCalled();
    h.app.unmount();
  });

  it("does not append sequence gap into historical page when switching channels mid-send", async () => {
    const h = setupHarness({ hasNewer: true });
    const draft: MessageDraft = {
      content: "Instant hello",
      mentionedMemberIds: ["agent-1"],
    };

    let resolvePost!: (message: RoomMessage) => void;
    vi.mocked(postRoomMessage).mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolvePost = resolve;
        }),
    );

    const sendPromise = h.interactions.sendMessage(draft);
    // Switch away to channel B before 201 resolves
    h.currentChannelId.value = "ch-2";

    resolvePost({
      id: "msg-200",
      publicationId: "pub-200",
      seq: 200,
      senderId: "human-1",
      senderName: "Alex",
      content: "Instant hello",
      mentionedMemberIds: ["agent-1"],
      recipientIds: ["agent-1"],
      replyToMessageId: null,
      createdAt: "2026-12-31T08:00:10Z",
      deliveries: [],
    });
    await sendPromise;

    const ch1Snapshot = h.roomsStore.snapshots[h.roomsStore.snapshotKey("room-1", "ch-1")]!;
    expect(ch1Snapshot.messages.map((m) => m.id)).toEqual(["msg-1"]);
    expect(ch1Snapshot.summary.totalMessages).toBe(1);
    expect(h.loadRoom).not.toHaveBeenCalled();
    h.app.unmount();
  });
});
