import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { fetchUiOrder, updateUiOrder, type UiOrder } from "@/services/uiOrderApi";
import { memberTreeOrderKey, normalizeUiOrder, useUiOrderStore } from "@/stores/uiOrder";

vi.mock("@/services/uiOrderApi", () => ({
  fetchUiOrder: vi.fn(),
  updateUiOrder: vi.fn(),
}));

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

describe("useUiOrderStore", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    setActivePinia(createPinia());
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("normalizes missing, malformed, duplicate and invalid entries gracefully", () => {
    expect(normalizeUiOrder(null)).toEqual({
      version: 1,
      rooms: [],
      collapsedRooms: [],
      channels: {},
      memberTrees: {},
    });
    expect(
      normalizeUiOrder({
        version: 99,
        rooms: [" r2 ", "r1", "r2", 123, "", "bad\nid"],
        collapsed_rooms: [" r3 ", "r1", "r3", 99, "", "bad\nid"],
        channels: {
          "room-a": ["ch-2", "ch-1", "ch-2", null],
          "room-empty": ["  "],
          "room-invalid": "not-array",
        },
        memberTrees: {
          "room-a:ch-1": ["group:g1", "member:m1", "group:g1"],
        },
      }),
    ).toEqual({
      version: 1,
      rooms: ["r2", "r1"],
      collapsedRooms: ["r3", "r1"],
      channels: { "room-a": ["ch-2", "ch-1"] },
      memberTrees: { "room-a:ch-1": ["group:g1", "member:m1"] },
    });
  });

  it("loads server order, deduplicates concurrent loads, and falls back silently on error", async () => {
    const req = deferred<UiOrder>();
    vi.mocked(fetchUiOrder).mockReturnValueOnce(req.promise);

    const store = useUiOrderStore();
    const first = store.ensureLoaded();
    const second = store.ensureLoaded();
    expect(fetchUiOrder).toHaveBeenCalledTimes(1);

    req.resolve({
      version: 1,
      rooms: ["r2", "r1"],
      channels: { r1: ["c2", "c1"] },
      memberTrees: { [memberTreeOrderKey("r1", "c1")]: ["member:m2", "group:g1"] },
    });

    await expect(first).resolves.toBe(true);
    await expect(second).resolves.toBe(true);
    expect(store.loaded).toBe(true);
    expect(store.rooms).toEqual(["r2", "r1"]);
    expect(store.getChannelOrder("r1")).toEqual(["c2", "c1"]);
    expect(store.getMemberTreeOrder("r1", "c1")).toEqual(["member:m2", "group:g1"]);

    // Subsequent ensureLoaded does not refetch once loaded
    await expect(store.ensureLoaded()).resolves.toBe(true);
    expect(fetchUiOrder).toHaveBeenCalledTimes(1);

    // Load errors never reject and keep existing order intact
    vi.mocked(fetchUiOrder).mockRejectedValueOnce(new Error("network down"));
    await expect(store.load({ force: true })).resolves.toBe(false);
    expect(store.rooms).toEqual(["r2", "r1"]);
  });

  it("protects newer optimistic drag updates from being overwritten by an earlier in-flight load", async () => {
    const initialLoad = deferred<UiOrder>();
    vi.mocked(fetchUiOrder).mockReturnValueOnce(initialLoad.promise);
    vi.mocked(updateUiOrder).mockResolvedValue({
      version: 1,
      rooms: ["r3", "r1", "r2"],
      channels: { r1: ["c2", "c1"] },
      memberTrees: {},
    });

    const store = useUiOrderStore();
    const loadPromise = store.load();

    // User drags rooms before initial GET finishes
    store.setRoomOrder(["r3", "r1", "r2"]);

    // Initial GET resolves with stale rooms order plus valid channel order
    initialLoad.resolve({
      version: 1,
      rooms: ["r1", "r2", "r3"],
      channels: { r1: ["c2", "c1"] },
      memberTrees: {},
    });
    await loadPromise;
    await store.flush();

    expect(store.rooms).toEqual(["r3", "r1", "r2"]);
    expect(store.getChannelOrder("r1")).toEqual(["c2", "c1"]);
  });

  it("sends scoped patches, coalesces rapid updates, and ignores stale responses after reset", async () => {
    const firstPatch = deferred<UiOrder>();
    vi.mocked(updateUiOrder)
      .mockReturnValueOnce(firstPatch.promise)
      .mockResolvedValueOnce({
        version: 1,
        rooms: ["r3", "r2", "r1"],
        channels: { r1: ["c2", "c1"] },
        memberTrees: {},
      });

    const store = useUiOrderStore();
    store.setRoomOrder(["r2", "r1", "r3"]);
    // Rapid follow-up edits while first PATCH is still in flight
    store.setRoomOrder(["r3", "r1", "r2"]);
    store.setRoomOrder(["r3", "r2", "r1"]);
    store.setChannelOrder("r1", ["c2", "c1"]);

    expect(updateUiOrder).toHaveBeenCalledTimes(1);
    expect(updateUiOrder).toHaveBeenNthCalledWith(1, { rooms: ["r2", "r1", "r3"] });

    firstPatch.resolve({
      version: 1,
      rooms: ["r2", "r1", "r3"],
      channels: {},
      memberTrees: {},
    });
    await store.flush();

    expect(updateUiOrder).toHaveBeenCalledTimes(2);
    expect(updateUiOrder).toHaveBeenNthCalledWith(2, {
      rooms: ["r3", "r2", "r1"],
      channels: { r1: ["c2", "c1"] },
    });
    expect(store.rooms).toEqual(["r3", "r2", "r1"]);
    expect(store.getChannelOrder("r1")).toEqual(["c2", "c1"]);

    // Switching host via reset() discards late responses from previous host
    const staleLoad = deferred<UiOrder>();
    vi.mocked(fetchUiOrder).mockReturnValueOnce(staleLoad.promise);
    const pending = store.load({ force: true });
    store.reset();
    staleLoad.resolve({
      version: 1,
      rooms: ["old-host-room"],
      channels: {},
      memberTrees: {},
    });
    await expect(pending).resolves.toBe(false);
    expect(store.rooms).toEqual([]);
    expect(store.loaded).toBe(false);
  });

  it("keeps optimistic state usable when PATCH fails", async () => {
    vi.mocked(updateUiOrder).mockRejectedValueOnce(new Error("503"));
    const store = useUiOrderStore();
    store.setMemberTreeOrder("r1", "c1", ["member:m2", "group:g1"]);
    await store.flush();

    expect(store.getMemberTreeOrder("r1", "c1")).toEqual(["member:m2", "group:g1"]);
  });

  it("persists collapsedRooms via collapseRoom/uncollapseRoom and protects optimistic updates", async () => {
    const initialLoad = deferred<UiOrder>();
    vi.mocked(fetchUiOrder).mockReturnValueOnce(initialLoad.promise);
    vi.mocked(updateUiOrder)
      .mockResolvedValueOnce({
        version: 1,
        rooms: [],
        collapsedRooms: ["r2"],
        channels: {},
        memberTrees: {},
      })
      .mockResolvedValueOnce({
        version: 1,
        rooms: [],
        collapsedRooms: [],
        channels: {},
        memberTrees: {},
      });

    const store = useUiOrderStore();
    const loadPromise = store.load();
    store.collapseRoom("r2");
    store.collapseRoom("r2"); // duplicate is ignored

    initialLoad.resolve({
      version: 1,
      rooms: ["r1", "r2"],
      collapsedRooms: [],
      channels: {},
      memberTrees: {},
    });
    await loadPromise;
    await store.flush();

    expect(store.rooms).toEqual(["r1", "r2"]);
    expect(store.collapsedRooms).toEqual(["r2"]);
    expect(updateUiOrder).toHaveBeenNthCalledWith(1, { collapsedRooms: ["r2"] });

    store.uncollapseRoom("r2");
    store.uncollapseRoom("r2"); // absent is ignored
    await store.flush();

    expect(store.collapsedRooms).toEqual([]);
    expect(updateUiOrder).toHaveBeenNthCalledWith(2, { collapsedRooms: [] });

    store.collapseRoom("r1");
    store.reset();
    expect(store.collapsedRooms).toEqual([]);
  });
});
