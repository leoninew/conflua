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

  it("connects directly with the supplied cursor and only adds ?instance= in remote mode", async () => {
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
      "wss://gate.example/api/channel/ch-1/event/stream?after_event_id=5&instance=pc-home-01",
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
        new ApiClientError("Offline", "http_error", { status: 503, code: "instance_offline" }),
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

    await vi.advanceTimersByTimeAsync(1000);
    expect(fetch.mock.calls.map(([, cursor]) => cursor)).toEqual([4, 4, 6]);
    expect(apply.mock.calls).toEqual([[firstPage], [backfill], [lastPage]]);
    expect(FakeWebSocket.instances[1].url.toString()).toBe(
      "wss://gate.example/api/channel/ch-1/event/stream?after_event_id=8&instance=pc-home-01",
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
    { code: 4401, reason: "" },
    { code: 1008, reason: "grant_revoked" },
  ])("stops immediately on WS close $code with reason '$reason'", async (close) => {
    enableRemoteMode("pc-home-01");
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

    expect(revokedCodes).toEqual(["grant_revoked"]);
    expect(statuses).not.toContain("reconnecting");
    await vi.advanceTimersByTimeAsync(5000);
    expect(fetchRoomEvents).not.toHaveBeenCalled();
    expect(FakeWebSocket.instances).toHaveLength(1);

    stop();
    unsubscribe();
  });
});
