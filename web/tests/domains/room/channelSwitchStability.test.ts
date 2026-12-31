import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  computed,
  createRenderer,
  createSSRApp,
  h,
  nextTick,
  ref,
  ssrContextKey,
  watch,
  type SetupContext,
} from "vue";
import { createMemoryHistory, createRouter } from "vue-router";
import { renderToString } from "vue/server-renderer";

import type MessageTimeline from "@/domains/room/MessageTimeline.vue";
import type RoomComposer from "@/domains/room/RoomComposer.vue";
import type RoomDialogsHost from "@/domains/room/RoomDialogsHost.vue";
import {
  setDesktopSidebarMounted,
  useDesktopSidebarMounted,
} from "@/domains/room/desktopSidebarState";
import type { useComposerFocus } from "@/domains/room/useComposerFocus";
import { useDelayedSkeleton } from "@/domains/room/useDelayedSkeleton";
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
import { ApiClientError } from "@/services/api";
import { roomCacheKey } from "@/services/cacheKeys";
import type * as channelApi from "@/services/channelApi";
import type { Channel } from "@/services/channelApi";
import type * as roomApi from "@/services/roomApi";
import type { Room, RoomMessage, RoomSnapshot } from "@/services/roomApi";
import { useChannelsStore } from "@/stores/channels";
import { usePanelPreferencesStore } from "@/stores/panelPreferences";
import { useRoomsStore } from "@/stores/rooms";

const fetchRoomsMock = vi.hoisted(() => vi.fn());
const fetchRoomMock = vi.hoisted(() => vi.fn());
const fetchRoomEventsMock = vi.hoisted(() => vi.fn());
const fetchRoomMessageUpdatesMock = vi.hoisted(() => vi.fn());
const fetchChannelsMock = vi.hoisted(() => vi.fn());
const fetchArchivedChannelsMock = vi.hoisted(() => vi.fn());
const fetchChannelMock = vi.hoisted(() => vi.fn());

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    h("div", slots.default?.());
  return {
    ...actual,
    SplitterGroup: passthrough,
    SplitterPanel: {
      name: "SplitterPanel",
      props: {
        id: { type: String, default: undefined },
        defaultSize: { type: Number, default: 280 },
      },
      setup(props: { id?: string; defaultSize?: number }, { attrs, expose, slots }: SetupContext) {
        const isCollapsed = ref(props.defaultSize === 0);
        expose({
          isCollapsed,
          collapse: () => {
            isCollapsed.value = true;
          },
          resize: () => {
            isCollapsed.value = false;
          },
        });
        return () =>
          h(
            "div",
            { id: props.id, class: attrs.class },
            slots.default?.({ isCollapsed: isCollapsed.value }),
          );
      },
    },
    SplitterResizeHandle: () => h("div"),
    DialogRoot: () => null,
    DialogPortal: passthrough,
    DialogOverlay: () => null,
    DialogContent: passthrough,
    DialogTitle: passthrough,
    TabsRoot: passthrough,
    TabsContent: passthrough,
  };
});

