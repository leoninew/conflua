import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { clientCacheKey } from "@/services/cacheKeys";
import {
  getNotificationPermission,
  isDesktopNotificationSupported,
  notifyIncomingAgentMessage,
  playAlertChime,
  publishUnreadSummary,
  requestNotificationPermission,
  resetMessageAlertsForTest,
  subscribeIncomingAlerts,
  subscribeUnreadSummary,
  unlockAlertAudio,
  useAlertPreferences,
  type IncomingAlertPayload,
} from "@/services/messageAlerts";

let androidShellMock = false;

vi.mock("@/services/capacitorShell", () => ({
  isAndroidShell: () => androidShellMock,
}));

function memoryStorage(): Storage {
  const values = new Map<string, string>();
  return {
    get length() {
      return values.size;
    },
    key: (index) => [...values.keys()][index] ?? null,
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => void values.set(key, value),
    removeItem: (key) => void values.delete(key),
    clear: () => values.clear(),
  };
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
    preview: "Build completed",
    mentionsUser: true,
    createdAt: "2026-12-17T08:00:00Z",
    ...overrides,
  };
}

describe("messageAlerts", () => {
  let local: Storage;
  let focusSpy: ReturnType<typeof vi.fn>;

  beforeEach(() => {
    androidShellMock = false;
    resetMessageAlertsForTest();
    local = memoryStorage();
    focusSpy = vi.fn();
    vi.stubGlobal("window", {
      localStorage: local,
      focus: focusSpy,
    });
  });

  afterEach(() => {
    resetMessageAlertsForTest();
    vi.unstubAllGlobals();
  });

  it("loads defaults, falls back safely on corrupt storage, and persists preference updates", () => {
    local.setItem(clientCacheKey("message-alerts"), '{"desktopNotification":"yes","scope":"bad"}');
    const { preferences, setDesktopNotification, setSound, setScope } = useAlertPreferences();
    expect(preferences.value).toEqual({
      desktopNotification: false,
      sound: false,
      scope: "mentions",
    });

    setDesktopNotification(true);
    setSound(true);
    setScope("all");

    expect(preferences.value).toEqual({
      desktopNotification: true,
      sound: true,
      scope: "all",
    });
    expect(JSON.parse(local.getItem(clientCacheKey("message-alerts"))!)).toEqual({
      desktopNotification: true,
      sound: true,
      scope: "all",
    });
  });

  it("checks desktop Notification support and permissions, including Android shell exclusion", async () => {
    expect(isDesktopNotificationSupported()).toBe(false);
    expect(getNotificationPermission()).toBe("unsupported");
    expect(await requestNotificationPermission()).toBe("unsupported");

    const requestPermission = vi.fn(async () => "granted" as NotificationPermission);
    class FakeNotification {
      static permission: NotificationPermission = "default";
      static requestPermission = requestPermission;
      onclick: ((event: Event) => unknown) | null = null;
      close = vi.fn();
      constructor(
        public title: string,
        public options?: NotificationOptions,
      ) {}
    }
    vi.stubGlobal("Notification", FakeNotification);

    expect(isDesktopNotificationSupported()).toBe(true);
    expect(getNotificationPermission()).toBe("default");
    expect(await requestNotificationPermission()).toBe("granted");
    expect(requestPermission).toHaveBeenCalledTimes(1);

    androidShellMock = true;
    expect(isDesktopNotificationSupported()).toBe(false);
    expect(getNotificationPermission()).toBe("unsupported");
    expect(await requestNotificationPermission()).toBe("unsupported");
  });

  it("plays gentle Web Audio chime cleanly and no-ops without AudioContext", () => {
    expect(() => unlockAlertAudio()).not.toThrow();
    expect(() => playAlertChime()).not.toThrow();

    const startSpy = vi.fn();
    const stopSpy = vi.fn();
    const resumeSpy = vi.fn(async () => undefined);
    const closeSpy = vi.fn(async () => undefined);
    class FakeAudioContext {
      state: AudioContextState = "suspended";
      currentTime = 1.5;
      destination = {};
      resume = resumeSpy;
      close = closeSpy;
      createOscillator() {
        return {
          type: "sine",
          frequency: { setValueAtTime: vi.fn() },
          connect: vi.fn(),
          start: startSpy,
          stop: stopSpy,
        };
      }
      createGain() {
        return {
          gain: {
            setValueAtTime: vi.fn(),
            exponentialRampToValueAtTime: vi.fn(),
          },
          connect: vi.fn(),
        };
      }
    }
    vi.stubGlobal("AudioContext", FakeAudioContext);

    unlockAlertAudio();
    expect(resumeSpy).toHaveBeenCalledTimes(1);

    playAlertChime();
    expect(startSpy).toHaveBeenCalledTimes(2);
    expect(stopSpy).toHaveBeenCalledTimes(2);

    resetMessageAlertsForTest();
    expect(closeSpy).toHaveBeenCalledTimes(1);
  });

  it("deduplicates by messageId (cap 200), filters by scope, broadcasts to subscribers, and respects focus/viewing", () => {
    const notifications: Array<{
      title: string;
      options?: NotificationOptions;
      onclick: ((event: Event) => unknown) | null;
      close: ReturnType<typeof vi.fn>;
    }> = [];
    class FakeNotification {
      static permission: NotificationPermission = "granted";
      static requestPermission = vi.fn(async () => "granted" as NotificationPermission);
      onclick: ((event: Event) => unknown) | null = null;
      close = vi.fn();
      constructor(
        public title: string,
        public options?: NotificationOptions,
      ) {
        notifications.push(this);
      }
    }
    const startSpy = vi.fn();
    class FakeAudioContext {
      state: AudioContextState = "running";
      currentTime = 0;
      destination = {};
      close = vi.fn(async () => undefined);
      createOscillator() {
        return {
          type: "sine",
          frequency: { setValueAtTime: vi.fn() },
          connect: vi.fn(),
          start: startSpy,
          stop: vi.fn(),
        };
      }
      createGain() {
        return {
          gain: {
            setValueAtTime: vi.fn(),
            exponentialRampToValueAtTime: vi.fn(),
          },
          connect: vi.fn(),
        };
      }
    }
    vi.stubGlobal("Notification", FakeNotification);
    vi.stubGlobal("AudioContext", FakeAudioContext);

    const { setDesktopNotification, setSound, setScope } = useAlertPreferences();
    setDesktopNotification(true);
    setSound(true);

    const receivedAlerts: IncomingAlertPayload[] = [];
    const unsubscribeAlert = subscribeIncomingAlerts((payload) => receivedAlerts.push(payload));

    // Mentions scope drops non-mention message
    notifyIncomingAgentMessage(makePayload({ messageId: "m-non-mention", mentionsUser: false }), {
      isAppVisible: false,
      isViewingChannel: false,
    });
    expect(receivedAlerts).toHaveLength(0);
    expect(notifications).toHaveLength(0);
    expect(startSpy).not.toHaveBeenCalled();

    // Foreground & viewing same channel still broadcasts on bus, but suppresses desktop Notification & sound
    notifyIncomingAgentMessage(makePayload({ messageId: "m-foreground" }), {
      isAppVisible: true,
      isViewingChannel: true,
    });
    expect(receivedAlerts.map((item) => item.messageId)).toEqual(["m-foreground"]);
    expect(notifications).toHaveLength(0);
    expect(startSpy).not.toHaveBeenCalled();

    // Background triggers Notification + sound + onclick navigation
    const onNavigate = vi.fn();
    notifyIncomingAgentMessage(makePayload({ messageId: "m-bg", seq: 99, channelId: "ch-9" }), {
      isAppVisible: false,
      isViewingChannel: true,
      onNavigate,
      formatTitle: (p) => `${p.senderName} @ ${p.roomName}`,
    });
    expect(notifications).toHaveLength(1);
    expect(notifications[0]!.title).toBe("Codex @ Conflua");
    expect(notifications[0]!.options).toEqual({
      body: "Build completed",
      tag: "conflua:ch-9",
    });
    expect(startSpy).toHaveBeenCalledTimes(2);

    notifications[0]!.onclick?.({} as Event);
    expect(focusSpy).toHaveBeenCalledTimes(1);
    expect(onNavigate).toHaveBeenCalledWith("ch-9", 99);
    expect(notifications[0]!.close).toHaveBeenCalledTimes(1);

    // Duplicate messageId is ignored
    notifyIncomingAgentMessage(makePayload({ messageId: "m-bg" }), {
      isAppVisible: false,
      isViewingChannel: false,
    });
    expect(notifications).toHaveLength(1);

    // Scope "all" accepts non-mentioned messages; document.hasFocus() === false triggers even when isAppVisible: true
    setScope("all");
    vi.stubGlobal("document", {
      visibilityState: "visible",
      hasFocus: () => false,
    });
    notifyIncomingAgentMessage(makePayload({ messageId: "m-all-unfocused", mentionsUser: false }), {
      isAppVisible: true,
      isViewingChannel: true,
    });
    expect(notifications).toHaveLength(2);

    // LRU cap of 200 evicts oldest messageId after 200 newer distinct messages
    for (let i = 0; i < 200; i += 1) {
      notifyIncomingAgentMessage(makePayload({ messageId: `lru-${i}`, mentionsUser: true }), {
        isAppVisible: true,
        isViewingChannel: true,
      });
    }
    const beforeEvictCount = receivedAlerts.length;
    notifyIncomingAgentMessage(makePayload({ messageId: "m-bg" }), {
      isAppVisible: true,
      isViewingChannel: true,
    });
    expect(receivedAlerts.length).toBe(beforeEvictCount + 1);

    unsubscribeAlert();
  });

  it("delegates permission checks/requests to Android native bridge and skips browser Notification on Android shell", async () => {
    androidShellMock = true;
    const browserNotifications: unknown[] = [];
    class FakeNotification {
      static permission: NotificationPermission = "granted";
      static requestPermission = vi.fn(async () => "granted" as NotificationPermission);
      constructor() {
        browserNotifications.push(this);
      }
    }
    const getNotificationPermissionState = vi.fn().mockReturnValue("prompt");
    const requestNotificationPermissionMock = vi
      .fn()
      .mockReturnValue(JSON.stringify({ ok: true, permission: "granted", pending: false }));
    const notifyIncomingMessage = vi.fn().mockReturnValue(true);

    vi.stubGlobal("Notification", FakeNotification);
    vi.stubGlobal("window", {
      localStorage: local,
      focus: focusSpy,
      __confluaAndroidShell: {
        getNotificationPermissionState,
        requestNotificationPermission: requestNotificationPermissionMock,
        notifyIncomingMessage,
      },
    });

    expect(isDesktopNotificationSupported()).toBe(true);
    expect(getNotificationPermission()).toBe("default");
    await expect(requestNotificationPermission()).resolves.toBe("granted");

    getNotificationPermissionState.mockReturnValue("granted");
    expect(getNotificationPermission()).toBe("granted");

    const { setDesktopNotification } = useAlertPreferences();
    setDesktopNotification(true);

    const busEvents: IncomingAlertPayload[] = [];
    const unsubscribe = subscribeIncomingAlerts((p) => busEvents.push(p));

    notifyIncomingAgentMessage(makePayload({ messageId: "android-msg-1" }), {
      isAppVisible: false,
      isViewingChannel: false,
    });
    expect(busEvents.map((item) => item.messageId)).toEqual(["android-msg-1"]);
    expect(browserNotifications).toHaveLength(0);
    unsubscribe();
  });

  it("publishes unread summaries to active subscribers", () => {
    const summaries: Array<{
      hasUnread: boolean;
      unreadRoomCount: number;
      unreadChannelCount: number;
    }> = [];
    const unsubscribe = subscribeUnreadSummary((summary) => summaries.push(summary));

    publishUnreadSummary({ hasUnread: true, unreadRoomCount: 2, unreadChannelCount: 3 });
    expect(summaries).toEqual([{ hasUnread: true, unreadRoomCount: 2, unreadChannelCount: 3 }]);

    unsubscribe();
    publishUnreadSummary({ hasUnread: false, unreadRoomCount: 0, unreadChannelCount: 0 });
    expect(summaries).toHaveLength(1);
  });
});
