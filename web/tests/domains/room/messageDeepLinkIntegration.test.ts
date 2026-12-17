import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { computed, createRenderer, defineComponent, h, nextTick, ref, ssrContextKey } from "vue";
import { createMemoryHistory, createRouter } from "vue-router";

import type MessageTimeline from "@/domains/room/MessageTimeline.vue";
import type { useMessageQueue } from "@/domains/room/useMessageQueue";
import { useRoomDataSync } from "@/domains/room/useRoomDataSync";
import { useRoomPanel } from "@/domains/room/useRoomPanel";
import { createAppI18n } from "@/i18n";
import type * as channelApi from "@/services/channelApi";
import type { Channel } from "@/services/channelApi";
import type * as roomApi from "@/services/roomApi";
import type { Room, RoomMessage, RoomSnapshot } from "@/services/roomApi";
import { useChannelsStore } from "@/stores/channels";
import { useRoomsStore } from "@/stores/rooms";
import { useToastsStore } from "@/stores/toasts";

const fetchRoomMock = vi.fn();
const fetchRoomMessageMock = vi.fn();
const fetchRoomMessagesMock = vi.fn();
const fetchChannelMock = vi.fn();

vi.mock("@/services/roomApi", async (importOriginal) => ({
  ...(await importOriginal<typeof roomApi>()),
  fetchRoom: (...args: unknown[]) => fetchRoomMock(...args),
  fetchRoomMessage: (...args: unknown[]) => fetchRoomMessageMock(...args),
  fetchRoomMessages: (...args: unknown[]) => fetchRoomMessagesMock(...args),
  fetchRoomMetadata: vi.fn(),
  fetchRoomSessions: vi.fn(),
}));

vi.mock("@/services/channelApi", async (importOriginal) => ({
  ...(await importOriginal<typeof channelApi>()),
  fetchChannel: (...args: unknown[]) => fetchChannelMock(...args),
}));

