import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ApiClientError } from "@/services/api";
import {
  enableRemoteMode,
  onRemoteRevoked,
  resetRemoteContextForTest,
} from "@/services/remoteContext";
import { fetchRoomEvents } from "@/services/roomApi";
import { subscribeRoomEvents } from "@/services/roomEvents";

vi.mock("@/services/roomApi", () => ({
  fetchRoomEvents: vi.fn(),
}));

class FakeWebSocket {
  static instances: FakeWebSocket[] = [];
  onopen: (() => void) | null = null;
  onmessage: ((event: MessageEvent<string>) => void) | null = null;
  onclose: ((event: CloseEvent) => void) | null = null;
  onerror: (() => void) | null = null;
  closed = false;

  constructor(readonly url: URL) {
    FakeWebSocket.instances.push(this);
  }

  close(): void {
    this.closed = true;
  }
}

describe("roomEvents remote mode & revocation", () => {
  beforeEach(() => {
    FakeWebSocket.instances = [];
    resetRemoteContextForTest();
    vi.useFakeTimers();
    vi.stubGlobal("WebSocket", FakeWebSocket);
    vi.stubGlobal("window", {
      location: { href: "https://gate.example/channel/ch-1?instance=pc-home-01" },
      localStorage: {
        getItem: () => null,
        setItem: () => {},
        removeItem: () => {},
      },
    });
  });

  afterEach(() => {
    resetRemoteContextForTest();
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.resetAllMocks();
  });

  it("attaches ?instance= to WS URL in remote mode and omits it in local mode", async () => {
    vi.mocked(fetchRoomEvents).mockResolvedValue({
      events: [],
      nextEventId: 10,
      hasMore: false,
      resyncRequired: false,
    });

    const stopLocal = subscribeRoomEvents("room-1", 5, async () => {}, undefined, "ch-1");
    await vi.advanceTimersByTimeAsync(0);
    expect(FakeWebSocket.instances[0].url.toString()).toBe(
      "wss://gate.example/api/channel/ch-1/event/stream?after_event_id=10",
    );
    stopLocal();

    enableRemoteMode("pc-home-01");
    const stopRemote = subscribeRoomEvents("room-1", 5, async () => {}, undefined, "ch-1");
    await vi.advanceTimersByTimeAsync(0);
    expect(FakeWebSocket.instances[1].url.toString()).toBe(
      "wss://gate.example/api/channel/ch-1/event/stream?after_event_id=10&instance=pc-home-01",
    );
    stopRemote();
  });

  it("stops reconnecting immediately on grant_revoked while retrying on instance_offline", async () => {
    enableRemoteMode("pc-home-01");
    const revokedCodes: string[] = [];
    const unsubscribe = onRemoteRevoked((code) => revokedCodes.push(code));
    const statuses: string[] = [];

    vi.mocked(fetchRoomEvents).mockRejectedValueOnce(
      new ApiClientError("Offline", "http_error", { status: 503, code: "instance_offline" }),
    );

    const stopOffline = subscribeRoomEvents(
      "room-1",
      1,
      async () => {},
      (state) => statuses.push(state),
      "ch-1",
    );
    await Promise.resolve();
    await Promise.resolve();
    expect(statuses).toContain("reconnecting");
    expect(revokedCodes).toEqual([]);
    stopOffline();

    statuses.length = 0;
    vi.mocked(fetchRoomEvents).mockRejectedValueOnce(
      new ApiClientError("Revoked", "http_error", { status: 401, code: "grant_revoked" }),
    );
    const stopRevoked = subscribeRoomEvents(
      "room-1",
      1,
      async () => {},
      (state) => statuses.push(state),
      "ch-1",
    );
    await Promise.resolve();
    await Promise.resolve();
    expect(revokedCodes).toEqual(["grant_revoked"]);
    expect(statuses).not.toContain("reconnecting");

    await vi.advanceTimersByTimeAsync(5000);
    expect(fetchRoomEvents).toHaveBeenCalledTimes(2);

    stopRevoked();
    unsubscribe();
  });

  it("stops immediately when WebSocket closes with 4401 grant_revoked", async () => {
    enableRemoteMode("pc-home-01");
    const revokedCodes: string[] = [];
    const unsubscribe = onRemoteRevoked((code) => revokedCodes.push(code));
    vi.mocked(fetchRoomEvents).mockResolvedValue({
      events: [],
      nextEventId: 5,
      hasMore: false,
      resyncRequired: false,
    });

    const statuses: string[] = [];
    const stop = subscribeRoomEvents(
      "room-1",
      5,
      async () => {},
      (state) => statuses.push(state),
      "ch-1",
    );
    await vi.advanceTimersByTimeAsync(0);

    FakeWebSocket.instances[0].onclose?.({
      code: 4401,
      reason: "grant_revoked",
      wasClean: true,
    } as CloseEvent);

    expect(revokedCodes).toEqual(["grant_revoked"]);
    expect(statuses).not.toContain("reconnecting");
    await vi.advanceTimersByTimeAsync(5000);
    expect(fetchRoomEvents).toHaveBeenCalledTimes(1);

    stop();
    unsubscribe();
  });
});