vi.mock("@/services/roomApi", async (importOriginal) => ({
  ...(await importOriginal<typeof roomApi>()),
  fetchRooms: (...args: unknown[]) => fetchRoomsMock(...args),
  fetchRoom: (...args: unknown[]) => fetchRoomMock(...args),
  fetchRoomEvents: (...args: unknown[]) => fetchRoomEventsMock(...args),
  fetchRoomMessageUpdates: (...args: unknown[]) => fetchRoomMessageUpdatesMock(...args),
  fetchRoomMessage: vi.fn(),
  fetchRoomMessages: vi.fn().mockResolvedValue({
    messages: [],
    hasMore: false,
    nextBeforeSeq: null,
    hasNewer: false,
  }),
  fetchRoomMetadata: vi.fn(),
  fetchRoomSessions: vi.fn().mockResolvedValue([]),
  fetchRoomSkills: vi.fn().mockResolvedValue({ skills: [], errors: [] }),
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

vi.mock("@/services/appInfoApi", async (importOriginal) => ({
  ...(await importOriginal<Record<string, unknown>>()),
  fetchAppInfo: vi.fn().mockResolvedValue({ sessionNameMaxLength: 24 }),
}));

vi.mock("@/services/workspaceFilesApi", async (importOriginal) => ({
  ...(await importOriginal<Record<string, unknown>>()),
  fetchWorkspaceRoots: vi.fn().mockResolvedValue({ roomId: "room-1", roots: [] }),
  fetchWorkspaceGitChanges: vi
    .fn()
    .mockResolvedValue({ roomId: "room-1", totalCount: 0, roots: [] }),
}));

vi.mock("@/domains/remote/DesktopPeerSwitcher.vue", () => ({
  default: { name: "DesktopPeerSwitcher", setup: () => () => null },
}));

vi.mock("@/domains/remote/RemoteInstanceButton.vue", () => ({
  default: { name: "RemoteInstanceButton", setup: () => () => null },
}));

vi.mock("@/domains/remote/desktopPeerSwitcher", () => ({
  useDesktopPeerSwitcher: () => ({ available: ref(false) }),
  useOptionalDesktopPeerSwitcher: () => undefined,
}));

vi.mock("@/components/AppTooltip.vue", () => ({
  default: {
    name: "AppTooltip",
    setup:
      (_props: Record<string, unknown>, { slots }: SetupContext) =>
      () =>
        h("span", slots.default?.()),
  },
}));

vi.mock("@/domains/channel/ChannelBar.vue", () => ({
  default: {
    name: "ChannelBar",
    props: {
      channelId: { type: String, default: undefined },
    },
    setup(props: { channelId?: string }) {
      return () =>
        h("div", { class: "stub-channel-bar", "data-channel-id": props.channelId ?? "" });
    },
  },
}));

vi.mock("@/domains/room/MemberPanel.vue", () => ({
  default: {
    name: "MemberPanel",
    props: {
      snapshot: { type: Object, default: undefined },
      busy: { type: Boolean, default: false },
    },
    setup(props: { snapshot?: unknown; busy?: boolean }) {
      return () =>
        h("div", {
          class: "stub-member-panel",
          "data-has-snapshot": String(Boolean(props.snapshot)),
          "data-busy": String(Boolean(props.busy)),
        });
    },
  },
}));

vi.mock("@/domains/room/MessageTimeline.vue", () => ({
  default: {
    name: "MessageTimeline",
    props: {
      loading: { type: Boolean, default: false },
      skeletonVisible: { type: Boolean, default: false },
      refreshing: { type: Boolean, default: false },
      unavailable: { type: Boolean, default: false },
      messages: { type: Array, default: () => [] },
    },
    setup(
      props: {
        loading?: boolean;
        refreshing?: boolean;
        unavailable?: boolean;
        messages?: unknown[];
      },
      { expose }: SetupContext,
    ) {
      expose({
        scrollToEnd: vi.fn(),
        isAtEnd: () => true,
        scrollToMessage: vi.fn(),
        rememberScroll: vi.fn(),
        restoreScroll: vi.fn(),
        capturePosition: () => undefined,
        restorePosition: vi.fn(),
      });
      return () =>
        h("div", {
          class: "stub-timeline",
          "data-loading": String(Boolean(props.loading)),
          "data-refreshing": String(Boolean(props.refreshing)),
          "data-unavailable": String(Boolean(props.unavailable)),
          "data-count": String(props.messages?.length ?? 0),
        });
    },
  },
}));

vi.mock("@/domains/room/RoomComposer.vue", () => ({
  default: {
    name: "RoomComposer",
    props: {
      roomId: { type: String, default: "" },
      channelId: { type: String, default: "" },
      ready: { type: Boolean, default: true },
    },
    setup(
      props: { roomId?: string; channelId?: string; ready?: boolean },
      { expose }: SetupContext,
    ) {
      expose({
        reset: vi.fn(),
        quote: vi.fn(),
        selectMember: vi.fn(),
        selectOnlyMember: vi.fn(),
        selectSenderIfEmpty: vi.fn(),
        clearMemberSelection: vi.fn(),
        selectGroup: vi.fn(),
        applySharedDraft: vi.fn(() => true),
      });
      return () =>
        h("div", {
          class: "stub-composer",
          "data-room-id": props.roomId ?? "",
          "data-channel-id": props.channelId ?? "",
          "data-ready": String(Boolean(props.ready)),
        });
    },
  },
}));

vi.mock("@/domains/room/MessageDetails.vue", () => ({
  default: {
    name: "MessageDetails",
    props: {
      roomId: { type: String, default: "" },
      channelId: { type: String, default: "" },
      busy: { type: Boolean, default: false },
    },
    setup: (props: { roomId?: string; channelId?: string; busy?: boolean }) => () =>
      h("div", {
        class: "stub-message-details",
        "data-room-id": props.roomId ?? "",
        "data-channel-id": props.channelId ?? "",
        "data-busy": String(Boolean(props.busy)),
      }),
  },
}));

vi.mock("@/domains/room/RoomConversationHeader.vue", () => ({
  default: {
    name: "RoomConversationHeader",
    setup: (_props: Record<string, unknown>, { expose }: SetupContext) => {
      expose({ focusSearchInput: vi.fn() });
      return () => h("div", { class: "stub-header" });
    },
  },
}));

vi.mock("@/domains/room/RoomDialogsHost.vue", () => ({
  default: {
    name: "RoomDialogsHost",
    setup: (_props: Record<string, unknown>, { expose }: SetupContext) => {
      expose({
        openMemberTerminal: vi.fn(),
        closeTerminalForMember: vi.fn(),
      });
      return () => h("div", { class: "stub-dialogs" });
    },
  },
}));

vi.mock("@/domains/room/RoomSearchPanel.vue", () => ({
  default: { name: "RoomSearchPanel", setup: () => () => null },
}));

vi.mock("@/domains/room/RoomConnectionBanner.vue", () => ({
  default: { name: "RoomConnectionBanner", setup: () => () => null },
}));

vi.mock("@/domains/room/TaskPanel.vue", () => ({
  default: { name: "TaskPanel", setup: () => () => null },
}));

vi.mock("@/domains/room/TaskDetails.vue", () => ({
  default: { name: "TaskDetails", setup: () => () => null },
}));

vi.mock("@/domains/room/MessageQueue.vue", () => ({
  default: { name: "MessageQueue", setup: () => () => null },
}));

vi.mock("@/domains/workspace", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    WorkspaceMultiRootSidebar: { name: "WorkspaceMultiRootSidebar", setup: () => () => null },
    WorkspaceEditorStage: { name: "WorkspaceEditorStage", setup: () => () => null },
    MobileWorkspaceBrowser: { name: "MobileWorkspaceBrowser", setup: () => () => null },
    MobileWorkspaceViewer: { name: "MobileWorkspaceViewer", setup: () => () => null },
  };
});

import RoomLoadingSkeleton from "@/domains/room/RoomLoadingSkeleton.vue";
import RoomPage from "@/domains/room/RoomPage.vue";
import RoomWorkbench from "@/domains/room/RoomWorkbench.vue";

interface MockNode {
  tag: string;
  props: Record<string, unknown>;
  parent: MockNode | null;
  children: MockNode[];
}

function createMockRenderer() {
  return createRenderer<MockNode, MockNode>({
    patchProp: (el, key, _prev, next) => {
      el.props[key] = next;
    },
    insert(child, parent, anchor) {
      child.parent = parent;
      if (anchor) {
        const index = parent.children.indexOf(anchor);
        if (index >= 0) {
          parent.children.splice(index, 0, child);
          return;
        }
      }
      parent.children.push(child);
    },
    remove(child) {
      if (!child.parent) {
        return;
      }
      const index = child.parent.children.indexOf(child);
      if (index >= 0) {
        child.parent.children.splice(index, 1);
      }
      child.parent = null;
    },
    createElement: (tag) => ({ tag, props: {}, parent: null, children: [] }),
    createText: (text) => ({ tag: "#text", props: { text }, parent: null, children: [] }),
    createComment: (text) => ({ tag: "#comment", props: { text }, parent: null, children: [] }),
    setText: () => undefined,
    setElementText: () => undefined,
    parentNode: (node) => node.parent,
    nextSibling: (node) => {
      if (!node.parent) {
        return null;
      }
      const index = node.parent.children.indexOf(node);
      return index >= 0 ? (node.parent.children[index + 1] ?? null) : null;
    },
  });
}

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

function stubWindow(options: { mobile?: boolean; compact?: boolean; local?: Storage } = {}) {
  const local = options.local ?? createMemoryStorage();
  const session = createMemoryStorage();
  vi.stubGlobal("window", {
    localStorage: local,
    sessionStorage: session,
    matchMedia: vi.fn((query: string) => ({
      matches: query.includes("720") ? Boolean(options.mobile) : Boolean(options.compact),
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    })),
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
    location: { origin: "http://localhost", href: "http://localhost/" },
  });
  vi.stubGlobal("localStorage", local);
  vi.stubGlobal("sessionStorage", session);
  vi.stubGlobal("document", {
    querySelector: () => null,
    activeElement: null,
  });
  return { local, session };
}

function createDeferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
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
    id: "ch-1",
    roomId: "room-1",
    name: "默认",
    description: "",
    isDefault: true,
    workingPath: "D:/work/room-1",
    status: "active",
    workspaceKind: "existing",
    createdAt: "2026-12-30T00:00:00Z",
    ...overrides,
  };
}

