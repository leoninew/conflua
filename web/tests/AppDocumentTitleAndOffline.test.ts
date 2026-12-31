import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  createRenderer,
  createSSRApp,
  h,
  nextTick,
  ref,
  ssrContextKey,
  type SetupContext,
} from "vue";
import { createMemoryHistory, createRouter } from "vue-router";
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";
import { appCacheKey, roomCacheKey } from "@/services/cacheKeys";
import { notifyAndroidAppReady } from "@/services/capacitorShell";
import {
  resetMessageAlertsForTest,
  subscribeUnreadSummary,
  type UnreadSummary,
} from "@/services/messageAlerts";
import { resetNetworkStatusForTest } from "@/services/networkStatus";
import { resetRemoteContextForTest, setGateAvailable } from "@/services/remoteContext";
import { useChannelsStore } from "@/stores/channels";
import { useNavigationActivity } from "@/stores/navigationActivity";
import { resetInstanceStores } from "@/stores/remoteSession";
import { useRoomsStore } from "@/stores/rooms";

vi.mock("@/composables/useVisualViewport", () => ({
  useVisualViewport: vi.fn(),
}));
vi.mock("@/services/appUpdate", () => ({
  initAppUpdate: vi.fn(),
}));
vi.mock("@/services/cacheStorageUpgrade", () => ({
  upgradeCacheStorage: vi.fn(),
}));
vi.mock("@/services/capacitorShell", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    isAndroidShell: () => false,
    notifyAndroidAppReady: vi.fn(),
    onAndroidClientPreferencesChanged: () => () => undefined,
  };
});
vi.mock("@/services/clientPreferences", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    syncCurrentClientPreferencesToAndroid: vi.fn(),
  };
});
vi.mock("@/services/channelApi", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    fetchChannelMessageHeadsSummary: vi
      .fn()
      .mockResolvedValue({ heads: [], hasActiveAgents: false }),
  };
});
vi.mock("@/services/preferencesApi", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    fetchPreferences: vi.fn().mockResolvedValue({}),
  };
});
vi.mock("@/services/uiOrderApi", () => ({
  fetchUiOrder: vi.fn().mockResolvedValue({
    version: 1,
    rooms: [],
    channels: {},
    memberTrees: {},
  }),
  updateUiOrder: vi.fn().mockResolvedValue({
    version: 1,
    rooms: [],
    channels: {},
    memberTrees: {},
  }),
}));
vi.mock("@/services/remoteAccessBridge", () => ({
  initRemoteAccessBridge: vi.fn(),
  useRemoteAccessBridge: () => ({
    available: ref(false),
    snapshot: ref(undefined),
  }),
}));

vi.mock("@/components/AppIcon.vue", () => ({
  default: (props: { name: string }, { attrs }: SetupContext) =>
    h("span", { ...attrs, "data-icon": props.name }),
}));
vi.mock("@/components/AppMenu.vue", () => ({
  default: { name: "AppMenu", setup: () => () => null },
}));
vi.mock("@/components/AppToasts.vue", () => ({
  default: { name: "AppToasts", setup: () => () => null },
}));
vi.mock("@/components/DesktopExitDialog.vue", () => ({
  default: { name: "DesktopExitDialog", setup: () => () => null },
}));
vi.mock("@/components/ShortcutsHelpDialog.vue", () => ({
  default: { name: "ShortcutsHelpDialog", setup: () => () => null },
}));
vi.mock("@/domains/remote/DesktopPeerModals.vue", () => ({
  default: { name: "DesktopPeerModals", setup: () => () => null },
}));
vi.mock("@/domains/remote/DesktopPeerSwitcher.vue", () => ({
  default: { name: "DesktopPeerSwitcher", setup: () => () => null },
}));
vi.mock("@/domains/remote/ProjectDeviceShuttle.vue", () => ({
  default: { name: "ProjectDeviceShuttle", setup: () => () => null },
}));
vi.mock("@/domains/remote/RemoteInstanceButton.vue", () => ({
  default: { name: "RemoteInstanceButton", setup: () => () => null },
}));
vi.mock("@/domains/room/RoomSwitcher.vue", () => ({
  default: { name: "RoomSwitcher", setup: () => () => null },
}));