vi.mock("@/services/roomEvents", () => ({
  subscribeRoomEvents: vi.fn(() => () => undefined),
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

function makeRoom(id = "room-1"): Room {
  return {
    id,
    name: "Conflua",
    workspacePath: "D:/work/conflua",
    rawWorkspacePath: "D:\\work\\conflua",
    description: "",
  };
}

function makeChannel(id = "ch-1", roomId = "room-1"): Channel {
  return {
    id,
    roomId,
    name: "default",
    description: "",
    isDefault: true,
    workingPath: "D:/work/conflua",
    status: "active",
    workspaceKind: "existing",
    createdAt: "2026-12-17T00:00:00Z",
  };
}

function makeMessage(seq: number): RoomMessage {
  return {
    id: `msg-${seq}`,
    publicationId: `pub-${seq}`,
    seq,
    senderId: "member-1",
    senderName: "Alice",
    content: `Message #${seq}`,
    mentionedMemberIds: [],
    recipientIds: [],
    groupMentions: [],
    replyToMessageId: null,
    deliveries: [],
    createdAt: "2026-12-17T01:00:00Z",
  };
}

function makeSnapshot(messages: RoomMessage[]): RoomSnapshot {
  return {
    room: makeRoom(),
    members: [],
    groups: [],
    sessions: [],
    messages,
    hasMore: false,
    nextBeforeSeq: null,
    hasNewer: false,
    eventId: 1,
    summary: {
      totalMessages: messages.length,
      queuedCount: 0,
      receivedCount: 0,
      pendingCount: 0,
      submittingCount: 0,
      rejectedCount: 0,
      unknownCount: 0,
    },
  };
}

async function flushAsync() {
  for (let i = 0; i < 8; i += 1) {
    await Promise.resolve();
  }
  await nextTick();
  for (let i = 0; i < 8; i += 1) {
    await Promise.resolve();
  }
  await nextTick();
}

async function setupHarness(initialUrl: string) {
  const pinia = createPinia();
  setActivePinia(pinia);

  const roomsStore = useRoomsStore(pinia);
  roomsStore.rooms = [makeRoom()];
  vi.spyOn(roomsStore, "load").mockResolvedValue(undefined);

  const channelsStore = useChannelsStore(pinia);
  const ch1 = makeChannel("ch-1");
  const ch2 = makeChannel("ch-2");
  channelsStore.byRoom["room-1"] = [ch1, ch2];
  channelsStore.loadedRooms["conflua:room:room-1:channels"] = true;
  vi.spyOn(channelsStore, "load").mockResolvedValue([ch1, ch2]);
  vi.spyOn(channelsStore, "refreshArchived").mockResolvedValue(undefined);

  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: "/", name: "room", component: { render: () => h("div") } },
      { path: "/room/:roomId", name: "room-entry", component: { render: () => h("div") } },
      { path: "/channel/:channelId", name: "channel", component: { render: () => h("div") } },
    ],
  });
  await router.push(initialUrl);
  await router.isReady();

  const currentRoomId = ref<string>();
  const currentChannelId = ref<string>();
  const active = ref(true);
  const mobile = ref(false);
  const sending = ref(false);
  const drafts = ref({});
  const replyTo = ref<RoomMessage>();
  const scrollToMessage = vi.fn();
  const scrollToEnd = vi.fn();
  const timeline = ref<InstanceType<typeof MessageTimeline> | undefined>({
    scrollToMessage,
    scrollToEnd,
    capturePosition: () => undefined,
    restorePosition: () => undefined,
    rememberScroll: () => undefined,
    restoreScroll: () => undefined,
    isAtEnd: () => true,
  } as unknown as InstanceType<typeof MessageTimeline>);

  const snapshot = computed(() =>
    currentRoomId.value && currentChannelId.value
      ? roomsStore.snapshots[roomsStore.snapshotKey(currentRoomId.value, currentChannelId.value)]
      : undefined,
  );
  const visibleMessages = computed(() => snapshot.value?.messages ?? []);
  const requestScope = computed(() =>
    currentRoomId.value && currentChannelId.value
      ? `${currentRoomId.value}:${currentChannelId.value}`
      : undefined,
  );
  const roomPanel = useRoomPanel(() => visibleMessages.value);
  const selectMessage = vi.fn((messageId: string) => {
    const found = visibleMessages.value.find((m) => m.id === messageId);
    if (found) {
      roomPanel.selectMessage(found);
    }
  });

  const messageQueue = {
    reset: vi.fn(),
    cancel: vi.fn(),
    followEvents: () => ({
      resume: () => undefined,
      reset: vi.fn(),
      accept: vi.fn(),
    }),
  } as unknown as ReturnType<typeof useMessageQueue>;

  let dataSync!: ReturnType<typeof useRoomDataSync>;
  const Harness = defineComponent({
    setup() {
      dataSync = useRoomDataSync({
        getProps: () => ({
          roomId:
            typeof router.currentRoute.value.params.roomId === "string"
              ? router.currentRoute.value.params.roomId
              : undefined,
          channelId:
            typeof router.currentRoute.value.params.channelId === "string"
              ? router.currentRoute.value.params.channelId
              : undefined,
        }),
        active,
        mobile,
        currentRoomId,
        currentChannelId,
        snapshot,
        isArchivedChannel: computed(() => false),
        activeMembers: computed(() => []),
        visibleMessages,
        requestScope,
        drafts,
        replyTo,
        sending,
        isClearing: () => false,
        filters: () => ({}),
        resetSearch: vi.fn(),
        cancelReply: vi.fn(),
        openDraft: vi.fn(),
        withoutMainTabPersist: (fn) => fn(),
        loadMainTab: () => undefined,
        roomPanel,
        messageQueue,
        queueCursor: messageQueue.followEvents(),
        timeline,
        markTasksStale: vi.fn(),
        selectMessage,
        onBeforeOpenRoom: vi.fn(),
        onBeforeOpenChannel: vi.fn(),
        onPauseReads: vi.fn(),
        onActivatedResume: vi.fn(),
        onResetRouteEmpty: vi.fn(),
      });
      return () => null;
    },
  });

  const container: MockNode = { tag: "root", parent: null, children: [] };
  const app = testRenderer.createApp({ render: () => h(Harness) });
  app.provide(ssrContextKey, { modules: new Set() });
  app.use(pinia);
  app.use(router);
  app.use(createAppI18n("zh-CN"));
  app.mount(container);

  return {
    app,
    router,
    dataSync,
    roomPanel,
    toasts: useToastsStore(pinia),
    selectMessage,
    scrollToMessage,
    scrollToEnd,
    currentRoomId,
    currentChannelId,
  };
}