function makeMessage(seq: number, content = `Message #${seq}`): RoomMessage {
  return {
    id: `msg-${seq}`,
    publicationId: `pub-${seq}`,
    seq,
    senderId: "human-1",
    senderName: "用户",
    content,
    mentionedMemberIds: [],
    recipientIds: [],
    groupMentions: [],
    replyToMessageId: null,
    deliveries: [],
    createdAt: "2026-12-30T01:00:00Z",
  };
}

function makeSnapshot(
  roomId = "room-1",
  messages: RoomMessage[] = [makeMessage(1)],
  eventId = 1,
): RoomSnapshot {
  return {
    room: makeRoom(roomId),
    members: [],
    groups: [],
    sessions: [],
    messages,
    hasMore: false,
    nextBeforeSeq: null,
    hasNewer: false,
    eventId,
    status: "active",
    archivedAt: null,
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

async function flushAsync(cycles = 6): Promise<void> {
  for (let i = 0; i < cycles; i += 1) {
    await Promise.resolve();
    await nextTick();
  }
}

describe("channel switch stability & top-bar jitter fixes", () => {
  beforeEach(() => {
    vi.useRealTimers();
    fetchRoomsMock.mockReset();
    fetchRoomMock.mockReset();
    fetchRoomEventsMock.mockReset();
    fetchRoomMessageUpdatesMock.mockReset();
    fetchChannelsMock.mockReset();
    fetchArchivedChannelsMock.mockReset();
    fetchChannelMock.mockReset();
    fetchRoomEventsMock.mockResolvedValue({
      events: [],
      nextEventId: 1,
      hasMore: false,
      resyncRequired: false,
    });
    fetchRoomMessageUpdatesMock.mockResolvedValue([]);
    fetchArchivedChannelsMock.mockResolvedValue({ channels: [], total: 0 });
    setDesktopSidebarMounted(false);
  });

  afterEach(() => {
    setDesktopSidebarMounted(false);
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("preserves cached snapshots for stale-while-revalidate and uses delayed local skeleton + retry for uncached channels", async () => {
    vi.useFakeTimers();
    stubWindow();
    const pinia = createPinia();
    setActivePinia(pinia);

    const roomsStore = useRoomsStore(pinia);
    roomsStore.rooms = [makeRoom("room-1")];
    vi.spyOn(roomsStore, "load").mockResolvedValue(undefined);

    const channelsStore = useChannelsStore(pinia);
    const ch1 = makeChannel({ id: "ch-1", isDefault: true });
    const ch2 = makeChannel({ id: "ch-2", name: "Feature", isDefault: false });
    channelsStore.byRoom[roomCacheKey("room-1", "channels")] = [ch1, ch2];
    channelsStore.loadedRooms[roomCacheKey("room-1", "channels")] = true;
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
    await router.push("/channel/ch-1");
    await router.isReady();

    const active = ref(true);
    const mobile = ref(false);
    const currentRoomId = ref<string | undefined>("room-1");
    const currentChannelId = ref<string | undefined>("ch-1");
    const sending = ref(false);
    const drafts = ref({});
    const replyTo = ref<RoomMessage>();
    const scrollToEndMock = vi.fn();
    const timeline = ref<InstanceType<typeof MessageTimeline> | undefined>({
      scrollToMessage: vi.fn(),
      scrollToEnd: scrollToEndMock,
      capturePosition: () => undefined,
      restorePosition: vi.fn(),
      rememberScroll: vi.fn(),
      restoreScroll: vi.fn(),
      isAtEnd: () => false,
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
    const roomPanel = useRoomPanel(
      () => visibleMessages.value,
      () => currentChannelId.value,
    );
    const mainTabStorage = createRoomMainTabStorage();

    let dataSync!: ReturnType<typeof useRoomDataSync>;
    let skeletonVisible!: ReturnType<typeof useDelayedSkeleton>;
    const Harness = {
      setup() {
        dataSync = useRoomDataSync({
          getProps: () => ({ channelId: currentChannelId.value }),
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
          resetSearch: () => undefined,
          cancelReply: () => undefined,
          openDraft: () => undefined,
          withoutMainTabPersist: (fn) => fn(),
          loadMainTab: (roomId) => mainTabStorage.load(roomId),
          removeMainTab: (roomId) => mainTabStorage.remove(roomId),
          roomPanel,
          messageQueue: {
            reset: () => undefined,
            cancel: () => undefined,
          } as unknown as ReturnType<typeof useMessageQueue>,
          queueCursor: {
            reset: () => undefined,
            resume: (eventId: number) => eventId,
          } as unknown as ReturnType<ReturnType<typeof useMessageQueue>["followEvents"]>,
          timeline,
          markTasksStale: () => undefined,
          selectMessage: () => undefined,
          onBeforeOpenRoom: () => undefined,
          onBeforeOpenChannel: () => undefined,
          onPauseReads: () => undefined,
          onActivatedResume: () => undefined,
          onResetRouteEmpty: () => undefined,
        });
        skeletonVisible = useDelayedSkeleton(
          () => active.value && dataSync.loading.value && !dataSync.messagesCurrent.value,
          () => dataSync.currentQueryKey.value || "initial",
        );
        return () => h("div");
      },
    };

    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };
    const app = renderer.createApp(Harness);
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(router);
    app.use(createAppI18n("zh-CN"));
    app.mount(container);

    // Seed ch-1 snapshot so switching away and back hits cache.
    const ch1Initial = makeSnapshot("room-1", [makeMessage(1, "ch1 old")], 1);
    roomsStore.sync(ch1Initial, "ch-1");
    const cachedCh1Snapshot = roomsStore.snapshots[roomsStore.snapshotKey("room-1", "ch-1")];

    // 1. Switch to uncached ch-2 -> snapshot stays undefined, messagesCurrent is false, 150ms skeleton triggers.
    const ch2FailDeferred = createDeferred<RoomSnapshot>();
    fetchRoomMock.mockReturnValueOnce(ch2FailDeferred.promise);

    const openCh2Promise = dataSync.openChannel("room-1", "ch-2", true);
    expect(currentChannelId.value).toBe("ch-2");
    expect(snapshot.value).toBeUndefined();
    expect(dataSync.loading.value).toBe(true);
    expect(dataSync.messagesCurrent.value).toBe(false);
    expect(skeletonVisible.value).toBe(false);

    vi.advanceTimersByTime(150);
    expect(skeletonVisible.value).toBe(true);

    // Failure surfaces loadError and retry() recovers cleanly.
    ch2FailDeferred.reject(new ApiClientError("network down", "network_error"));
    await openCh2Promise;
    expect(dataSync.loading.value).toBe(false);
    expect(dataSync.loadError.value).not.toBeNull();
    expect(dataSync.messagesCurrent.value).toBe(false);
    expect(skeletonVisible.value).toBe(false);

    const ch2Recovered = makeSnapshot("room-1", [makeMessage(1, "ch2 recovered")], 2);
    fetchRoomMock.mockResolvedValueOnce(ch2Recovered);
    scrollToEndMock.mockClear();
    await dataSync.retry();
    expect(dataSync.loadError.value).toBeNull();
    expect(dataSync.messagesCurrent.value).toBe(true);
    expect(snapshot.value?.messages[0]?.content).toBe("ch2 recovered");
    // Recovering an initially empty channel scrolls timeline to the latest bottom message.
    expect(scrollToEndMock).toHaveBeenCalledTimes(1);

    // Retrying while messages are already displayed preserves scroll position (does not force scrollToEnd).
    scrollToEndMock.mockClear();
    fetchRoomMock.mockResolvedValueOnce(ch2Recovered);
    await dataSync.retry();
    expect(scrollToEndMock).not.toHaveBeenCalled();

    // 2. Switch back to cached ch-1 -> keeps cached snapshot (SWR), zero skeleton, catches up incrementally via fetchRoomEvents without full fetchRoom.
    const ch1EventsDeferred = createDeferred<roomApi.RoomEventPage>();
    fetchRoomEventsMock.mockReturnValueOnce(ch1EventsDeferred.promise);
    fetchRoomMessageUpdatesMock.mockResolvedValueOnce([makeMessage(2, "ch1 latest")]);
    fetchRoomMock.mockClear();
    scrollToEndMock.mockClear();

    const openCh1Promise = dataSync.openChannel("room-1", "ch-1", true);
    expect(currentChannelId.value).toBe("ch-1");
    expect(snapshot.value).toBe(cachedCh1Snapshot);
    expect(dataSync.loading.value).toBe(true);
    expect(dataSync.messagesCurrent.value).toBe(true);
    // Cached frame immediately anchors to the latest bottom before incremental catch-up resolves.
    await nextTick();
    expect(scrollToEndMock).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(200);
    expect(skeletonVisible.value).toBe(false);
    expect(fetchRoomMock).not.toHaveBeenCalled();
    expect(fetchRoomEventsMock).toHaveBeenLastCalledWith(
      "room-1",
      1,
      expect.any(AbortSignal),
      "ch-1",
    );

    ch1EventsDeferred.resolve({
      events: [{ eventId: 3, kind: "message", entityId: "msg-2", messageId: "msg-2" }],
      nextEventId: 3,
      hasMore: false,
      resyncRequired: false,
    });
    await openCh1Promise;
    expect(dataSync.loading.value).toBe(false);
    expect(snapshot.value?.messages.map((m) => m.seq)).toEqual([1, 2]);
    expect(snapshot.value?.eventId).toBe(3);
    expect(scrollToEndMock).toHaveBeenCalledTimes(2);

    // Cached SWR falls back to full fetchRoom when incremental catch-up reports resyncRequired.
    fetchRoomEventsMock.mockResolvedValueOnce({
      events: [],
      nextEventId: 2,
      hasMore: false,
      resyncRequired: true,
    });
    fetchRoomMock.mockResolvedValueOnce(ch2Recovered);
    await dataSync.openChannel("room-1", "ch-2", true);
    expect(fetchRoomMock).toHaveBeenCalledTimes(1);

    // Cached SWR still anchors to the cached bottom even if background catch-up fails.
    scrollToEndMock.mockClear();
    fetchRoomEventsMock.mockRejectedValueOnce(new ApiClientError("offline", "network_error"));
    await dataSync.openChannel("room-1", "ch-2", true);
    expect(scrollToEndMock).toHaveBeenCalledTimes(1);
    expect(dataSync.loadError.value).not.toBeNull();

    // 3. Explicit deep link ?seq= into cached ch-2 clears messagesCurrent while fetching aroundSeq.
    const deepLinkDeferred = createDeferred<RoomSnapshot>();
    fetchRoomMock.mockReturnValueOnce(deepLinkDeferred.promise);
    const openDeepLinkPromise = dataSync.openChannel("room-1", "ch-2", false, 1);
    expect(dataSync.messagesCurrent.value).toBe(false);
    expect(fetchRoomMock).toHaveBeenLastCalledWith(
      "room-1",
      expect.objectContaining({ aroundSeq: 1 }),
      expect.any(AbortSignal),
      "ch-2",
    );
    deepLinkDeferred.resolve(ch2Recovered);
    await openDeepLinkPromise;
    expect(dataSync.messagesCurrent.value).toBe(true);
    expect(dataSync.jumpTargetMessageId.value).toBe("msg-1");

    app.unmount();
  });

  it("switches to a cached room via SWR without clearing currentChannelId or flashing skeleton", async () => {
    stubWindow();
    const pinia = createPinia();
    setActivePinia(pinia);

    const roomsStore = useRoomsStore(pinia);
    roomsStore.rooms = [makeRoom("room-1"), makeRoom("room-2")];
    const ch1 = makeChannel({ id: "ch-1", roomId: "room-1", isDefault: true });
    const ch2 = makeChannel({ id: "ch-2", roomId: "room-2", isDefault: true });
    const channelsStore = useChannelsStore(pinia);
    channelsStore.byRoom[roomCacheKey("room-1", "channels")] = [ch1];
    channelsStore.loadedRooms[roomCacheKey("room-1", "channels")] = true;
    channelsStore.byRoom[roomCacheKey("room-2", "channels")] = [ch2];
    channelsStore.loadedRooms[roomCacheKey("room-2", "channels")] = true;
    roomsStore.sync(makeSnapshot("room-1", [makeMessage(1, "r1")], 1), "ch-1");
    roomsStore.sync(makeSnapshot("room-2", [makeMessage(1, "r2")], 4), "ch-2");

    const bgRefreshDeferred = createDeferred<Channel[]>();
    const loadSpy = vi.spyOn(channelsStore, "load").mockReturnValue(bgRefreshDeferred.promise);

    const router = createRouter({
      history: createMemoryHistory(),
      routes: [
        { path: "/", name: "room", component: { render: () => h("div") } },
        { path: "/room/:roomId", name: "room-entry", component: { render: () => h("div") } },
        { path: "/channel/:channelId", name: "channel", component: { render: () => h("div") } },
      ],
    });
    await router.push("/channel/ch-1");
    await router.isReady();

    const active = ref(true);
    const mobile = ref(false);
    const currentRoomId = ref<string | undefined>("room-1");
    const currentChannelId = ref<string | undefined>("ch-1");
    const channelIdSnapshots: Array<string | undefined> = [];
    const stopChannelWatch = watch(currentChannelId, (value) => channelIdSnapshots.push(value), {
      flush: "sync",
    });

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
    const roomPanel = useRoomPanel(
      () => visibleMessages.value,
      () => currentChannelId.value,
    );
    const mainTabStorage = createRoomMainTabStorage();
    let dataSync!: ReturnType<typeof useRoomDataSync>;

    const Harness = {
      setup() {
        dataSync = useRoomDataSync({
          getProps: () => ({ roomId: currentRoomId.value, channelId: currentChannelId.value }),
          active,
          mobile,
          currentRoomId,
          currentChannelId,
          snapshot,
          isArchivedChannel: computed(() => false),
          activeMembers: computed(() => []),
          visibleMessages,
          requestScope,
          drafts: ref({}),
          replyTo: ref(undefined),
          sending: ref(false),
          isClearing: () => false,
          filters: () => ({}),
          resetSearch: () => undefined,
          cancelReply: () => undefined,
          openDraft: () => undefined,
          withoutMainTabPersist: (fn) => fn(),
          loadMainTab: (roomId) => mainTabStorage.load(roomId),
          roomPanel,
          messageQueue: {
            reset: () => undefined,
            cancel: () => undefined,
          } as unknown as ReturnType<typeof useMessageQueue>,
          queueCursor: {
            reset: () => undefined,
            resume: (eventId: number) => eventId,
          } as unknown as ReturnType<ReturnType<typeof useMessageQueue>["followEvents"]>,
          timeline: ref(undefined),
          markTasksStale: () => undefined,
          selectMessage: () => undefined,
          onBeforeOpenRoom: () => undefined,
          onBeforeOpenChannel: () => undefined,
          onPauseReads: () => undefined,
          onActivatedResume: () => undefined,
          onResetRouteEmpty: () => undefined,
        });
        return () => h("div");
      },
    };

    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };
    const app = renderer.createApp(Harness);
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(router);
    app.use(createAppI18n("zh-CN"));
    app.mount(container);

    fetchRoomEventsMock.mockResolvedValueOnce({
      events: [],
      nextEventId: 4,
      hasMore: false,
      resyncRequired: false,
    });

    await dataSync.openRoom("room-2");
    // Never transitioned through undefined; switched straight to ch-2 while channels refresh in background.
    expect(channelIdSnapshots).not.toContain(undefined);
    expect(currentRoomId.value).toBe("room-2");
    expect(currentChannelId.value).toBe("ch-2");
    expect(loadSpy).toHaveBeenCalledWith("room-2", true, { background: true });
    expect(fetchRoomMock).not.toHaveBeenCalled();
    expect(fetchRoomEventsMock).toHaveBeenCalledWith("room-2", 4, expect.any(AbortSignal), "ch-2");

    bgRefreshDeferred.resolve([ch2]);
    await flushAsync();
    stopChannelWatch();
    app.unmount();
  });

  it("switches mobile mainTab to chat immediately before selectChannel resolves without leaking stale channel storage", async () => {
    const { local } = stubWindow({ mobile: true });
    const pinia = createPinia();
    setActivePinia(pinia);

    const channelsStore = useChannelsStore(pinia);
    const ch1 = makeChannel({ id: "ch-1", isDefault: true });
    const ch2 = makeChannel({ id: "ch-2", name: "Work", isDefault: false });
    const chArchived = makeChannel({
      id: "ch-arch",
      name: "Old",
      isDefault: false,
      status: "archived",
      archivedAt: "2026-12-20T00:00:00Z",
    });
    channelsStore.byRoom[roomCacheKey("room-1", "channels")] = [ch1, ch2];
    channelsStore.archivedByRoom[roomCacheKey("room-1", "channels")] = [chArchived];

    const currentRoomId = ref<string | undefined>("room-1");
    const currentChannelId = ref<string | undefined>("ch-1");
    const mobile = ref(true);
    const active = ref(true);
    const isArchivedChannel = computed(
      () =>
        Boolean(currentRoomId.value && currentChannelId.value) &&
        (channelsStore.channel(currentRoomId.value!, currentChannelId.value!)?.status ===
          "archived" ||
          channelsStore
            .archivedChannels(currentRoomId.value!)
            .some((candidate) => candidate.id === currentChannelId.value)),
    );
    const roomPanel = useRoomPanel(
      () => [],
      () => currentChannelId.value,
      defaultMainTabForViewport(true),
    );
    let persistSuspended = false;
    const mainTabStorage = createRoomMainTabStorage();

    const selectChannelDeferred = createDeferred<void>();
    const selectChannelSpy = vi.fn().mockImplementation(async (channelId: string) => {
      await selectChannelDeferred.promise;
      currentChannelId.value = channelId;
      channelsStore.remember("room-1", channelId);
    });

    const drafts = ref<
      Record<
        string,
        { content: string; mentionedMemberIds: string[]; mentionedGroupIds?: string[] }
      >
    >({});
    let interactions!: ReturnType<typeof useRoomInteractions>;
    const Harness = {
      setup() {
        interactions = useRoomInteractions({
          routeChannelId: () => currentChannelId.value,
          active,
          mobile,
          currentRoomId,
          currentChannelId,
          snapshot: computed(() => undefined),
          isArchivedChannel,
          composerScope: computed(() => `room-1:${currentChannelId.value ?? ""}`),
          requestScope: computed(() => `room-1:${currentChannelId.value ?? ""}`),
          activeAgents: computed(() => [
            {
              id: "agent-1",
              kind: "agent",
              sessionId: "sess-1",
              groupId: null,
              name: "Agent 1",
              initials: "A1",
              presence: "available",
              activity: "",
              activitySource: "codex",
              observedAt: null,
              deletedAt: null,
            },
          ]),
          activeMembers: computed(() => []),
          visibleMessages: computed(() => []),
          queueMessages: ref([]),
          drafts,
          sending: ref(false),
          replyTo: ref(undefined),
          composer: ref<InstanceType<typeof RoomComposer>>(),
          dialogsHost: ref<InstanceType<typeof RoomDialogsHost>>(),
          timeline: ref<InstanceType<typeof MessageTimeline>>(),
          composerFocus: {
            clear: vi.fn(),
            focusInChat: vi.fn(),
            focusEditorInChat: vi.fn(),
          } as unknown as ReturnType<typeof useComposerFocus>,
          roomPanel,
          search: {
            keyword: ref(""),
            searchOpen: ref(false),
            closeResults: vi.fn(),
            resetSearch: vi.fn(),
          } as unknown as ReturnType<typeof useRoomSearch>,
          dataSync: {
            loading: ref(false),
            loadError: ref(null),
            messagesCurrent: ref(true),
            loadedQueryKey: ref(undefined),
            selectChannel: selectChannelSpy,
            loadRoom: vi.fn(),
          } as unknown as ReturnType<typeof useRoomDataSync>,
          mutations: {
            clearing: ref(false),
          } as unknown as ReturnType<typeof useRoomResourceMutations>,
          publication: { send: vi.fn() },
          withoutMainTabPersist: (fn) => {
            const prev = persistSuspended;
            persistSuspended = true;
            try {
              fn();
            } finally {
              persistSuspended = prev;
            }
          },
          isMainTabPersistSuspended: () => persistSuspended,
          saveMainTab: (roomId, tab) => mainTabStorage.save(roomId, tab),
        });
        return () => h("div");
      },
    };

    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };
    const app = renderer.createApp(Harness);
    app.use(pinia);
    app.use(createAppI18n("zh-CN"));
    app.mount(container);

    // Selecting archived channel flips mainTab to "chat" immediately without persisting main-tab or old ch-1.
    expect(roomPanel.mainTab.value).toBe("channels");
    const archivedPromise = interactions.selectChannelFromMobile("ch-arch");
    expect(roomPanel.mainTab.value).toBe("chat");
    expect(local.getItem(roomCacheKey("room-1", "main-tab"))).toBeNull();
    expect(local.getItem(roomCacheKey("room-1", "selected-channel"))).toBeNull();

    selectChannelDeferred.resolve();
    await archivedPromise;
    expect(local.getItem(roomCacheKey("room-1", "main-tab"))).toBeNull();
    expect(local.getItem(roomCacheKey("room-1", "selected-channel"))).toBeNull();

    // Viewing group details in an archived readonly channel must not mutate drafts.
    await interactions.selectGroup(null);
    expect(drafts.value).toEqual({});

    // Selecting active channel ch-2 flips mainTab immediately before selectChannel resolves and does not remember ch-1.
    roomPanel.mainTab.value = "channels";
    currentChannelId.value = "ch-1";
    local.clear();
    const activeDeferred = createDeferred<void>();
    selectChannelSpy.mockImplementationOnce(async (channelId: string) => {
      await activeDeferred.promise;
      currentChannelId.value = channelId;
      channelsStore.remember("room-1", channelId);
    });

    const activePromise = interactions.selectChannelFromMobile("ch-2");
    expect(roomPanel.mainTab.value).toBe("chat");
    expect(local.getItem(roomCacheKey("room-1", "main-tab"))).toBe(JSON.stringify("chat"));
    expect(local.getItem(roomCacheKey("room-1", "selected-channel"))).toBeNull();

    activeDeferred.resolve();
    await activePromise;
    expect(local.getItem(roomCacheKey("room-1", "selected-channel"))).toBe(JSON.stringify("ch-2"));

    app.unmount();
  });

  it("prevents RoomLoadingSkeleton placeholder RoomWorkbench from toggling desktopSidebarMounted", async () => {
    stubWindow({ mobile: false, compact: false });
    const pinia = createPinia();
    setActivePinia(pinia);
    const sidebarMounted = useDesktopSidebarMounted();
    expect(sidebarMounted.value).toBe(false);

    // SSR rendering RoomLoadingSkeleton verifies :track-desktop-sidebar="false" is wired cleanly.
    const ssrSkeletonApp = createSSRApp({
      render: () => h(RoomLoadingSkeleton, { visible: true }),
    });
    ssrSkeletonApp.use(pinia);
    ssrSkeletonApp.use(createAppI18n("zh-CN"));
    const skeletonHtml = await renderToString(ssrSkeletonApp);
    expect(skeletonHtml).toContain("room-loading-state");
    expect(sidebarMounted.value).toBe(false);

    // Mounting and unmounting RoomWorkbench with trackDesktopSidebar=false must never touch global sidebar state.
    const renderer = createMockRenderer();
    const PlaceholderWorkbench = {
      ...RoomWorkbench,
      ssrRender: undefined,
      render: () => h("div"),
    } as unknown as typeof RoomWorkbench;

    const placeholderContainer: MockNode = { tag: "root", props: {}, parent: null, children: [] };
    const placeholderApp = renderer.createApp({
      render: () => h(PlaceholderWorkbench, { detailsOpen: false, trackDesktopSidebar: false }),
    });
    placeholderApp.provide(ssrContextKey, { modules: new Set() });
    placeholderApp.use(pinia);
    placeholderApp.use(createAppI18n("zh-CN"));
    placeholderApp.mount(placeholderContainer);
    await nextTick();
    expect(sidebarMounted.value).toBe(false);

    setDesktopSidebarMounted(true);
    placeholderApp.unmount();
    expect(sidebarMounted.value).toBe(true);

    // Real RoomWorkbench (default trackDesktopSidebar=true) reports true on desktop mount and false on unmount.
    setDesktopSidebarMounted(false);
    const wbContainer: MockNode = { tag: "root", props: {}, parent: null, children: [] };
    const wbApp = renderer.createApp({
      render: () => h(PlaceholderWorkbench, { detailsOpen: false }),
    });
    wbApp.provide(ssrContextKey, { modules: new Set() });
    wbApp.use(pinia);
    wbApp.use(createAppI18n("zh-CN"));
    wbApp.mount(wbContainer);
    await nextTick();
    expect(sidebarMounted.value).toBe(true);

    wbApp.unmount();
    expect(sidebarMounted.value).toBe(false);
  });

  it("keeps RoomPage hasRoomContext continuously true across uncached channel switches and renders workbench safely without snapshot", async () => {
    stubWindow({ mobile: false, compact: false });
    const pinia = createPinia();
    setActivePinia(pinia);

    const room = makeRoom("room-1");
    const ch1 = makeChannel({ id: "ch-1", isDefault: true });
    const ch2 = makeChannel({ id: "ch-2", name: "Beta", isDefault: false });
    const channelsDeferred = createDeferred<Channel[]>();
    const ch1Deferred = createDeferred<RoomSnapshot>();
    const ch2Deferred = createDeferred<RoomSnapshot>();

    fetchRoomsMock.mockResolvedValue([room]);
    fetchChannelsMock.mockReturnValueOnce(channelsDeferred.promise);
    fetchRoomMock.mockReturnValueOnce(ch1Deferred.promise).mockReturnValueOnce(ch2Deferred.promise);

    const router = createRouter({
      history: createMemoryHistory(),
      routes: [
        { path: "/", name: "room", component: { render: () => h("div") } },
        { path: "/room/:roomId", name: "room-entry", component: { render: () => h("div") } },
        { path: "/channel/:channelId", name: "channel", component: { render: () => h("div") } },
      ],
    });
    await router.push("/room/room-1");
    await router.isReady();

    let setupState: Record<string, unknown> | undefined;
    const RoomPageSetupOnly = {
      ...RoomPage,
      ssrRender: undefined,
      render: () => h("div"),
    } as unknown as typeof RoomPage;

    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };
    const app = renderer.createApp({
      render: () =>
        h(RoomPageSetupOnly, {
          roomId: "room-1",
          onVnodeMounted: (vnode) => {
            setupState = (vnode.component as unknown as { setupState?: Record<string, unknown> })
              ?.setupState;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(router);
    app.use(createAppI18n("zh-CN"));
    app.mount(container);
    await flushAsync();

    // 1. Cold start before channels load -> hasRoomContext is false (renders RoomLoadingSkeleton).
    expect(setupState!.hasRoomContext).toBe(false);
    expect((setupState!.dataSync as ReturnType<typeof useRoomDataSync>).loading.value).toBe(true);

    // 2. Channels load -> openChannel(ch-1) starts -> hasRoomContext flips true even while snapshot is still undefined.
    const contextTransitions: boolean[] = [];
    const stopWatch = watch(
      () => Boolean(setupState!.hasRoomContext),
      (value) => contextTransitions.push(value),
      { flush: "sync" },
    );

    channelsDeferred.resolve([ch1, ch2]);
    await flushAsync();
    expect(setupState!.hasRoomContext).toBe(true);
    expect(setupState!.snapshot).toBeUndefined();
    expect(contextTransitions).toEqual([true]);

    ch1Deferred.resolve(makeSnapshot("room-1", [makeMessage(1, "hello ch1")], 1));
    await flushAsync();
    expect(setupState!.hasRoomContext).toBe(true);
    expect(setupState!.snapshot).toBeDefined();

    // 3. Switch to uncached ch-2 -> snapshot becomes undefined, yet hasRoomContext NEVER drops to false!
    const dataSync = setupState!.dataSync as ReturnType<typeof useRoomDataSync>;
    const switchPromise = dataSync.openChannel("room-1", "ch-2", true);
    await flushAsync();
    expect(setupState!.currentChannelId).toBe("ch-2");
    expect(setupState!.snapshot).toBeUndefined();
    expect(setupState!.hasRoomContext).toBe(true);
    expect(contextTransitions).toEqual([true]);

    // 4. Failure on uncached ch-2 keeps workbench mounted (hasRoomContext stays true) and retry() recovers cleanly.
    ch2Deferred.reject(new ApiClientError("load failed", "network_error"));
    await switchPromise;
    await flushAsync();
    expect(setupState!.hasRoomContext).toBe(true);
    expect(dataSync.loadError.value).not.toBeNull();
    expect(contextTransitions).toEqual([true]);

    fetchRoomMock.mockResolvedValueOnce(makeSnapshot("room-1", [makeMessage(1, "ch2 ok")], 2));
    await dataSync.retry();
    await flushAsync();
    expect(setupState!.hasRoomContext).toBe(true);
    expect(dataSync.loadError.value).toBeNull();
    expect(setupState!.snapshot).toBeDefined();
    expect(contextTransitions).toEqual([true]);

    stopWatch();
    app.unmount();
  });

  it("renders RoomPage template cleanly with room-initial-state on cold start without context", async () => {
    stubWindow({ mobile: false, compact: false });
    const pinia = createPinia();
    setActivePinia(pinia);

    const router = createRouter({
      history: createMemoryHistory(),
      routes: [
        { path: "/", name: "room", component: { render: () => h("div") } },
        { path: "/room/:roomId", name: "room-entry", component: { render: () => h("div") } },
        { path: "/channel/:channelId", name: "channel", component: { render: () => h("div") } },
      ],
    });
    await router.push("/");
    await router.isReady();

    // Cold-start initial render before onMounted runs shows RoomLoadingSkeleton (loading=true, hasRoomContext=false).
    const ssrColdApp = createSSRApp({
      render: () => h(RoomPage),
    });
    ssrColdApp.use(pinia);
    ssrColdApp.use(router);
    ssrColdApp.use(createAppI18n("zh-CN"));
    const coldHtml = await renderToString(ssrColdApp);
    expect(coldHtml).toContain("room-loading-state");

    // Cold-start error keeps hasRoomContext=false and loading=false -> RoomPage branches to .room-initial-state.
    fetchRoomsMock.mockRejectedValueOnce(new ApiClientError("offline", "network_error"));
    let setupState: Record<string, unknown> | undefined;
    const RoomPageSetupOnly = {
      ...RoomPage,
      ssrRender: undefined,
      render: () => h("div"),
    } as unknown as typeof RoomPage;
    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };
    const app = renderer.createApp({
      render: () =>
        h(RoomPageSetupOnly, {
          onVnodeMounted: (vnode) => {
            setupState = (vnode.component as unknown as { setupState?: Record<string, unknown> })
              ?.setupState;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(router);
    app.use(createAppI18n("zh-CN"));
    app.mount(container);
    await flushAsync();

    const dataSync = setupState!.dataSync as ReturnType<typeof useRoomDataSync>;
    expect(setupState!.hasRoomContext).toBe(false);
    expect(dataSync.loading.value).toBe(false);
    expect(dataSync.loadError.value).not.toBeNull();

    app.unmount();

    // Real RoomPage template with room/channel context ready but snapshot still undefined renders workbench safely with busy guards.
    const roomsStore = useRoomsStore(pinia);
    const channelsStore = useChannelsStore(pinia);
    const panelPreferences = usePanelPreferencesStore(pinia);
    panelPreferences.collapsed.details = false;
    roomsStore.rooms = [makeRoom("room-1")];
    channelsStore.byRoom[roomCacheKey("room-1", "channels")] = [
      makeChannel({ id: "ch-1", isDefault: true }),
    ];
    channelsStore.loadedRooms[roomCacheKey("room-1", "channels")] = true;
    await router.push("/room/room-1");
    await router.isReady();
    const RoomPageWithContext = {
      ...RoomPage,
      setup(props: Record<string, unknown>, ctx: SetupContext) {
        const result = (
          RoomPage as unknown as {
            setup: (p: Record<string, unknown>, c: SetupContext) => Record<string, unknown>;
          }
        ).setup(props, ctx);
        (result.currentRoomId as { value?: string }).value = "room-1";
        (result.currentChannelId as { value?: string }).value = "ch-1";
        const panel = result.roomPanel as ReturnType<typeof useRoomPanel>;
        panel.selectGroup(null);
        panel.openDrawer();
        return result;
      },
    } as unknown as typeof RoomPage;
    const ssrNoSnapshotApp = createSSRApp({
      render: () => h(RoomPageWithContext, { roomId: "room-1", channelId: "ch-1" }),
    });
    ssrNoSnapshotApp.use(pinia);
    ssrNoSnapshotApp.use(router);
    ssrNoSnapshotApp.use(createAppI18n("zh-CN"));
    const noSnapshotHtml = await renderToString(ssrNoSnapshotApp);
    expect(noSnapshotHtml).not.toContain("room-loading-state");
    expect(noSnapshotHtml).toContain("stub-channel-bar");
    expect(noSnapshotHtml).toContain('class="stub-member-panel"');
    expect(noSnapshotHtml).toContain('data-has-snapshot="false"');
    expect(noSnapshotHtml).toContain('data-busy="true"');
    expect(noSnapshotHtml).toContain('class="stub-composer"');
    expect(noSnapshotHtml).toContain('data-ready="false"');
    expect(noSnapshotHtml).toContain('class="stub-message-details"');
    expect(noSnapshotHtml).toMatch(/class="stub-message-details"[^>]*data-busy="true"/);
  });
});
