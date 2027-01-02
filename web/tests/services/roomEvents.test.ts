import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ApiClientError } from "@/services/api";
import {
  enableRemoteMode,
  activePeer,
  selectDesktopPeer,
  enableLanMode,
  onRemoteRevoked,
  resetRemoteContextForTest,
} from "@/services/remoteContext";
import { fetchRoomEvents } from "@/services/roomApi";
import { subscribeRoomEvents } from "@/services/roomEvents";
import { desktopPeer } from "../fixtures/desktopPeer";

vi.mock("@/services/roomApi", () => ({
  fetchRoomEvents: vi.fn(),
}));

class FakeWebSocket {
  static readonly CONNECTING = 0;
  static readonly OPEN = 1;
  static readonly CLOSING = 2;
  static readonly CLOSED = 3;
  static instances: FakeWebSocket[] = [];
  onopen: (() => void) | null = null;
  onmessage: ((event: MessageEvent<string>) => void) | null = null;
  onclose: ((event: CloseEvent) => void) | null = null;
  onerror: (() => void) | null = null;
  readyState = FakeWebSocket.OPEN;
  closed = false;

  constructor(readonly url: URL) {
    FakeWebSocket.instances.push(this);
  }

  close(): void {
    this.closed = true;
    this.readyState = FakeWebSocket.CLOSED;
  }
}

class FakeWindow extends EventTarget {
  location = { href: "https://gate.example/channel/ch-1?device=pc-home-01" };
  localStorage = {
    getItem: () => null,
    setItem: () => {},
    removeItem: () => {},
  };
}

class FakeDocument extends EventTarget {
  visibilityState: "visible" | "hidden" = "visible";
}

