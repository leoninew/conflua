import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { computed, createRenderer, defineComponent, h, nextTick, ref, ssrContextKey } from "vue";
import { createMemoryHistory, createRouter } from "vue-router";

import type MessageTimeline from "@/domains/room/MessageTimeline.vue";
import type { useMessageQueue } from "@/domains/room/useMessageQueue";
import { useRoomDataSync } from "@/domains/room/useRoomDataSync";
import {
  createRoomMainTabStorage,
  defaultMainTabForViewport,
  useRoomPanel,
} from "@/domains/room/useRoomPanel";
import { createAppI18n } from "@/i18n";
import { ApiClientError } from "@/services/api";
import { appCacheKey } from "@/services/cacheKeys";
import type * as channelApi from "@/services/channelApi";
import type { Channel } from "@/services/channelApi";
import type * as roomApi from "@/services/roomApi";
import type { Room, RoomMessage, RoomSnapshot } from "@/services/roomApi";
import { useChannelsStore } from "@/stores/channels";
import { useRoomsStore } from "@/stores/rooms";
import { useToastsStore } from "@/stores/toasts";

const fetchRoomMock = vi.fn();
const fetchChannelsMock = vi.fn();
const fetchArchivedChannelsMock = vi.fn();
const fetchChannelMock = vi.fn();

vi.mock("@/services/roomApi", async (importOriginal) => ({
  ...(await importOriginal<typeof roomApi>()),
  fetchRoom: (...args: unknown[]) => fetchRoomMock(...args),
  fetchRoomMessage: vi.fn(),
  fetchRoomMessages: vi.fn(),
  fetchRoomMetadata: vi.fn(),
  fetchRoomSessions: vi.fn(),
}));

vi.mock("@/services/channelApi", async (importOriginal) => ({
  ...(await importOriginal<typeof channelApi>()),
  fetchChannels: (...args: unknown[]) => fetchChannelsMock(...args),
  fetchArchivedChannels: (...args: unknown[]) => fetchArchivedChannelsMock(...args),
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

function createMemoryStorage(): Storage {
  const map = new Map<string, string>();
  return {
    get length() {
      return map.size;
    },
    clear: () => map.clear(),
    getItem: (key: string) => map.get(key) ?? null,
    key: (index: number) => Array.from(map.keys())[index] ?? null,
    removeItem: (key: string) => void map.delete(key),
    setItem: (key: string, value: string) => void map.set(key, value),
  };
}

function makeRoom(id = "room-1"): Room {
  return {
    id,
    name: `Project ${id}`,
    workspacePath: `D:/work/${id}`,
    rawWorkspacePath: `D:\\work\\${id}`,
    description: "",
  };
}

function makeChannel(overrides: Partial<Channel> = {}): Channel {
  return {
    id: "ch-default",
    roomId: "room-1",
    name: "默认",
    description: "",
    isDefault: true,
    workingPath: "D:/work/room-1",
    status: "active",
    workspaceKind: "existing",
    createdAt: "2026-12-18T00:00:00Z",
    ...overrides,
  };
}

function makeSnapshot(roomId = "room-1"): RoomSnapshot {
  return {
    room: makeRoom(roomId),
    members: [],
    groups: [],
    sessions: [],
    messages: [],
    hasMore: false,
    nextBeforeSeq: null,
    hasNewer: false,
    eventId: 1,
    status: "active",
    archivedAt: null,
    summary: {
      totalMessages: 0,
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
  await new Promise((resolve) => setTimeout(resolve, 0));
  await nextTick();
}

async function setupHarness(options: { initialUrl: string; rooms: Room[] }) {
  const pinia = createPinia();
  setActivePinia(pinia);

  const roomsStore = useRoomsStore(pinia);
  vi.spyOn(roomsStore, "load").mockImplementation(async () => {
    roomsStore.rooms = [...options.rooms];
  });

  const channelsStore = useChannelsStore(pinia);
  const toasts = useToastsStore(pinia);
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: "/", name: "room", component: { render: () => h("div") } },
      { path: "/room/:roomId", name: "room-entry", component: { render: () => h("div") } },
      { path: "/channel/:channelId", name: "channel", component: { render: () => h("div") } },
    ],
  });
  await router.push(options.initialUrl);
  await router.isReady();

  const active = ref(true);
  const mobile = ref(false);
  const currentRoomId = ref<string>();
  const currentChannelId = ref<string>();
  const sending = ref(false);
  const drafts = ref({});
  const replyTo = ref<RoomMessage>();
  const timeline = ref<InstanceType<typeof MessageTimeline> | undefined>({
    scrollToMessage: vi.fn(),
    scrollToEnd: vi.fn(),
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
  const currentChannel = computed(() =>
    currentRoomId.value && currentChannelId.value
      ? channelsStore.channel(currentRoomId.value, currentChannelId.value)
      : undefined,
  );
  const isArchivedChannel = computed(
    () => currentChannel.value?.status === "archived" || snapshot.value?.status === "archived",
  );
  const visibleMessages = computed(() => snapshot.value?.messages ?? []);
  const requestScope = computed(() =>
    currentRoomId.value && currentChannelId.value
      ? `${currentRoomId.value}:${currentChannelId.value}`
      : undefined,
  );

  const mainTabStorage = createRoomMainTabStorage();
  const roomPanel = useRoomPanel(
    () => visibleMessages.value,
    () => currentChannelId.value,
    defaultMainTabForViewport(false),
  );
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
        isArchivedChannel,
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
        loadMainTab: (roomId) => mainTabStorage.load(roomId),
        removeMainTab: (roomId) => mainTabStorage.remove(roomId),
        roomPanel,
        messageQueue,
        queueCursor: messageQueue.followEvents(),
        timeline,
        markTasksStale: vi.fn(),
        selectMessage: vi.fn(),
        onBeforeOpenRoom: vi.fn(),
        onBeforeOpenChannel: vi.fn(),
        onPauseReads: vi.fn(),
        onActivatedResume: vi.fn(),
        onResetRouteEmpty: vi.fn(),
      });
      return () => h("div");
    },
  });

  const app = testRenderer.createApp(Harness);
  app.use(pinia);
  app.use(router);
  app.use(createAppI18n("zh-CN"));
  app.provide(ssrContextKey, {});
  app.mount({ tag: "root", parent: null, children: [] });

  return {
    app,
    router,
    roomsStore,
    channelsStore,
    toasts,
    dataSync,
    currentRoomId,
    currentChannelId,
  };
}

