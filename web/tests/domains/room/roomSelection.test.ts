import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  createRoomSelectionStorage,
  readStoredRoomOrder,
  resolveEntryRoomId,
} from "@/domains/room/roomSelection";
import { appCacheKey } from "@/services/cacheKeys";
import {
  enableRemoteMode,
  resetRemoteContextForTest,
  selectDesktopPeer,
  selectInstance,
} from "@/services/remoteContext";
import { desktopPeer } from "../../fixtures/desktopPeer";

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

describe("roomSelection", () => {
  let local: Storage;

  beforeEach(() => {
    resetRemoteContextForTest();
    local = memoryStorage();
    vi.stubGlobal("window", { localStorage: local });
  });

  afterEach(() => {
    resetRemoteContextForTest();
    vi.unstubAllGlobals();
  });

  it("resolves entry room by priority: preferredRoomId -> rooms-order first -> rooms[0]", () => {
    const rooms = [{ id: "r1" }, { id: "r2" }, { id: "r3" }];

    expect(resolveEntryRoomId([])).toBeUndefined();
    expect(
      resolveEntryRoomId(rooms, {
        preferredRoomId: "r2",
        orderedRoomIds: ["r3", "r1", "r2"],
      }),
    ).toBe("r2");
    expect(
      resolveEntryRoomId(rooms, {
        preferredRoomId: "deleted-room",
        orderedRoomIds: ["r3", "r1"],
      }),
    ).toBe("r3");
    expect(resolveEntryRoomId(rooms, { orderedRoomIds: ["stale-only"] })).toBe("r1");
    expect(resolveEntryRoomId(rooms)).toBe("r1");
  });

  it("reads stored rooms-order and removes selected-room explicitly", () => {
    const selection = createRoomSelectionStorage();
    selection.save("removed-room");
    local.setItem(appCacheKey("rooms-order"), JSON.stringify(["r3", "r2"]));

    expect(readStoredRoomOrder()).toEqual(["r3", "r2"]);
    expect(
      resolveEntryRoomId([{ id: "r1" }, { id: "r2" }, { id: "r3" }], {
        preferredRoomId: selection.load(),
        orderedRoomIds: readStoredRoomOrder(),
      }),
    ).toBe("r3");
    selection.remove();
    expect(selection.load()).toBeUndefined();
    expect(local.getItem(appCacheKey("selected-room"))).toBeNull();
  });

  it("isolates selected-room independently across local PC, desktop peers, and Gate instances", () => {
    const selection = createRoomSelectionStorage();
    const rooms = [{ id: "p1" }, { id: "p2" }, { id: "p3" }];
    const resolveCurrent = () =>
      resolveEntryRoomId(rooms, {
        preferredRoomId: selection.load(),
        orderedRoomIds: readStoredRoomOrder(),
      });

    // Local PC selects p2
    selection.save("p2");
    expect(resolveCurrent()).toBe("p2");

    // Switch to desktop peer A (never visited -> falls back to peer's rooms-order or p1)
    selectDesktopPeer(desktopPeer({ targetId: "peer-a" }));
    local.setItem(appCacheKey("rooms-order"), JSON.stringify(["p3", "p1"]));
    expect(resolveCurrent()).toBe("p3");
    selection.save("p1");

    // Switch back to local PC -> still p2
    selectDesktopPeer(undefined);
    expect(resolveCurrent()).toBe("p2");

    // Switch back to desktop peer A -> restores p1
    selectDesktopPeer(desktopPeer({ targetId: "peer-a" }));
    expect(resolveCurrent()).toBe("p1");

    // Gate multi-instance isolation
    resetRemoteContextForTest();
    enableRemoteMode("pc-home-01");
    selection.save("p2");
    selectInstance("pc-work-02");
    expect(resolveCurrent()).toBe("p1");
    selection.save("p3");
    selectInstance("pc-home-01");
    expect(resolveCurrent()).toBe("p2");
    selectInstance("pc-work-02");
    expect(resolveCurrent()).toBe("p3");
  });

  it("lands on the built-in direct room when no valid preferredRoomId exists, while preserving valid last selection", () => {
    const rooms = [
      { id: "p1", roomKind: "project" as const },
      { id: "direct-1", roomKind: "direct" as const },
      { id: "p2", roomKind: "project" as const },
    ];

    // Cold start with only the built-in direct room
    expect(resolveEntryRoomId([{ id: "direct-1", roomKind: "direct" as const }])).toBe("direct-1");

    // Cold start with no preferredRoomId prefers built-in direct room even if orderedRoomIds exists
    expect(resolveEntryRoomId(rooms, { orderedRoomIds: ["p2", "p1"] })).toBe("direct-1");

    // Stale deleted preferredRoomId falls back to built-in direct room
    expect(
      resolveEntryRoomId(rooms, {
        preferredRoomId: "deleted-project",
        orderedRoomIds: ["p2", "p1"],
      }),
    ).toBe("direct-1");

    // Valid saved regular project selection is preserved
    expect(
      resolveEntryRoomId(rooms, {
        preferredRoomId: "p2",
        orderedRoomIds: ["p1", "p2"],
      }),
    ).toBe("p2");

    // Legacy remote host without roomKind keeps existing fallback order
    const legacy = [{ id: "r1" }, { id: "r2" }];
    expect(resolveEntryRoomId(legacy, { orderedRoomIds: ["r2", "r1"] })).toBe("r2");
  });
});