describe("roomEvents remote mode & revocation", () => {
  let fakeWindow: FakeWindow;
  let fakeDocument: FakeDocument;

  beforeEach(() => {
    FakeWebSocket.instances = [];
    resetRemoteContextForTest();
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-12-06T00:00:00.000Z"));
    fakeWindow = new FakeWindow();
    fakeDocument = new FakeDocument();
    vi.stubGlobal("WebSocket", FakeWebSocket);
    vi.stubGlobal("window", fakeWindow);
    vi.stubGlobal("document", fakeDocument);
  });

  afterEach(() => {
    resetRemoteContextForTest();
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.resetAllMocks();
  });

  it("connects directly with the supplied cursor and only adds ?device= in remote mode", async () => {
    const stopLocal = subscribeRoomEvents("room-1", 5, async () => {}, undefined, "ch-1");
    await vi.advanceTimersByTimeAsync(0);
    expect(FakeWebSocket.instances[0].url.toString()).toBe(
      "wss://gate.example/api/channel/ch-1/event/stream?after_event_id=5",
    );
    stopLocal();

    enableRemoteMode("pc-home-01");
    const stopRemote = subscribeRoomEvents("room-1", 5, async () => {}, undefined, "ch-1");
    await vi.advanceTimersByTimeAsync(0);
    expect(FakeWebSocket.instances[1].url.toString()).toBe(
      "wss://gate.example/api/channel/ch-1/event/stream?after_event_id=5&device=pc-home-01",
    );
    expect(fetchRoomEvents).not.toHaveBeenCalled();
    stopRemote();
  });

  it("retries an offline HTTP backfill after a WS disconnect and reconnects at the recovered cursor", async () => {
    enableRemoteMode("pc-home-01");
    const revoked = vi.fn();
    const unsubscribe = onRemoteRevoked(revoked);
    const firstPage = { events: [], nextEventId: 4, hasMore: false, resyncRequired: false };
    const backfill = { ...firstPage, nextEventId: 6, hasMore: true };
    const lastPage = { ...firstPage, nextEventId: 8 };
    const fetch = vi
      .mocked(fetchRoomEvents)
      .mockRejectedValueOnce(
        new ApiClientError("Offline", "http_error", { status: 503, code: "device_offline" }),
      )
      .mockResolvedValueOnce(backfill)
      .mockResolvedValueOnce(lastPage);
    const apply = vi.fn(async () => {});
    const status = vi.fn();
    const stop = subscribeRoomEvents("room-1", 1, apply, status, "ch-1");
    await vi.advanceTimersByTimeAsync(0);
    const initialSocket = FakeWebSocket.instances[0];
    initialSocket.onmessage?.(new MessageEvent("message", { data: JSON.stringify(firstPage) }));
    initialSocket.onclose?.({ code: 1006 } as CloseEvent);
    expect(status).toHaveBeenLastCalledWith("reconnecting");

    await vi.advanceTimersByTimeAsync(1000);
    expect(fetch).toHaveBeenCalledOnce();
    expect(FakeWebSocket.instances).toHaveLength(1);
    expect(revoked).not.toHaveBeenCalled();

    // Exponential backoff step 2 (<= 2000ms)
    await vi.advanceTimersByTimeAsync(2000);
    expect(fetch.mock.calls.map(([, cursor]) => cursor)).toEqual([4, 4, 6]);
    expect(apply.mock.calls).toEqual([[firstPage], [backfill], [lastPage]]);
    expect(FakeWebSocket.instances[1].url.toString()).toBe(
      "wss://gate.example/api/channel/ch-1/event/stream?after_event_id=8&device=pc-home-01",
    );
    stop();
    unsubscribe();
  });

  it("stops retrying when HTTP backfill reports grant_revoked", async () => {
    enableRemoteMode("pc-home-01");
    const revoked = vi.fn();
    const unsubscribe = onRemoteRevoked(revoked);
    vi.mocked(fetchRoomEvents).mockRejectedValueOnce(
      new ApiClientError("Revoked", "http_error", { status: 401, code: "grant_revoked" }),
    );
    const stop = subscribeRoomEvents("room-1", 1, async () => {}, undefined, "ch-1");
    await vi.advanceTimersByTimeAsync(0);
    FakeWebSocket.instances[0].onclose?.({ code: 1006 } as CloseEvent);

    await vi.advanceTimersByTimeAsync(1000);
    expect(revoked).toHaveBeenCalledWith("grant_revoked");

    await vi.advanceTimersByTimeAsync(5000);
    expect(fetchRoomEvents).toHaveBeenCalledOnce();
    expect(FakeWebSocket.instances).toHaveLength(1);

    stop();
    unsubscribe();
  });

  it.each([
    { code: 4401, reason: "", mode: "peer" },
    { code: 4401, reason: "", mode: "lan" },
    { code: 4401, reason: "", mode: "gate" },
    { code: 1008, reason: "grant_revoked", mode: "gate" },
  ])(
    "stops $mode immediately on WS close $code with reason '$reason'",
    async ({ mode, ...close }) => {
      if (mode === "peer") {
        fakeWindow.location.href = "http://127.0.0.1:8100/";
        selectDesktopPeer(desktopPeer());
      } else if (mode === "lan") {
        enableLanMode("pc-home-01");
      } else {
        enableRemoteMode("pc-home-01");
      }
      const revokedCodes: string[] = [];
      const unsubscribe = onRemoteRevoked((code) => revokedCodes.push(code));
      const statuses: string[] = [];
      const stop = subscribeRoomEvents(
        "room-1",
        5,
        async () => {},
        (state) => statuses.push(state),
        "ch-1",
      );
      await vi.advanceTimersByTimeAsync(0);

      FakeWebSocket.instances[0].onclose?.(close as CloseEvent);
      if (mode === "peer") {
        expect(FakeWebSocket.instances[0].url.href).toBe(
          "ws://127.0.0.1:8100/local/remote-proxy/peer%20%2F2/api/channel/ch-1/event/stream?after_event_id=5",
        );
        expect(activePeer.value?.status).toBe("revoked");
      }
      expect(FakeWebSocket.instances[0].url.searchParams.has("device")).toBe(mode === "gate");

      expect(revokedCodes).toEqual(["grant_revoked"]);
      expect(statuses).not.toContain("reconnecting");
      await vi.advanceTimersByTimeAsync(5000);
      expect(fetchRoomEvents).not.toHaveBeenCalled();
      expect(FakeWebSocket.instances).toHaveLength(1);

      stop();
      unsubscribe();
    },
  );

  it("cancels reconnect backoff at 0ms on visibility visible, pageshow persisted, or online", async () => {
    const emptyPage = { events: [], nextEventId: 5, hasMore: false, resyncRequired: false };
    vi.mocked(fetchRoomEvents).mockResolvedValue(emptyPage);
    const status = vi.fn();
    const stop = subscribeRoomEvents("room-1", 5, async () => {}, status, "ch-1");
    await vi.advanceTimersByTimeAsync(0);

    // Trigger normal 1000ms reconnect backoff
    FakeWebSocket.instances[0].onclose?.({ code: 1006 } as CloseEvent);
    expect(status).toHaveBeenLastCalledWith("reconnecting");

    // Foreground visibility restores immediately without waiting 1000ms
    fakeDocument.visibilityState = "visible";
    fakeDocument.dispatchEvent(new Event("visibilitychange"));
    await vi.advanceTimersByTimeAsync(0);
    expect(fetchRoomEvents).toHaveBeenCalledTimes(1);
    expect(FakeWebSocket.instances).toHaveLength(2);

    // Trigger backoff again and verify pageshow (persisted) reconnects at 0ms
    FakeWebSocket.instances[1].onclose?.({ code: 1006 } as CloseEvent);
    const persistedShow = new Event("pageshow") as Event & { persisted: boolean };
    persistedShow.persisted = true;
    fakeWindow.dispatchEvent(persistedShow);
    await vi.advanceTimersByTimeAsync(0);
    expect(fetchRoomEvents).toHaveBeenCalledTimes(2);
    expect(FakeWebSocket.instances).toHaveLength(3);

    // Trigger backoff again and verify online reconnects at 0ms
    FakeWebSocket.instances[2].onclose?.({ code: 1006 } as CloseEvent);
    fakeWindow.dispatchEvent(new Event("online"));
    await vi.advanceTimersByTimeAsync(0);
    expect(fetchRoomEvents).toHaveBeenCalledTimes(3);
    expect(FakeWebSocket.instances).toHaveLength(4);

    stop();
  });

  it("replaces an apparently OPEN socket after >=15000ms background dwell and ignores stale socket callbacks", async () => {
    const page = { events: [], nextEventId: 6, hasMore: false, resyncRequired: false };
    vi.mocked(fetchRoomEvents).mockResolvedValue(page);
    const status = vi.fn();
    const stop = subscribeRoomEvents("room-1", 5, async () => {}, status, "ch-1");
    await vi.advanceTimersByTimeAsync(0);

    const first = FakeWebSocket.instances[0];
    first.onopen?.();
    expect(status).toHaveBeenLastCalledWith("connected");

    // Short background hide (< 15000ms, e.g. 5000ms) keeps healthy open socket
    fakeDocument.visibilityState = "hidden";
    fakeDocument.dispatchEvent(new Event("visibilitychange"));
    await vi.advanceTimersByTimeAsync(5000);
    fakeDocument.visibilityState = "visible";
    fakeDocument.dispatchEvent(new Event("visibilitychange"));
    await vi.advanceTimersByTimeAsync(0);
    expect(FakeWebSocket.instances).toHaveLength(1);
    expect(first.closed).toBe(false);

    // Long background hide (>= 15000ms) replaces the stale socket immediately
    fakeDocument.visibilityState = "hidden";
    fakeDocument.dispatchEvent(new Event("visibilitychange"));
    await vi.advanceTimersByTimeAsync(15000);
    fakeDocument.visibilityState = "visible";
    fakeDocument.dispatchEvent(new Event("visibilitychange"));
    await vi.advanceTimersByTimeAsync(0);

    expect(first.closed).toBe(true);
    expect(fetchRoomEvents).toHaveBeenCalledTimes(1);
    expect(FakeWebSocket.instances).toHaveLength(2);

    // Ghost callbacks on the replaced socket are ignored
    const statusCountBeforeGhost = status.mock.calls.length;
    first.onopen?.();
    first.onerror?.();
    first.onclose?.({ code: 1006 } as CloseEvent);
    await vi.advanceTimersByTimeAsync(1500);
    expect(status.mock.calls.length).toBe(statusCountBeforeGhost);
    expect(FakeWebSocket.instances).toHaveLength(2);

    stop();
  });

  it("probes half-open foreground sockets after >15000ms silence and cleans up listeners on stop()", async () => {
    const emptyPage = { events: [], nextEventId: 5, hasMore: false, resyncRequired: false };
    vi.mocked(fetchRoomEvents).mockResolvedValue(emptyPage);
    const stop = subscribeRoomEvents("room-1", 5, async () => {}, undefined, "ch-1");
    await vi.advanceTimersByTimeAsync(0);

    const first = FakeWebSocket.instances[0];
    first.onopen?.();

    // Heartbeat message at 10s keeps the connection alive past 15s
    await vi.advanceTimersByTimeAsync(10000);
    first.onmessage?.(new MessageEvent("message", { data: JSON.stringify(emptyPage) }));
    await vi.advanceTimersByTimeAsync(10000);
    expect(FakeWebSocket.instances).toHaveLength(1);

    // Silence exceeding >15000ms triggers watchdog replacement on next 3s check
    await vi.advanceTimersByTimeAsync(9000);
    expect(first.closed).toBe(true);
    expect(fetchRoomEvents).toHaveBeenCalledTimes(1);
    expect(FakeWebSocket.instances).toHaveLength(2);

    // After stop(), foreground events and watchdog no longer trigger reconnects
    stop();
    fakeDocument.visibilityState = "hidden";
    fakeDocument.dispatchEvent(new Event("visibilitychange"));
    await vi.advanceTimersByTimeAsync(20000);
    fakeDocument.visibilityState = "visible";
    fakeDocument.dispatchEvent(new Event("visibilitychange"));
    fakeWindow.dispatchEvent(new Event("online"));
    await vi.advanceTimersByTimeAsync(20000);
    expect(FakeWebSocket.instances).toHaveLength(2);
    expect(fetchRoomEvents).toHaveBeenCalledTimes(1);
  });

  it("forces immediate replacement on online or persisted pageshow even with <3000ms idle OPEN socket", async () => {
    const emptyPage = { events: [], nextEventId: 5, hasMore: false, resyncRequired: false };
    vi.mocked(fetchRoomEvents).mockResolvedValue(emptyPage);
    const stop = subscribeRoomEvents("room-1", 5, async () => {}, undefined, "ch-1");
    await vi.advanceTimersByTimeAsync(0);

    const first = FakeWebSocket.instances[0];
    first.onopen?.();
    await vi.advanceTimersByTimeAsync(1000);

    // Quick Wi-Fi -> 5G switch (<3000ms) fires online and replaces OPEN socket immediately
    fakeWindow.dispatchEvent(new Event("online"));
    await vi.advanceTimersByTimeAsync(0);
    expect(first.closed).toBe(true);
    expect(FakeWebSocket.instances).toHaveLength(2);

    const second = FakeWebSocket.instances[1];
    second.onopen?.();
    await vi.advanceTimersByTimeAsync(500);

    // bfcache restore (<3000ms) replaces OPEN socket immediately
    const persistedShow = new Event("pageshow") as Event & { persisted: boolean };
    persistedShow.persisted = true;
    fakeWindow.dispatchEvent(persistedShow);
    await vi.advanceTimersByTimeAsync(0);
    expect(second.closed).toBe(true);
    expect(FakeWebSocket.instances).toHaveLength(3);
    expect(fetchRoomEvents).toHaveBeenCalledTimes(2);

    stop();
  });

  it("applies exponential backoff with jitter capped at 30s, pauses while offline, slows while hidden, and coalesces burst WS frames", async () => {
    vi.spyOn(Math, "random").mockReturnValue(1); // deterministic upper bound of jitter [0.8, 1.0]
    vi.mocked(fetchRoomEvents).mockRejectedValue(new Error("offline"));

    const stop = subscribeRoomEvents("room-1", 5, async () => {}, undefined, "ch-1");
    await vi.advanceTimersByTimeAsync(0);
    FakeWebSocket.instances[0].onclose?.({ code: 1006 } as CloseEvent);

    // Step 1: 1s, Step 2: 2s, Step 3: 4s, Step 4: 8s, Step 5: 16s, Step 6: 30s cap
    for (const [stepIndex, delay] of [1000, 2000, 4000, 8000, 16000, 30000].entries()) {
      await vi.advanceTimersByTimeAsync(delay - 1);
      expect(fetchRoomEvents).toHaveBeenCalledTimes(stepIndex);
      await vi.advanceTimersByTimeAsync(1);
      expect(fetchRoomEvents).toHaveBeenCalledTimes(stepIndex + 1);
    }

    // Offline pauses reconnect timers until online fires
    const fakeNavigator = { onLine: false };
    vi.stubGlobal("navigator", fakeNavigator);
    fakeWindow.dispatchEvent(new Event("offline"));
    await vi.advanceTimersByTimeAsync(60000);
    expect(fetchRoomEvents).toHaveBeenCalledTimes(6);

    // Coming back online reconnects at 0ms and resets backoff
    const emptyPage = { events: [], nextEventId: 5, hasMore: false, resyncRequired: false };
    vi.mocked(fetchRoomEvents).mockResolvedValue(emptyPage);
    fakeNavigator.onLine = true;
    fakeWindow.dispatchEvent(new Event("online"));
    await vi.advanceTimersByTimeAsync(0);
    expect(fetchRoomEvents).toHaveBeenCalledTimes(7);
    expect(FakeWebSocket.instances).toHaveLength(2);
    FakeWebSocket.instances[1].onopen?.();

    // Hidden tab enforces >= 15000ms reconnect delay
    fakeDocument.visibilityState = "hidden";
    FakeWebSocket.instances[1].onclose?.({ code: 1006 } as CloseEvent);
    await vi.advanceTimersByTimeAsync(14999);
    expect(fetchRoomEvents).toHaveBeenCalledTimes(7);
    await vi.advanceTimersByTimeAsync(1);
    expect(fetchRoomEvents).toHaveBeenCalledTimes(8);
    stop();

    // Burst WS frames arriving while first apply() is in flight are merged into a single follow-up apply()
    fakeDocument.visibilityState = "visible";
    let releaseFirst!: () => void;
    const receivedPages: Array<{ nextEventId: number; eventIds: number[] }> = [];
    const apply = vi.fn(
      async (page: { nextEventId: number; events: Array<{ eventId: number }> }) => {
        receivedPages.push({
          nextEventId: page.nextEventId,
          eventIds: page.events.map((e) => e.eventId),
        });
        if (receivedPages.length === 1) {
          await new Promise<void>((resolve) => {
            releaseFirst = resolve;
          });
        }
      },
    );
    const stopBurst = subscribeRoomEvents("room-1", 10, apply, undefined, "ch-1");
    await vi.advanceTimersByTimeAsync(0);
    const burstSocket = FakeWebSocket.instances.at(-1)!;
    burstSocket.onopen?.();

    burstSocket.onmessage?.(
      new MessageEvent("message", {
        data: JSON.stringify({
          events: [{ eventId: 11, kind: "message", entityId: "m1", messageId: "m1" }],
          nextEventId: 11,
          hasMore: false,
          resyncRequired: false,
        }),
      }),
    );
    await Promise.resolve();
    expect(apply).toHaveBeenCalledTimes(1);

    burstSocket.onmessage?.(
      new MessageEvent("message", {
        data: JSON.stringify({
          events: [{ eventId: 12, kind: "delivery", entityId: "d1", messageId: "m1" }],
          nextEventId: 12,
          hasMore: false,
          resyncRequired: false,
        }),
      }),
    );
    burstSocket.onmessage?.(
      new MessageEvent("message", {
        data: JSON.stringify({
          events: [{ eventId: 13, kind: "message", entityId: "m2", messageId: "m2" }],
          nextEventId: 13,
          hasMore: false,
          resyncRequired: false,
        }),
      }),
    );

    releaseFirst();
    await vi.advanceTimersByTimeAsync(0);

    expect(apply).toHaveBeenCalledTimes(2);
    expect(receivedPages).toEqual([
      { nextEventId: 11, eventIds: [11] },
      { nextEventId: 13, eventIds: [12, 13] },
    ]);
    stopBurst();
  });

  it("routes direct_stream_* WS frames to onDirectEvent without calling apply or corrupting afterEventId", async () => {
    const emptyPage = { events: [], nextEventId: 7, hasMore: false, resyncRequired: false };
    vi.mocked(fetchRoomEvents).mockResolvedValueOnce(emptyPage);
    const apply = vi.fn(async () => {});
    const onDirectEvent = vi.fn();

    const stop = subscribeRoomEvents("room-1", 5, apply, undefined, "ch-direct", onDirectEvent);
    await vi.advanceTimersByTimeAsync(0);
    const socket = FakeWebSocket.instances[0]!;
    socket.onopen?.();

    // Advance numeric cursor to 7
    socket.onmessage?.(new MessageEvent("message", { data: JSON.stringify(emptyPage) }));
    await Promise.resolve();
    expect(apply).toHaveBeenCalledTimes(1);

    // Direct stream frames must be forwarded to onDirectEvent and never enter apply()
    const deltaFrame = {
      type: "direct_stream_delta",
      channelId: "ch-direct",
      sessionId: "s1",
      turnId: "t1",
      itemId: "i1",
      delta: "Hi",
      content: "Hi",
    };
    const finishedFrame = {
      type: "direct_stream_finished",
      channelId: "ch-direct",
      sessionId: "s1",
      turnId: "t1",
      runtime: "claude",
      content: "Hi",
      steps: [],
      status: "completed",
      startedAt: "2027-01-02T00:00:00Z",
      finishedAt: "2027-01-02T00:00:01Z",
      messageId: "m1",
      messageSeq: 1,
    };
    socket.onmessage?.(new MessageEvent("message", { data: JSON.stringify(deltaFrame) }));
    socket.onmessage?.(new MessageEvent("message", { data: JSON.stringify(finishedFrame) }));
    await Promise.resolve();

    expect(apply).toHaveBeenCalledTimes(1);
    expect(onDirectEvent).toHaveBeenCalledTimes(2);
    expect(onDirectEvent).toHaveBeenNthCalledWith(1, deltaFrame);
    expect(onDirectEvent).toHaveBeenNthCalledWith(2, finishedFrame);

    // Reconnect backfill must still request cursor 7 (never undefined/corrupted)
    socket.onclose?.({ code: 1006 } as CloseEvent);
    await vi.advanceTimersByTimeAsync(1000);
    expect(fetchRoomEvents).toHaveBeenCalledWith("room-1", 7, expect.any(AbortSignal), "ch-direct");
    stop();
  });

  it("routes member_activity_progress frames to onMemberActivityProgress without corrupting event cursor", async () => {
    const apply = vi.fn().mockResolvedValue(undefined);
    const onProgress = vi.fn();

    const stop = subscribeRoomEvents("room-1", 10, apply, undefined, "ch-1", undefined, onProgress);
    const socket = FakeWebSocket.instances[0]!;
    socket.onopen?.();

    const progressFrame = {
      type: "member_activity_progress",
      channelId: "ch-1",
      sessionId: "sess-1",
      turnId: "turn-9",
      stepCount: 2,
      startedAt: "2027-01-02T10:00:00Z",
      isRunning: true,
    };
    socket.onmessage?.(new MessageEvent("message", { data: JSON.stringify(progressFrame) }));
    await Promise.resolve();

    expect(apply).not.toHaveBeenCalled();
    expect(onProgress).toHaveBeenCalledTimes(1);
    expect(onProgress).toHaveBeenCalledWith(progressFrame);
    stop();
  });
});
