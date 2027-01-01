import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { nextTick, ref } from "vue";

import {
  computeUnreadSummary,
  executeSoftRefresh,
  resolveActiveTitleRoomName,
  resolveGlobalNetworkBannerKind,
  resolveRouteRoomId,
  shouldShowGlobalNetworkBanner,
  shouldWakeActivityOnRouteChange,
} from "@/services/appShellLogic";
import { appCacheKey } from "@/services/cacheKeys";
import { registerAndroidTargetNavigationHandler } from "@/services/capacitorShell";
import { useDocumentTitle } from "@/services/documentTitle";
import {
  publishUnreadSummary,
  resetMessageAlertsForTest,
  subscribeUnreadSummary,
  type UnreadSummary,
} from "@/services/messageAlerts";
import {
  onNetworkReconnect,
  resetNetworkStatusForTest,
  useNetworkStatus,
} from "@/services/networkStatus";
import { resetRemoteContextForTest } from "@/services/remoteContext";
import { useNavigationActivity } from "@/stores/navigationActivity";
import { resetInstanceStores } from "@/stores/remoteSession";

describe("App shell title, offline banner, unread bus, route wake, and soft refresh logic", () => {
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
    });

    resetRemoteContextForTest();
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

  it("resolves document.title across room, channel, preferred room, and secondary routes with unread indicator", async () => {
    const rooms = [
      { id: "room-1", name: "Conflua" },
      { id: "room-2", name: "Orbit" },
    ];
    const channelsByRoom: Record<string, Set<string>> = {
      "room-1": new Set(["chan-1"]),
      "room-2": new Set(["chan-2b"]),
    };
    const hasChannel = (roomId: string, channelId: string) =>
      Boolean(channelsByRoom[roomId]?.has(channelId));

    const routeName = ref<string>("room-entry");
    const roomIdParam = ref<string | undefined>("room-1");
    const channelIdParam = ref<string | undefined>(undefined);
    const isSecondary = ref(false);
    const hasUnread = ref(false);

    const stop = useDocumentTitle(() => ({
      pageTitle: isSecondary.value ? "设置" : undefined,
      roomName: isSecondary.value
        ? undefined
        : resolveActiveTitleRoomName({
            canRunWorkspaceSession: true,
            routeName: routeName.value,
            roomIdParam: roomIdParam.value,
            channelIdParam: channelIdParam.value,
            rooms,
            hasChannel,
            preferredRoomId: "room-1",
          }),
      hasUnread: hasUnread.value,
    }));

    try {
      // 1. Active room route
      expect(documentTitle).toBe("Conflua · Conflua");

      // 2. Channel route resolves owning room ("Orbit")
      routeName.value = "channel";
      roomIdParam.value = undefined;
      channelIdParam.value = "chan-2b";
      await nextTick();
      expect(documentTitle).toBe("Orbit · Conflua");

      // 3. Root route falls back to preferredRoomId ("room-1" -> "Conflua")
      routeName.value = "room";
      channelIdParam.value = undefined;
      await nextTick();
      expect(documentTitle).toBe("Conflua · Conflua");

      // 4. Unread messages add "(•) " prefix
      hasUnread.value = true;
      await nextTick();
      expect(documentTitle).toBe("(•) Conflua · Conflua");

      // 5. Secondary page shows pageTitle with unread prefix
      routeName.value = "preferences";
      isSecondary.value = true;
      await nextTick();
      expect(documentTitle).toBe("(•) 设置 · Conflua");

      // 6. Clearing unread removes "(•) " prefix
      hasUnread.value = false;
      await nextTick();
      expect(documentTitle).toBe("设置 · Conflua");
    } finally {
      stop();
    }
  });

  it("computes and publishes unread summary updates and wakes navigationActivity on reconnect", () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const activity = useNavigationActivity(pinia);
    const wakeSpy = vi.spyOn(activity, "wake");

    const summaries: UnreadSummary[] = [];
    const unsubscribeSummary = subscribeUnreadSummary((summary) => {
      summaries.push(summary);
    });
    const stopReconnect = onNetworkReconnect(() => {
      activity.wake({ minIntervalMs: 0 });
    });

    try {
      publishUnreadSummary(computeUnreadSummary(activity.unread));
      expect(summaries.at(-1)).toEqual({
        hasUnread: false,
        unreadRoomCount: 0,
        unreadChannelCount: 0,
      });

      activity.apply([
        { roomId: "room-1", channelId: "c1", latestSeq: 2 },
        { roomId: "room-1", channelId: "c2", latestSeq: 4 },
        { roomId: "room-2", channelId: "c3", latestSeq: 1 },
      ]);
      publishUnreadSummary(computeUnreadSummary(activity.unread));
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

      // Unregistering stops subsequent reconnect wakes
      stopReconnect();
      navigatorOnline = false;
      dispatchWindowEvent("offline");
      navigatorOnline = true;
      dispatchWindowEvent("online");
      expect(wakeSpy).toHaveBeenCalledTimes(1);
    } finally {
      stopReconnect();
      unsubscribeSummary();
    }
  });

  it("shows global offline and 2.5s reconnected banner only outside active room navigation", () => {
    const network = useNetworkStatus();

    navigatorOnline = false;
    dispatchWindowEvent("offline");
    const offlineKind = resolveGlobalNetworkBannerKind({
      isOnline: network.isOnline.value,
      reconnectedRecently: network.reconnectedRecently.value,
    });
    expect(offlineKind).toBe("offline");
    // Hidden on active workspace navigation
    expect(
      shouldShowGlobalNetworkBanner({
        showRoomNavigation: true,
        isSecondaryHeader: false,
        bannerKind: offlineKind,
      }),
    ).toBe(false);
    // Visible on secondary pages (e.g. /preferences)
    expect(
      shouldShowGlobalNetworkBanner({
        showRoomNavigation: false,
        isSecondaryHeader: true,
        bannerKind: offlineKind,
      }),
    ).toBe(true);

    // Reconnecting online shows reconnected banner for 2.5s, then settles to null
    navigatorOnline = true;
    dispatchWindowEvent("online");
    const reconnectedKind = resolveGlobalNetworkBannerKind({
      isOnline: network.isOnline.value,
      reconnectedRecently: network.reconnectedRecently.value,
    });
    expect(reconnectedKind).toBe("reconnected");
    expect(
      shouldShowGlobalNetworkBanner({
        showRoomNavigation: false,
        isSecondaryHeader: true,
        bannerKind: reconnectedKind,
      }),
    ).toBe(true);

    vi.advanceTimersByTime(2500);
    const settledKind = resolveGlobalNetworkBannerKind({
      isOnline: network.isOnline.value,
      reconnectedRecently: network.reconnectedRecently.value,
    });
    expect(settledKind).toBeNull();
    expect(
      shouldShowGlobalNetworkBanner({
        showRoomNavigation: false,
        isSecondaryHeader: true,
        bannerKind: settledKind,
      }),
    ).toBe(false);
  });

  it("registers window.__confluaNavigateTargetPath for allowlisted Android routes and cleans up", () => {
    const pushSpy = vi.fn();
    const unregister = registerAndroidTargetNavigationHandler((safePath) => {
      pushSpy(safePath);
      return true;
    });

    try {
      expect(typeof window.__confluaNavigateTargetPath).toBe("function");
      expect(window.__confluaNavigateTargetPath?.("/channel/ch-12?seq=88")).toBe(true);
      expect(pushSpy).toHaveBeenCalledWith("/channel/ch-12?seq=88");

      expect(window.__confluaNavigateTargetPath?.("https://evil.example/channel/ch-12")).toBe(
        false,
      );
      expect(pushSpy).toHaveBeenCalledTimes(1);
    } finally {
      unregister();
    }

    expect(window.__confluaNavigateTargetPath).toBeUndefined();
  });

  it("skips duplicate activity wake on same-room channel switches and bumps activity generation on store reset", () => {
    const rooms = [{ id: "room-1" }, { id: "room-2" }];
    const channelsByRoom: Record<string, Set<string>> = {
      "room-1": new Set(["ch-1", "ch-2"]),
      "room-2": new Set(["ch-3"]),
    };
    const hasChannel = (roomId: string, channelId: string) =>
      Boolean(channelsByRoom[roomId]?.has(channelId));

    const room1FromCh1 = resolveRouteRoomId({
      routeName: "channel",
      channelIdParam: "ch-1",
      rooms,
      hasChannel,
    });
    const room1FromCh2 = resolveRouteRoomId({
      routeName: "channel",
      channelIdParam: "ch-2",
      rooms,
      hasChannel,
    });
    const room2FromCh3 = resolveRouteRoomId({
      routeName: "channel",
      channelIdParam: "ch-3",
      rooms,
      hasChannel,
    });
    expect(room1FromCh1).toBe("room-1");
    expect(room1FromCh2).toBe("room-1");
    expect(room2FromCh3).toBe("room-2");

    // Same-room channel switch -> skip wake
    expect(
      shouldWakeActivityOnRouteChange({
        routeName: "channel",
        prevRoomId: room1FromCh1,
        nextRoomId: room1FromCh2,
        canRunWorkspaceSession: true,
      }),
    ).toBe(false);

    // Cross-room channel switch -> wake
    expect(
      shouldWakeActivityOnRouteChange({
        routeName: "channel",
        prevRoomId: room1FromCh2,
        nextRoomId: room2FromCh3,
        canRunWorkspaceSession: true,
      }),
    ).toBe(true);

    // Room entry routes manage their own loading -> skip wake
    expect(
      shouldWakeActivityOnRouteChange({
        routeName: "room-entry",
        prevRoomId: "room-1",
        nextRoomId: "room-2",
        canRunWorkspaceSession: true,
      }),
    ).toBe(false);

    // Same-device store reset increments generation so subscribers re-subscribe
    const pinia = createPinia();
    setActivePinia(pinia);
    const activity = useNavigationActivity(pinia);
    const genBefore = activity.generation;
    resetInstanceStores(pinia);
    expect(activity.generation).toBe(genBefore + 1);
  });

  it("performs in-place soft refresh when entry assets are unchanged and falls back to reload when assets change or switching", async () => {
    const resetStores = vi.fn();
    const bumpNonce = vi.fn();
    const notifyReady = vi.fn();

    expect(
      await executeSoftRefresh({
        switching: false,
        checkAssetsChanged: async () => false,
        resetStores,
        bumpNonce,
        waitNextTick: async () => undefined,
        notifyReady,
      }),
    ).toBe("soft");
    expect(resetStores).toHaveBeenCalledTimes(1);
    expect(bumpNonce).toHaveBeenCalledTimes(1);
    expect(notifyReady).toHaveBeenCalledTimes(1);

    resetStores.mockClear();
    bumpNonce.mockClear();
    notifyReady.mockClear();
    expect(
      await executeSoftRefresh({
        switching: false,
        checkAssetsChanged: async () => true,
        resetStores,
        bumpNonce,
        waitNextTick: async () => undefined,
        notifyReady,
      }),
    ).toBe("reload");
    expect(resetStores).not.toHaveBeenCalled();
    expect(bumpNonce).not.toHaveBeenCalled();
    expect(notifyReady).not.toHaveBeenCalled();

    const checkAssetsChanged = vi.fn(async () => false);
    expect(
      await executeSoftRefresh({
        switching: true,
        checkAssetsChanged,
        resetStores,
        bumpNonce,
        waitNextTick: async () => undefined,
        notifyReady,
      }),
    ).toBe("reload");
    expect(checkAssetsChanged).not.toHaveBeenCalled();
  });
});