import App from "@/App.vue";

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
        if (index !== -1) {
          parent.children.splice(index, 0, child);
          return;
        }
      }
      parent.children.push(child);
    },
    remove(child) {
      const parent = child.parent;
      if (parent) {
        const index = parent.children.indexOf(child);
        if (index !== -1) {
          parent.children.splice(index, 1);
        }
        child.parent = null;
      }
    },
    createElement: (tag): MockNode => ({ tag, props: {}, parent: null, children: [] }),
    createText: (): MockNode => ({ tag: "#text", props: {}, parent: null, children: [] }),
    createComment: (): MockNode => ({ tag: "#comment", props: {}, parent: null, children: [] }),
    setText: () => undefined,
    setElementText: () => undefined,
    parentNode: (node) => node.parent,
    nextSibling: (node) => {
      const parent = node.parent;
      if (!parent) {
        return null;
      }
      const index = parent.children.indexOf(node);
      return index >= 0 && index + 1 < parent.children.length ? parent.children[index + 1] : null;
    },
  });
}

async function createTestRouter(initialPath = "/room/room-1") {
  const EmptyView = { render: () => h("div") };
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: "/", name: "room", component: EmptyView },
      { path: "/room/:roomId", name: "room-entry", component: EmptyView },
      { path: "/channel/:channelId", name: "channel", component: EmptyView },
      { path: "/preferences", name: "preferences", component: EmptyView },
      { path: "/connections", name: "connections", component: EmptyView },
      { path: "/client-settings", name: "client-settings", component: EmptyView },
      { path: "/remote", name: "remote-picker", component: EmptyView },
      { path: "/remote/pair", name: "remote-pair", component: EmptyView },
    ],
  });
  await router.push(initialPath);
  await router.isReady();
  return router;
}