describe("message deep-link integration in useRoomDataSync", () => {
  beforeEach(() => {
    fetchRoomMock.mockReset();
    fetchRoomMessageMock.mockReset();
    fetchRoomMessagesMock.mockReset();
    fetchChannelMock.mockReset();
    fetchChannelMock.mockResolvedValue(makeChannel("ch-1", "room-1"));
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("loads aroundSeq on initial ?seq= deep link, strips seq while preserving device query, focuses message, and clears transient pulse", async () => {
    vi.useFakeTimers();
    const targetMsg = makeMessage(42);
    fetchRoomMock.mockResolvedValueOnce(
      makeSnapshot([makeMessage(41), targetMsg, makeMessage(43)]),
    );

    const h = await setupHarness("/channel/ch-1?seq=42&device=pc-home-01");
    const replaceSpy = vi.spyOn(h.router, "replace");
    await h.dataSync.initialize();
    await flushAsync();
    await Promise.all(replaceSpy.mock.results.map((entry) => entry.value));

    expect(fetchRoomMock).toHaveBeenCalledWith(
      "room-1",
      expect.objectContaining({ aroundSeq: 42 }),
      expect.anything(),
      "ch-1",
    );
    expect(replaceSpy).toHaveBeenCalled();
    expect(h.router.currentRoute.value.query).toEqual({ device: "pc-home-01" });
    expect(h.roomPanel.mainTab.value).toBe("chat");
    expect(h.selectMessage).toHaveBeenCalledWith("msg-42");
    expect(h.dataSync.jumpTargetMessageId.value).toBe("msg-42");
    expect(h.scrollToMessage).toHaveBeenCalledWith("msg-42");

    // Transient pulse clears automatically after 2.2s
    vi.advanceTimersByTime(2200);
    expect(h.dataSync.jumpTargetMessageId.value).toBeUndefined();

    h.app.unmount();
  });

  it("shows messageNotFound toast and falls back to loadLatest when requested seq is absent", async () => {
    fetchRoomMock
      .mockResolvedValueOnce(makeSnapshot([makeMessage(10), makeMessage(11)]))
      .mockResolvedValueOnce(makeSnapshot([makeMessage(20), makeMessage(21)]));

    const h = await setupHarness("/channel/ch-1?seq=999");
    await h.dataSync.initialize();
    await flushAsync();

    expect(h.toasts.items.some((item) => item.message.key === "timeline.messageNotFound")).toBe(
      true,
    );
    expect(
      h.toasts.items.find((item) => item.message.key === "timeline.messageNotFound")?.message,
    ).toEqual({
      key: "timeline.messageNotFound",
      params: { seq: 999 },
    });
    expect(fetchRoomMock).toHaveBeenCalledTimes(2);
    expect(fetchRoomMock.mock.calls[1][1].aroundSeq).toBeUndefined();
    expect(h.scrollToEnd).toHaveBeenCalled();

    h.app.unmount();
  });

  it("handles in-channel ?seq= navigation for both cached and remote messages and cleans timer on unmount", async () => {
    vi.useFakeTimers();
    fetchRoomMock
      .mockResolvedValueOnce(makeSnapshot([makeMessage(1), makeMessage(2), makeMessage(3)]))
      .mockResolvedValueOnce(makeSnapshot([makeMessage(15), makeMessage(16)]));

    const h = await setupHarness("/channel/ch-1");
    const replaceSpy = vi.spyOn(h.router, "replace");
    await h.dataSync.initialize();
    await flushAsync();

    // Switch to tasks tab, then navigate within same channel to cached ?seq=2
    h.roomPanel.mainTab.value = "tasks";
    await h.router.push("/channel/ch-1?seq=2&device=pc-1");
    await flushAsync();
    await Promise.all(replaceSpy.mock.results.map((entry) => entry.value));

    expect(fetchRoomMock).toHaveBeenCalledTimes(1);
    expect(h.router.currentRoute.value.query).toEqual({ device: "pc-1" });
    expect(h.roomPanel.mainTab.value).toBe("chat");
    expect(h.dataSync.jumpTargetMessageId.value).toBe("msg-2");
    expect(h.scrollToMessage).toHaveBeenCalledWith("msg-2");

    // Navigate within same channel to uncached ?seq=15
    await h.router.push("/channel/ch-1?seq=15");
    await flushAsync();
    await Promise.all(replaceSpy.mock.results.map((entry) => entry.value));

    expect(fetchRoomMock).toHaveBeenCalledTimes(2);
    expect(fetchRoomMock.mock.calls[1][1]).toEqual(expect.objectContaining({ aroundSeq: 15 }));
    expect(h.router.currentRoute.value.query).toEqual({});
    expect(h.dataSync.jumpTargetMessageId.value).toBe("msg-15");
    expect(h.scrollToMessage).toHaveBeenCalledWith("msg-15");

    // Unmount clears jumpTargetMessageId immediately
    h.app.unmount();
    expect(h.dataSync.jumpTargetMessageId.value).toBeUndefined();
  });
});
