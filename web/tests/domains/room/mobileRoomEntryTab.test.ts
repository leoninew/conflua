import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { computed, createRenderer, defineComponent, h, nextTick, ref, ssrContextKey } from "vue";
import { createMemoryHistory, createRouter } from "vue-router";

import type MessageTimeline from "@/domains/room/MessageTimeline.vue";
import type RoomComposer from "@/domains/room/RoomComposer.vue";
import type RoomDialogsHost from "@/domains/room/RoomDialogsHost.vue";
import type { useComposerFocus } from "@/domains/room/useComposerFocus";
import type { useMessageQueue } from "@/domains/room/useMessageQueue";
import { useRoomDataSync } from "@/domains/room/useRoomDataSync";
import { useRoomInteractions } from "@/domains/room/useRoomInteractions";
import {
  createRoomMainTabStorage,
  defaultMainTabForViewport,
  useRoomPanel,
} from "@/domains/room/useRoomPanel";
import type { useRoomResourceMutations } from "@/domains/room/useRoomResourceMutations";
import type { useRoomSearch } from "@/domains/room/useRoomSearch";
import { createAppI18n } from "@/i18n";
import { roomCacheKey } from "@/services/cacheKeys";
import type * as channelApi from "@/services/channelApi";
import type { Channel } from "@/services/channelApi";
import type * as roomApi from "@/services/roomApi";
import type { Room, RoomMessage, RoomSnapshot } from "@/services/roomApi";
import { useChannelsStore } from "@/stores/channels";
import { useRoomsStore } from "@/stores/rooms";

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
    name: "Conflua",
    workspacePath: "D:/work/conflua",
    rawWorkspacePath: "D:\\work\\conflua",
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
    workingPath: "D:/work/conflua",
    status: "active",
    workspaceKind: "existing",
    createdAt: "2026-12-17T00:00:00Z",
    ...overrides,
  };
}

function makeSnapshot(roomId = "room-1", status: "active" | "archived" = "active"): RoomSnapshot {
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
    status,
    archivedAt: status === "archived" ? "2026-12-17T00:00:00Z" : null,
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
  for (let i = 0; i < 6; i += 1) {
    await Promise.resolve();
  }
  await nextTick();
}

