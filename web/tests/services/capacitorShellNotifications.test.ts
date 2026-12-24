import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  ANDROID_NOTIFICATION_PERMISSION_EVENT,
  canUseAndroidNotifications,
  getAndroidNotificationPermission,
  initAndroidAlertBridge,
  isAndroidBackgroundKeepAliveEnabled,
  postAndroidMessageNotification,
  registerAndroidTargetNavigationHandler,
  requestAndroidNotificationPermission,
  sanitizeAndroidTargetPath,
  setAndroidBackgroundKeepAlive,
} from "@/services/capacitorShellNotifications";
import {
  publishUnreadSummary,
  resetMessageAlertsForTest,
  subscribeIncomingAlerts,
  notifyIncomingAgentMessage,
  useAlertPreferences,
  type IncomingAlertPayload,
} from "@/services/messageAlerts";

function createFakeWindow(bridge?: Record<string, unknown>) {
  const listeners = new Map<string, Set<(event: Event) => void>>();
  const localValues = new Map<string, string>();
  const win = {
    __confluaAndroidShell: bridge,
    localStorage: {
      getItem: (k: string) => localValues.get(k) ?? null,
      setItem: (k: string, v: string) => void localValues.set(k, v),
      removeItem: (k: string) => void localValues.delete(k),
      clear: () => localValues.clear(),
    },
    addEventListener(type: string, fn: (event: Event) => void) {
      let set = listeners.get(type);
      if (!set) {
        set = new Set();
        listeners.set(type, set);
      }
      set.add(fn);
    },
    removeEventListener(type: string, fn: (event: Event) => void) {
      listeners.get(type)?.delete(fn);
    },
    dispatchCustomEvent(type: string, detail: unknown) {
      for (const fn of Array.from(listeners.get(type) ?? [])) {
        fn({ detail } as CustomEvent<unknown>);
      }
    },
    listenerCount(type: string) {
      return listeners.get(type)?.size ?? 0;
    },
  };
  return win as unknown as Window & typeof win;
}

function makePayload(overrides: Partial<IncomingAlertPayload> = {}): IncomingAlertPayload {
  return {
    roomId: "room-1",
    roomName: "Conflua",
    channelId: "ch-1",
    channelName: "general",
    seq: 42,
    messageId: "msg-42",
    senderName: "Codex",
    preview: "Task finished cleanly",
    mentionsUser: true,
    createdAt: "2026-12-17T09:00:00Z",
    ...overrides,
  };
}