describe("App dynamic document.title, offline banner, and unread summary bus", () => {
  let windowListeners: Map<string, Set<(event: Event) => void>>;
  let navigatorOnline = true;
  let documentTitle = "";

  function dispatchWindowEvent(type: string): void {
    for (const listener of windowListeners.get(type) ?? []) {
      listener({ type } as Event);
    }
  }

  beforeEach(() => {
    vi.useFakeTimers();
    windowListeners = new Map();
    navigatorOnline = true;
    documentTitle = "";

    const localMap = new Map<string, string>([[appCacheKey("message-dots-initialized"), "1"]]);
    const localStorageMock = {
      getItem: (key: string) => localMap.get(key) ?? null,
      setItem: (key: string, value: string) => void localMap.set(key, value),
      removeItem: (key: string) => void localMap.delete(key),
      clear: () => localMap.clear(),
      key: (index: number) => [...localMap.keys()][index] ?? null,
      get length() {
        return localMap.size;
      },
    };

    vi.stubGlobal("window", {
      localStorage: localStorageMock,
      matchMedia: () => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
      addEventListener: (type: string, handler: (event: Event) => void) => {
        const set = windowListeners.get(type) ?? new Set();
        set.add(handler);
        windowListeners.set(type, set);
      },
      removeEventListener: (type: string, handler: (event: Event) => void) => {
        windowListeners.get(type)?.delete(handler);
      },
    });
    vi.stubGlobal("navigator", {
      get onLine() {
        return navigatorOnline;
      },
      platform: "Win32",
      userAgent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64)",
    });
    vi.stubGlobal("document", {
      get title() {
        return documentTitle;
      },
      set title(value: string) {
        documentTitle = value;
      },
      visibilityState: "visible",
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      querySelector: () => null,
    });

    resetRemoteContextForTest();
    setGateAvailable(false);
    resetNetworkStatusForTest();
    resetMessageAlertsForTest();
    setActivePinia(createPinia());
  });

  afterEach(() => {
    resetRemoteContextForTest();
    resetNetworkStatusForTest();
    resetMessageAlertsForTest();
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.clearAllMocks();
  });

  it("updates document.title across room, channel, preferred room, and secondary routes with unread indicator", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const roomsStore = useRoomsStore(pinia);
    const channelsStore = useChannelsStore(pinia);
    const activity = useNavigationActivity(pinia);

    roomsStore.rooms = [
      {
        id: "room-1",
        name: "Conflua",
        workspacePath: "D:/work/conflua",
        rawWorkspacePath: "D:/work/conflua",
        description: "",
      },
      {
        id: "room-2",
        name: "Orbit",
        workspacePath: "D:/work/orbit",
        rawWorkspacePath: "D:/work/orbit",
        description: "",
      },
    ];
    roomsStore.recentRoomId = "room-1";
    channelsStore.byRoom[roomCacheKey("room-2", "channels")] = [
      {
        id: "chan-2b",
        roomId: "room-2",
        name: "API",
        description: "",
        workingPath: "D:/work/orbit",
        isDefault: false,
        status: "active",
        workspaceKind: "existing",
        createdAt: null,
      },
    ];

    const router = await createTestRouter("/room/room-1");
    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };
    const AppForMount = {
      ...App,
      ssrRender: undefined,
      render: () => null,
    } as unknown as typeof App;

    const app = renderer.createApp({
      render: () => h(AppForMount),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(router);
    app.use(createAppI18n("zh-CN"));
    app.mount(container);

    // 1. Active room route
    expect(documentTitle).toBe("Conflua · Conflua");

    // 2. Channel route resolves owning room ("Orbit")
    await router.push("/channel/chan-2b");
    await nextTick();
    expect(documentTitle).toBe("Orbit · Conflua");

    // 3. Root route falls back to preferredRoomId ("room-1" -> "Conflua")
    await router.push("/");
    await nextTick();
    expect(documentTitle).toBe("Conflua · Conflua");

    // 4. Unread messages add "(•) " prefix
    activity.apply([
      { roomId: "room-1", channelId: "chan-1", latestSeq: 5 },
      { roomId: "room-2", channelId: "chan-2b", latestSeq: 3 },
    ]);
    await nextTick();
    expect(documentTitle).toBe("(•) Conflua · Conflua");

    // 5. Secondary page shows pageTitle with unread prefix
    await router.push("/preferences");
    await nextTick();
    expect(documentTitle).toBe("(•) 设置 · Conflua");

    // 6. Marking all unread seen removes "(•) " prefix
    activity.visible = true;
    activity.presented("room-1", "chan-1", 5);
    activity.presented("room-2", "chan-2b", 3);
    await nextTick();
    expect(documentTitle).toBe("设置 · Conflua");

    app.unmount();
  });

  it("publishes unread summary updates from navigationActivity.unread and wakes activity on reconnect", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const activity = useNavigationActivity(pinia);
    const wakeSpy = vi.spyOn(activity, "wake");

    const summaries: UnreadSummary[] = [];
    const unsubscribeSummary = subscribeUnreadSummary((summary) => {
      summaries.push(summary);
    });

    const router = await createTestRouter("/preferences");
    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };
    const AppForMount = {
      ...App,
      ssrRender: undefined,
      render: () => null,
    } as unknown as typeof App;

    const app = renderer.createApp({
      render: () => h(AppForMount),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(router);
    app.use(createAppI18n("zh-CN"));
    app.mount(container);

    // Initial summary emitted immediately
    expect(summaries.at(-1)).toEqual({
      hasUnread: false,
      unreadRoomCount: 0,
      unreadChannelCount: 0,
    });

    // Multi-room multi-channel unread updates summary
    activity.apply([
      { roomId: "room-1", channelId: "c1", latestSeq: 2 },
      { roomId: "room-1", channelId: "c2", latestSeq: 4 },
      { roomId: "room-2", channelId: "c3", latestSeq: 1 },
    ]);
    await nextTick();
    expect(summaries.at(-1)).toEqual({
      hasUnread: true,
      unreadRoomCount: 2,
      unreadChannelCount: 3,
    });

    // Offline -> Online triggers navigationActivity.wake({ minIntervalMs: 0 })
    navigatorOnline = false;
    dispatchWindowEvent("offline");
    navigatorOnline = true;
    dispatchWindowEvent("online");
    expect(wakeSpy).toHaveBeenCalledTimes(1);
    expect(wakeSpy).toHaveBeenCalledWith({ minIntervalMs: 0 });

    // Unmount unregisters onNetworkReconnect listener
    app.unmount();
    navigatorOnline = false;
    dispatchWindowEvent("offline");
    navigatorOnline = true;
    dispatchWindowEvent("online");
    expect(wakeSpy).toHaveBeenCalledTimes(1);

    unsubscribeSummary();
  });

  it("renders global offline and reconnected banners only outside active room navigation", async () => {
    const i18n = createAppI18n("zh-CN");

    // 1. On workspace route (/room/room-1), global banner stays hidden even when offline
    navigatorOnline = false;
    dispatchWindowEvent("offline");

    const workspaceRouter = await createTestRouter("/room/room-1");
    const workspaceApp = createSSRApp({ render: () => h(App) });
    workspaceApp.use(createPinia());
    workspaceApp.use(workspaceRouter);
    workspaceApp.use(i18n);
    const workspaceHtml = await renderToString(workspaceApp);
    expect(workspaceHtml).not.toContain("app-network-banner");

    // 2. On secondary page (/preferences), offline shows wifi-off + offlineBanner
    const settingsRouter = await createTestRouter("/preferences");
    const settingsOfflineApp = createSSRApp({ render: () => h(App) });
    settingsOfflineApp.use(createPinia());
    settingsOfflineApp.use(settingsRouter);
    settingsOfflineApp.use(i18n);
    const settingsOfflineHtml = await renderToString(settingsOfflineApp);
    expect(settingsOfflineHtml).toContain("app-network-banner");
    expect(settingsOfflineHtml).toContain("is-offline");
    expect(settingsOfflineHtml).toContain('data-icon="wifi-off"');
    expect(settingsOfflineHtml).toContain(i18n.global.t("connection.offlineBanner"));

    // 3. Reconnecting online shows check + reconnectedBanner for 2.5s, then hides
    navigatorOnline = true;
    dispatchWindowEvent("online");

    const settingsOnlineApp = createSSRApp({ render: () => h(App) });
    settingsOnlineApp.use(createPinia());
    settingsOnlineApp.use(settingsRouter);
    settingsOnlineApp.use(i18n);
    const settingsReconnectedHtml = await renderToString(settingsOnlineApp);
    expect(settingsReconnectedHtml).toContain("app-network-banner");
    expect(settingsReconnectedHtml).toContain("is-reconnected");
    expect(settingsReconnectedHtml).toContain('data-icon="check"');
    expect(settingsReconnectedHtml).toContain(i18n.global.t("connection.reconnectedBanner"));

    vi.advanceTimersByTime(2500);
    const settingsSettledApp = createSSRApp({ render: () => h(App) });
    settingsSettledApp.use(createPinia());
    settingsSettledApp.use(settingsRouter);
    settingsSettledApp.use(i18n);
    const settingsSettledHtml = await renderToString(settingsSettledApp);
    expect(settingsSettledHtml).not.toContain("app-network-banner");
  });

  it("registers window.__confluaNavigateTargetPath for allowlisted Android notification routes and cleans up on unmount", async () => {
    const router = await createTestRouter("/room/room-1");
    const pushSpy = vi.spyOn(router, "push");

    const AppForMount = {
      ...App,
      ssrRender: undefined,
      render: () => null,
    } as unknown as typeof App;

    const app = createMockRenderer().createApp({ render: () => h(AppForMount) });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(createPinia());
    app.use(router);
    app.use(createAppI18n("zh-CN"));
    app.mount({ tag: "root", props: {}, parent: null, children: [] });

    expect(typeof window.__confluaNavigateTargetPath).toBe("function");
    expect(window.__confluaNavigateTargetPath?.("/channel/ch-12?seq=88")).toBe(true);
    expect(pushSpy).toHaveBeenCalledWith("/channel/ch-12?seq=88");

    expect(window.__confluaNavigateTargetPath?.("https://evil.example/channel/ch-12")).toBe(false);
    expect(pushSpy).toHaveBeenCalledTimes(1);

    app.unmount();
    expect(window.__confluaNavigateTargetPath).toBeUndefined();
  });

  it("re-subscribes navigationActivity automatically after same-device resetInstanceStores()", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const activity = useNavigationActivity(pinia);
    const subscribeSpy = vi.spyOn(activity, "subscribe");

    const router = await createTestRouter("/room/room-1");
    const AppForMount = {
      ...App,
      ssrRender: undefined,
      render: () => null,
    } as unknown as typeof App;

    const app = createMockRenderer().createApp({ render: () => h(AppForMount) });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(router);
    app.use(createAppI18n("zh-CN"));
    app.mount({ tag: "root", props: {}, parent: null, children: [] });

    await nextTick();
    expect(subscribeSpy).toHaveBeenCalledTimes(1);
    expect(activity.visible).toBe(true);

    // Same-device in-place refresh resets Pinia stores without changing activePeerId or session flags.
    resetInstanceStores(pinia);
    await nextTick();

    expect(subscribeSpy).toHaveBeenCalledTimes(2);
    expect(activity.visible).toBe(true);

    app.unmount();
  });

  it("skips duplicate navigationActivity.wake when switching channels inside the same room", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const rooms = useRoomsStore(pinia);
    const channels = useChannelsStore(pinia);
    const activity = useNavigationActivity(pinia);
    const wakeSpy = vi.spyOn(activity, "wake");

    rooms.rooms = [
      {
        id: "room-1",
        name: "Alpha",
        workspacePath: "/tmp/alpha",
        rawWorkspacePath: "/tmp/alpha",
        description: "",
        repositoryKey: null,
      },
      {
        id: "room-2",
        name: "Beta",
        workspacePath: "/tmp/beta",
        rawWorkspacePath: "/tmp/beta",
        description: "",
        repositoryKey: null,
      },
    ];
    channels.byRoom[roomCacheKey("room-1", "channels")] = [
      {
        id: "ch-1",
        roomId: "room-1",
        name: "general",
        description: "",
        workingPath: "/tmp/alpha",
        isDefault: true,
        status: "active",
        workspaceKind: "existing",
        createdAt: null,
      },
      {
        id: "ch-2",
        roomId: "room-1",
        name: "design",
        description: "",
        workingPath: "/tmp/alpha",
        isDefault: false,
        status: "active",
        workspaceKind: "existing",
        createdAt: null,
      },
    ];
    channels.byRoom[roomCacheKey("room-2", "channels")] = [
      {
        id: "ch-3",
        roomId: "room-2",
        name: "ops",
        description: "",
        workingPath: "/tmp/beta",
        isDefault: true,
        status: "active",
        workspaceKind: "existing",
        createdAt: null,
      },
    ];

    const router = await createTestRouter("/channel/ch-1");
    const AppForMount = {
      ...App,
      ssrRender: undefined,
      render: () => null,
    } as unknown as typeof App;

    const app = createMockRenderer().createApp({ render: () => h(AppForMount) });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(router);
    app.use(createAppI18n("zh-CN"));
    app.mount({ tag: "root", props: {}, parent: null, children: [] });

    await nextTick();
    wakeSpy.mockClear();

    // Switching to another channel in the SAME room must not wake navigationActivity
    await router.push("/channel/ch-2");
    await nextTick();
    expect(wakeSpy).not.toHaveBeenCalled();

    // Switching to a channel in a DIFFERENT room still wakes navigationActivity
    await router.push("/channel/ch-3");
    await nextTick();
    expect(wakeSpy).toHaveBeenCalledTimes(1);
    expect(wakeSpy).toHaveBeenCalledWith({ minIntervalMs: 2000 });

    app.unmount();
  });

  it("exposes window.__confluaSoftRefresh for same-version in-place reset and falls back to reload when assets change", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const activity = useNavigationActivity(pinia);
    const notifyAppReadySpy = vi.mocked(notifyAndroidAppReady);

    const currentHtml =
      '<!doctype html><html><head><link rel="stylesheet" href="/assets/index-aaa.css"></head><body><script type="module" src="/assets/index-aaa.js"></script></body></html>';
    const nextHtml =
      '<!doctype html><html><head><link rel="stylesheet" href="/assets/index-bbb.css"></head><body><script type="module" src="/assets/index-bbb.js"></script></body></html>';

    let remoteHtml = currentHtml;
    vi.stubGlobal(
      "fetch",
      vi.fn(async () => ({
        ok: true,
        headers: { get: () => "text/html; charset=utf-8" },
        text: async () => remoteHtml,
      })),
    );
    const fakeDoc = {
      get title() {
        return documentTitle;
      },
      set title(value: string) {
        documentTitle = value;
      },
      visibilityState: "visible",
      location: { href: "http://127.0.0.1:9082/" },
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      querySelector: () => null,
      querySelectorAll: (selector: string) => {
        if (selector.includes("script")) {
          return [{ getAttribute: () => "/assets/index-aaa.js" }];
        }
        return [{ getAttribute: () => "/assets/index-aaa.css" }];
      },
    };
    vi.stubGlobal("document", fakeDoc);
    (window as unknown as Record<string, unknown>).location = {
      origin: "http://127.0.0.1:9082",
      href: "http://127.0.0.1:9082/",
    };

    const router = await createTestRouter("/room/room-1");
    const AppForMount = {
      ...App,
      ssrRender: undefined,
      render: () => null,
    } as unknown as typeof App;

    const app = createMockRenderer().createApp({ render: () => h(AppForMount) });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(router);
    app.use(createAppI18n("zh-CN"));
    app.mount({ tag: "root", props: {}, parent: null, children: [] });

    try {
      const softRefresh = (
        window as Window & { __confluaSoftRefresh?: () => Promise<"soft" | "reload"> }
      ).__confluaSoftRefresh;
      expect(typeof softRefresh).toBe("function");

      // 1. Unchanged entry assets -> resets stores in-place, notifies Android ready, returns "soft"
      const genBefore = activity.generation;
      notifyAppReadySpy.mockClear();
      expect(await softRefresh!()).toBe("soft");
      expect(activity.generation).toBe(genBefore + 1);
      expect(notifyAppReadySpy).toHaveBeenCalledTimes(1);

      // 2. Entry assets changed -> skips store reset and returns "reload" for native hard reload
      remoteHtml = nextHtml;
      const genAfterSoft = activity.generation;
      notifyAppReadySpy.mockClear();
      expect(await softRefresh!()).toBe("reload");
      expect(activity.generation).toBe(genAfterSoft);
      expect(notifyAppReadySpy).not.toHaveBeenCalled();
    } finally {
      app.unmount();
    }
    expect(
      (window as Window & { __confluaSoftRefresh?: unknown }).__confluaSoftRefresh,
    ).toBeUndefined();
  });
});