async function setupHarness(options: { initialUrl: string; mobile: boolean }) {
  const pinia = createPinia();
  setActivePinia(pinia);

  const roomsStore = useRoomsStore(pinia);
  roomsStore.rooms = [makeRoom("room-1"), makeRoom("room-2")];
  vi.spyOn(roomsStore, "load").mockResolvedValue(undefined);

  const channelsStore = useChannelsStore(pinia);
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
  const mobile = ref(options.mobile);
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
  let suspendMainTabPersist = false;
  function withoutMainTabPersist(fn: () => void): void {
    const previous = suspendMainTabPersist;
    suspendMainTabPersist = true;
    try {
      fn();
    } finally {
      suspendMainTabPersist = previous;
    }
  }

  const roomPanel = useRoomPanel(
    () => visibleMessages.value,
    () => currentChannelId.value,
    defaultMainTabForViewport(mobile.value),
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
  let interactions!: ReturnType<typeof useRoomInteractions>;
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
        withoutMainTabPersist,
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
      interactions = useRoomInteractions({
        routeChannelId: () =>
          typeof router.currentRoute.value.params.channelId === "string"
            ? router.currentRoute.value.params.channelId
            : undefined,
        active,
        mobile,
        currentRoomId,
        currentChannelId,
        snapshot,
        isArchivedChannel,
        composerScope: computed(() => requestScope.value ?? ""),
        requestScope,
        activeAgents: computed(() => []),
        activeMembers: computed(() => []),
        visibleMessages,
        queueMessages: ref([]),
        drafts,
        sending,
        replyTo,
        composer: ref<InstanceType<typeof RoomComposer> | undefined>(),
        dialogsHost: ref<InstanceType<typeof RoomDialogsHost> | undefined>(),
        timeline,
        composerFocus: {
          clear: vi.fn(),
          focusInChat: vi.fn(),
        } as unknown as ReturnType<typeof useComposerFocus>,
        roomPanel,
        search: {
          keyword: ref(""),
          searchOpen: ref(false),
          closeResults: vi.fn(),
          resetSearch: vi.fn(),
        } as unknown as ReturnType<typeof useRoomSearch>,
        dataSync,
        mutations: {
          clearing: ref(false),
        } as unknown as ReturnType<typeof useRoomResourceMutations>,
        publication: {
          send: vi.fn(),
        },
        withoutMainTabPersist,
        isMainTabPersistSuspended: () => suspendMainTabPersist,
        saveMainTab: (roomId, tab) => mainTabStorage.save(roomId, tab),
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
    channelsStore,
    dataSync,
    interactions,
    roomPanel,
    currentRoomId,
    currentChannelId,
  };
}

describe("mobile project entry tab on channel cache miss", () => {
  let local: Storage;

  beforeEach(() => {
    local = createMemoryStorage();
    vi.stubGlobal("window", {
      localStorage: local,
      sessionStorage: createMemoryStorage(),
    });
    fetchRoomMock.mockReset();
    fetchChannelsMock.mockReset();
    fetchArchivedChannelsMock.mockReset();
    fetchChannelMock.mockReset();
    fetchArchivedChannelsMock.mockResolvedValue({ channels: [], total: 0 });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("opens the channels tab on mobile when cached channel was deleted or archived, without silently caching default", async () => {
    const defaultChannel = makeChannel({ id: "ch-default", isDefault: true });
    const activeWork = makeChannel({ id: "ch-work", name: "Work", isDefault: false });
    fetchChannelsMock.mockResolvedValue([defaultChannel, activeWork]);
    fetchRoomMock.mockResolvedValue(makeSnapshot("room-1"));

    // Simulate stale cache pointing to a channel deleted or archived elsewhere while main-tab was "chat".
    local.setItem(roomCacheKey("room-1", "selected-channel"), JSON.stringify("ch-gone"));
    local.setItem(roomCacheKey("room-1", "main-tab"), JSON.stringify("chat"));

    const h = await setupHarness({ initialUrl: "/room/room-1", mobile: true });
    await h.dataSync.initialize();
    await flushAsync();

    expect(h.roomPanel.mainTab.value).toBe("channels");
    expect(local.getItem(roomCacheKey("room-1", "selected-channel"))).toBeNull();
    expect(local.getItem(roomCacheKey("room-1", "main-tab"))).toBeNull();

    // Selecting the default channel explicitly from mobile channels tab persists it and enters chat.
    await h.interactions.selectChannelFromMobile(defaultChannel.id);
    await flushAsync();
    expect(h.roomPanel.mainTab.value).toBe("chat");
    expect(local.getItem(roomCacheKey("room-1", "selected-channel"))).toBe(
      JSON.stringify(defaultChannel.id),
    );
    expect(local.getItem(roomCacheKey("room-1", "main-tab"))).toBe(JSON.stringify("chat"));

    // Re-opening the project now hits the valid cache and restores the chat tab.
    await h.dataSync.openRoom("room-1");
    await flushAsync();
    expect(h.currentChannelId.value).toBe(defaultChannel.id);
    expect(h.roomPanel.mainTab.value).toBe("chat");

    h.app.unmount();
  });

  it("keeps mobile project re-entry on channels tab after viewing an archived channel from a cache miss", async () => {
    const defaultChannel = makeChannel({ id: "ch-default", isDefault: true });
    const archivedChannel = makeChannel({
      id: "ch-archived",
      name: "Old",
      isDefault: false,
      status: "archived",
      archivedAt: "2026-12-16T00:00:00Z",
    });
    fetchChannelsMock.mockResolvedValue([defaultChannel]);
    fetchArchivedChannelsMock.mockResolvedValue({ channels: [archivedChannel], total: 1 });
    fetchRoomMock.mockImplementation(
      (_roomId: string, _query: unknown, _signal: unknown, chId: string) =>
        Promise.resolve(
          makeSnapshot("room-1", chId === archivedChannel.id ? "archived" : "active"),
        ),
    );

    const h = await setupHarness({ initialUrl: "/room/room-1", mobile: true });
    await h.dataSync.initialize();
    await flushAsync();
    expect(h.roomPanel.mainTab.value).toBe("channels");

    await h.channelsStore.loadArchived("room-1");
    await h.interactions.selectChannelFromMobile(archivedChannel.id);
    await flushAsync();
    expect(h.roomPanel.mainTab.value).toBe("chat");
    expect(local.getItem(roomCacheKey("room-1", "selected-channel"))).toBeNull();
    expect(local.getItem(roomCacheKey("room-1", "main-tab"))).toBeNull();

    // Re-opening the project must return to the channels tab instead of jumping into default chat.
    await h.dataSync.openRoom("room-1");
    await flushAsync();
    expect(h.roomPanel.mainTab.value).toBe("channels");

    h.app.unmount();
  });

  it("keeps desktop project entry on the chat tab even when channel cache misses", async () => {
    const defaultChannel = makeChannel({ id: "ch-default", isDefault: true });
    fetchChannelsMock.mockResolvedValue([defaultChannel]);
    fetchRoomMock.mockResolvedValue(makeSnapshot("room-1"));
    local.setItem(roomCacheKey("room-1", "selected-channel"), JSON.stringify("ch-gone"));
    local.setItem(roomCacheKey("room-1", "main-tab"), JSON.stringify("tasks"));

    const h = await setupHarness({ initialUrl: "/room/room-1", mobile: false });
    await h.dataSync.initialize();
    await flushAsync();

    expect(h.currentChannelId.value).toBe(defaultChannel.id);
    expect(h.roomPanel.mainTab.value).toBe("chat");
    expect(local.getItem(roomCacheKey("room-1", "selected-channel"))).toBe(
      JSON.stringify(defaultChannel.id),
    );
    expect(local.getItem(roomCacheKey("room-1", "main-tab"))).toBeNull();

    h.app.unmount();
  });

  it("isolates the mobile files tab per room when switching between projects", async () => {
    const ch1 = makeChannel({ id: "ch-1", isDefault: true });
    const ch2 = makeChannel({ id: "ch-2", isDefault: true });
    fetchChannelsMock.mockImplementation((roomId: string) =>
      Promise.resolve(roomId === "room-1" ? [ch1] : [ch2]),
    );
    fetchRoomMock.mockImplementation((roomId: string) => Promise.resolve(makeSnapshot(roomId)));

    local.setItem(roomCacheKey("room-1", "selected-channel"), JSON.stringify(ch1.id));
    local.setItem(roomCacheKey("room-1", "main-tab"), JSON.stringify("chat"));
    local.setItem(roomCacheKey("room-2", "selected-channel"), JSON.stringify(ch2.id));
    local.setItem(roomCacheKey("room-2", "main-tab"), JSON.stringify("chat"));

    const h = await setupHarness({ initialUrl: "/room/room-1", mobile: true });
    await h.dataSync.initialize();
    await flushAsync();
    expect(h.roomPanel.mainTab.value).toBe("chat");

    // Switch room-1 to files tab -> persisted only for room-1
    h.roomPanel.mainTab.value = "files";
    await flushAsync();
    expect(local.getItem(roomCacheKey("room-1", "main-tab"))).toBe(JSON.stringify("files"));
    expect(local.getItem(roomCacheKey("room-2", "main-tab"))).toBe(JSON.stringify("chat"));

    // Switch to room-2 -> restores room-2's chat tab (not files)
    await h.dataSync.openRoom("room-2");
    await flushAsync();
    expect(h.currentRoomId.value).toBe("room-2");
    expect(h.roomPanel.mainTab.value).toBe("chat");
    expect(local.getItem(roomCacheKey("room-2", "main-tab"))).toBe(JSON.stringify("chat"));

    // Switch back to room-1 -> restores room-1's files tab
    await h.dataSync.openRoom("room-1");
    await flushAsync();
    expect(h.currentRoomId.value).toBe("room-1");
    expect(h.roomPanel.mainTab.value).toBe("files");

    h.app.unmount();
  });
});