describe("useRoomDataSync missing channel and room fallback", () => {
  let localStorageMock: Storage;
  let sessionStorageMock: Storage;

  beforeEach(() => {
    localStorageMock = createMemoryStorage();
    sessionStorageMock = createMemoryStorage();
    vi.stubGlobal("window", {
      localStorage: localStorageMock,
      sessionStorage: sessionStorageMock,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    });
    fetchRoomMock.mockReset();
    fetchChannelsMock.mockReset();
    fetchArchivedChannelsMock.mockReset();
    fetchChannelMock.mockReset();
    fetchArchivedChannelsMock.mockResolvedValue({ channels: [], total: 0 });
  });

  afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  it("falls back to the current device's default project when a channel URL returns channel_not_found", async () => {
    fetchChannelMock.mockRejectedValueOnce(
      new ApiClientError("频道不存在", "http_error", {
        code: "channel_not_found",
        status: 404,
        requestId: "req_stale_ch",
      }),
    );
    fetchChannelsMock.mockResolvedValueOnce([makeChannel({ id: "ch-local", roomId: "room-1" })]);
    fetchRoomMock.mockResolvedValueOnce(makeSnapshot("room-1"));

    const h = await setupHarness({
      initialUrl: "/channel/ch-from-other-device?seq=12&device=pc-home-01",
      rooms: [makeRoom("room-1")],
    });

    await h.dataSync.initialize();
    await flushAsync();

    expect(h.currentRoomId.value).toBe("room-1");
    expect(h.currentChannelId.value).toBe("ch-local");
    expect(h.router.currentRoute.value.name).toBe("channel");
    expect(h.router.currentRoute.value.params.channelId).toBe("ch-local");
    expect(h.router.currentRoute.value.query).toEqual({ device: "pc-home-01" });
    expect(h.dataSync.loadError.value).toBeNull();
    expect(h.toasts.items).toHaveLength(0);
    h.app.unmount();
  });

  it("falls back to the empty workspace route when channel_not_found occurs on a device with no rooms", async () => {
    fetchChannelMock.mockRejectedValueOnce(
      new ApiClientError("频道不存在", "http_error", {
        code: "channel_not_found",
        status: 404,
      }),
    );

    const h = await setupHarness({
      initialUrl: "/channel/ch-from-other-device",
      rooms: [],
    });

    await h.dataSync.initialize();
    await flushAsync();

    expect(h.router.currentRoute.value.name).toBe("room");
    expect(h.dataSync.loadError.value).toBeNull();
    expect(h.dataSync.loading.value).toBe(false);
    expect(h.toasts.items).toHaveLength(0);
    h.app.unmount();
  });

  it("falls back to the entry room when /room/:roomId returns room_not_found without remembering the stale room", async () => {
    fetchChannelsMock
      .mockRejectedValueOnce(
        new ApiClientError("聊天室不存在", "http_error", {
          code: "room_not_found",
          status: 404,
        }),
      )
      .mockResolvedValueOnce([makeChannel({ id: "ch-local", roomId: "room-1" })]);
    fetchRoomMock.mockResolvedValueOnce(makeSnapshot("room-1"));

    const h = await setupHarness({
      initialUrl: "/room/room-from-other-device",
      rooms: [makeRoom("room-1")],
    });

    await h.dataSync.initialize();
    await flushAsync();

    expect(h.currentRoomId.value).toBe("room-1");
    expect(h.currentChannelId.value).toBe("ch-local");
    expect(h.router.currentRoute.value.params.channelId).toBe("ch-local");
    expect(localStorageMock.getItem(appCacheKey("selected-room"))).toBe(JSON.stringify("room-1"));
    expect(h.dataSync.loadError.value).toBeNull();
    expect(h.toasts.items).toHaveLength(0);
    h.app.unmount();
  });

  it("preserves the channel URL and retryable loadError on non-404 network failures", async () => {
    fetchChannelMock.mockRejectedValueOnce(
      new ApiClientError("Network request failed.", "network_error"),
    );

    const h = await setupHarness({
      initialUrl: "/channel/ch-active",
      rooms: [makeRoom("room-1")],
    });

    await h.dataSync.initialize();
    await flushAsync();

    expect(h.router.currentRoute.value.name).toBe("channel");
    expect(h.router.currentRoute.value.params.channelId).toBe("ch-active");
    expect(h.dataSync.loadError.value).toEqual({ key: "errors.channelLoad", requestId: undefined });
    expect(h.toasts.items.at(-1)?.tone).toBe("error");
    h.app.unmount();
  });

  it("recovers to the room's default channel when loadRoom encounters channel_not_found", async () => {
    const staleChannel = makeChannel({ id: "ch-deleted", roomId: "room-1", isDefault: false });
    const defaultChannel = makeChannel({ id: "ch-default", roomId: "room-1", isDefault: true });
    fetchChannelMock.mockResolvedValueOnce(staleChannel);
    fetchChannelsMock
      .mockResolvedValueOnce([defaultChannel, staleChannel])
      .mockResolvedValueOnce([defaultChannel])
      .mockResolvedValueOnce([defaultChannel]);
    fetchRoomMock
      .mockRejectedValueOnce(
        new ApiClientError("频道不存在", "http_error", {
          code: "channel_not_found",
          status: 404,
        }),
      )
      .mockResolvedValueOnce(makeSnapshot("room-1"));

    const h = await setupHarness({
      initialUrl: "/channel/ch-deleted",
      rooms: [makeRoom("room-1")],
    });

    await h.dataSync.initialize();
    await flushAsync();

    expect(h.currentRoomId.value).toBe("room-1");
    expect(h.currentChannelId.value).toBe("ch-default");
    expect(h.router.currentRoute.value.params.channelId).toBe("ch-default");
    expect(h.dataSync.loadError.value).toBeNull();
    expect(h.toasts.items).toHaveLength(0);
    h.app.unmount();
  });
});