describe("capacitorShellNotifications", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    resetMessageAlertsForTest();
  });

  afterEach(() => {
    resetMessageAlertsForTest();
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("checks notification availability and permission states cleanly", () => {
    vi.stubGlobal("window", createFakeWindow());
    expect(canUseAndroidNotifications()).toBe(false);
    expect(getAndroidNotificationPermission()).toBe("unsupported");

    const bridge = {
      getNotificationPermissionState: vi.fn().mockReturnValue("prompt"),
      notifyIncomingMessage: vi.fn().mockReturnValue(true),
      isBackgroundKeepAliveEnabled: vi.fn().mockReturnValue(false),
      setBackgroundKeepAlive: vi.fn((enabled: boolean) => enabled),
    };
    vi.stubGlobal("window", createFakeWindow(bridge));
    expect(canUseAndroidNotifications()).toBe(true);
    expect(getAndroidNotificationPermission()).toBe("prompt");

    bridge.getNotificationPermissionState.mockReturnValueOnce("unexpected");
    expect(getAndroidNotificationPermission()).toBe("unsupported");

    expect(isAndroidBackgroundKeepAliveEnabled()).toBe(false);
    expect(setAndroidBackgroundKeepAlive(true)).toBe(true);
    expect(bridge.setBackgroundKeepAlive).toHaveBeenCalledWith(true);

    // Desktop shell disables Android bridge even if __confluaAndroidShell exists
    vi.stubGlobal("window", {
      ...createFakeWindow(bridge),
      __confluaDesktopShell: { kind: "tauri", apiVersion: 1 },
    });
    expect(canUseAndroidNotifications()).toBe(false);
  });

  it("handles synchronous, pending event, and 15s timeout fallback in requestAndroidNotificationPermission", async () => {
    const bridge = {
      getNotificationPermissionState: vi.fn().mockReturnValue("prompt"),
      requestNotificationPermission: vi.fn(),
      notifyIncomingMessage: vi.fn().mockReturnValue(true),
    };
    const win = createFakeWindow(bridge);
    vi.stubGlobal("window", win);

    // Immediate non-pending grant
    bridge.requestNotificationPermission.mockReturnValueOnce(
      JSON.stringify({ ok: true, permission: "granted", pending: false }),
    );
    await expect(requestAndroidNotificationPermission()).resolves.toBe("granted");

    // Pending async permission dialog resolved via window event
    bridge.requestNotificationPermission.mockReturnValueOnce(
      JSON.stringify({ ok: true, permission: "prompt", pending: true }),
    );
    const pendingPromise = requestAndroidNotificationPermission();
    expect(win.listenerCount(ANDROID_NOTIFICATION_PERMISSION_EVENT)).toBe(1);
    win.dispatchCustomEvent(ANDROID_NOTIFICATION_PERMISSION_EVENT, { permission: "granted" });
    await expect(pendingPromise).resolves.toBe("granted");
    expect(win.listenerCount(ANDROID_NOTIFICATION_PERMISSION_EVENT)).toBe(0);

    // Timeout fallback after 15s reads current state and cleans up listener
    bridge.requestNotificationPermission.mockReturnValueOnce(
      JSON.stringify({ ok: true, permission: "prompt", pending: true }),
    );
    bridge.getNotificationPermissionState.mockReturnValue("denied");
    const timeoutPromise = requestAndroidNotificationPermission();
    expect(win.listenerCount(ANDROID_NOTIFICATION_PERMISSION_EVENT)).toBe(1);
    vi.advanceTimersByTime(15_000);
    await expect(timeoutPromise).resolves.toBe("denied");
    expect(win.listenerCount(ANDROID_NOTIFICATION_PERMISSION_EVENT)).toBe(0);
  });

  it("forwards incoming alerts to Android bridge only when desktopNotification is enabled and truncates preview <= 240", () => {
    const notifyIncomingMessage = vi.fn().mockReturnValue(true);
    const bridge = {
      getShellInfo: () =>
        JSON.stringify({
          apiVersion: 1,
          platform: "android",
          appVersion: "1.0.0",
          deviceLabel: "Pixel",
          activeDeviceId: "dev-1",
          activeEndpointId: "ep-1",
          devices: [],
          deviceCount: 1,
          canScanQr: true,
        }),
      getNotificationPermissionState: () => "granted",
      notifyIncomingMessage,
    };
    vi.stubGlobal("window", createFakeWindow(bridge));

    const stopBridge = initAndroidAlertBridge();
    const { setDesktopNotification, setScope } = useAlertPreferences();
    setScope("all");

    // Disabled by default -> does not post to Android
    notifyIncomingAgentMessage(makePayload({ messageId: "m-1" }), {
      isAppVisible: false,
      isViewingChannel: false,
    });
    expect(notifyIncomingMessage).not.toHaveBeenCalled();

    // Enabled -> posts structured JSON with activeDeviceId and <= 240 preview
    setDesktopNotification(true);
    const longPreview = "X".repeat(300);
    notifyIncomingAgentMessage(makePayload({ messageId: "m-2", preview: longPreview }), {
      isAppVisible: false,
      isViewingChannel: false,
    });
    expect(notifyIncomingMessage).toHaveBeenCalledTimes(1);
    const parsedWire = JSON.parse(notifyIncomingMessage.mock.calls[0]![0] as string) as Record<
      string,
      unknown
    >;
    expect(parsedWire).toEqual({
      deviceId: "dev-1",
      roomId: "room-1",
      roomName: "Conflua",
      channelId: "ch-1",
      channelName: "general",
      seq: 42,
      messageId: "m-2",
      senderName: "Codex",
      preview: "X".repeat(240),
    });

    // Direct helper works cleanly
    expect(postAndroidMessageNotification(makePayload({ messageId: "m-3" }))).toBe(true);
    expect(notifyIncomingMessage).toHaveBeenCalledTimes(2);

    stopBridge();
    const noopSub = subscribeIncomingAlerts(() => undefined);
    publishUnreadSummary({ hasUnread: false, unreadRoomCount: 0, unreadChannelCount: 0 });
    noopSub();
  });

  it("sanitizes deep-link target paths strictly and registers window.__confluaNavigateTargetPath", () => {
    expect(sanitizeAndroidTargetPath("/channel/ch_1")).toBe("/channel/ch_1");
    expect(sanitizeAndroidTargetPath(" /channel/ch-1?seq=42 ")).toBe("/channel/ch-1?seq=42");
    expect(sanitizeAndroidTargetPath("/room/room-1")).toBe("/room/room-1");
    expect(sanitizeAndroidTargetPath("/room/room_1?repo=owner%2Fconflua")).toBe(
      "/room/room_1?repo=owner%2Fconflua",
    );

    for (const bad of [
      "",
      "channel/ch-1",
      "/preferences",
      "/channel/ch-1/extra",
      "/channel/ch-1?seq=0",
      "/channel/ch-1?seq=abc",
      "/channel/ch-1?seq=12&foo=bar",
      "/channel/ch-1#hash",
      "/channel/../secret",
      "//evil.com/channel/ch-1",
      "https://evil.com/channel/ch-1",
      "/channel/ch-1\n",
      "/room/room-1?foo=bar",
      "/room/room-1?repo=",
      "/room/room-1?repo=../secret",
    ]) {
      expect(sanitizeAndroidTargetPath(bad)).toBeNull();
    }

    const win = createFakeWindow();
    vi.stubGlobal("window", win);
    const navigated: string[] = [];
    const cleanup = registerAndroidTargetNavigationHandler((safePath) => {
      navigated.push(safePath);
      return true;
    });

    expect(win.__confluaNavigateTargetPath?.("/channel/ch_9?seq=18")).toBe(true);
    expect(win.__confluaNavigateTargetPath?.("https://evil.com")).toBe(false);
    expect(navigated).toEqual(["/channel/ch_9?seq=18"]);

    cleanup();
    expect(win.__confluaNavigateTargetPath).toBeUndefined();
  });
});
