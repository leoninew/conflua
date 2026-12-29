import { describe, expect, it } from "vitest";

import {
  canCollapseRoom,
  mergeVisibleRoomOrder,
  moveVisibleRoomOrder,
  nextRoomAfterCollapse,
  normalizeEffectiveCollapsedRoomIds,
  resolveMobilePickerRooms,
  resolveVisibleRooms,
} from "@/domains/room/roomTabCollapse";
import type { Room } from "@/services/roomApi";

function makeRoom(id: string): Room {
  return {
    id,
    name: id.toUpperCase(),
    workspacePath: `D:/work/${id}`,
    rawWorkspacePath: `D:/work/${id}`,
    description: "",
  };
}

describe("roomTabCollapse", () => {
  const rooms = [makeRoom("a"), makeRoom("b"), makeRoom("c"), makeRoom("d")];

  it("hides collapsed non-active rooms while keeping the active room and at least one fallback room visible", () => {
    expect(resolveVisibleRooms(rooms, new Set(["b", "d"]), "a").map((r) => r.id)).toEqual([
      "a",
      "c",
    ]);

    // Active room stays visible even if present in collapsed set (until watcher clears it)
    expect(resolveVisibleRooms(rooms, new Set(["a", "b"]), "a").map((r) => r.id)).toEqual([
      "a",
      "c",
      "d",
    ]);

    // Transitioning away from an active room being collapsed excludes it immediately
    expect(resolveVisibleRooms(rooms, new Set(["a", "b"]), "a", "a").map((r) => r.id)).toEqual([
      "c",
      "d",
    ]);

    // Never returns an empty list when all rooms are marked collapsed
    expect(
      resolveVisibleRooms(rooms, new Set(["a", "b", "c", "d"]), undefined).map((r) => r.id),
    ).toEqual(["a"]);
    expect(resolveVisibleRooms([], new Set(["a"]), undefined)).toEqual([]);
  });

  it("disables collapse once only one visible room remains", () => {
    expect(canCollapseRoom(rooms, new Set(["b", "c"]), "a", "a")).toBe(true);
    expect(canCollapseRoom(rooms, new Set(["b", "c"]), "a", "d")).toBe(true);
    expect(canCollapseRoom(rooms, new Set(["b", "c"]), "a", "b")).toBe(false);
    expect(canCollapseRoom(rooms, new Set(["b", "c", "d"]), "a", "a")).toBe(false);
    expect(canCollapseRoom([makeRoom("a")], new Set(), "a", "a")).toBe(false);
    // While active room "a" is transitioning into collapsed state, remaining sole room "d" cannot also be collapsed
    expect(canCollapseRoom(rooms, new Set(["a", "b", "c"]), "a", "d", "a")).toBe(false);
  });

  it("selects the next visible room or previous when collapsing the last visible tab", () => {
    const visible = [makeRoom("a"), makeRoom("c"), makeRoom("d")];
    expect(nextRoomAfterCollapse(visible, "a")?.id).toBe("c");
    expect(nextRoomAfterCollapse(visible, "c")?.id).toBe("d");
    expect(nextRoomAfterCollapse(visible, "d")?.id).toBe("c");
    expect(nextRoomAfterCollapse([makeRoom("a")], "a")).toBeUndefined();
  });

  it("preserves collapsed room positions when reordering or moving visible tabs", () => {
    // Full order: [a, b(collapsed), c, d(collapsed), e]
    const full = [makeRoom("a"), makeRoom("b"), makeRoom("c"), makeRoom("d"), makeRoom("e")];
    const visible = [full[0], full[2], full[4]];

    expect(mergeVisibleRoomOrder(full, [full[4], full[0], full[2]]).map((r) => r.id)).toEqual([
      "e",
      "b",
      "a",
      "d",
      "c",
    ]);

    // Alt+ArrowRight on "a" swaps visible "a" and "c" while keeping "b" and "d" anchored
    expect(moveVisibleRoomOrder(full, visible, "a", 1)?.map((r) => r.id)).toEqual([
      "c",
      "b",
      "a",
      "d",
      "e",
    ]);
    expect(moveVisibleRoomOrder(full, visible, "a", -1)).toBeUndefined();
    expect(moveVisibleRoomOrder(full, visible, "e", 1)).toBeUndefined();
  });

  it("normalizes collapsed room IDs for mobile while preserving at least one visible room", () => {
    expect([...normalizeEffectiveCollapsedRoomIds(rooms, undefined, "a")]).toEqual([]);
    expect([
      ...normalizeEffectiveCollapsedRoomIds(rooms, new Set(["b", "missing", "d"]), "a"),
    ]).toEqual(["b", "d"]);

    // Never leaves every room collapsed: preserves active room when valid, else first room
    expect([
      ...normalizeEffectiveCollapsedRoomIds(rooms, new Set(["a", "b", "c", "d"]), "c"),
    ]).toEqual(["a", "b", "d"]);
    expect([
      ...normalizeEffectiveCollapsedRoomIds(rooms, new Set(["a", "b", "c", "d"]), undefined),
    ]).toEqual(["b", "c", "d"]);
  });

  it("resolves mobile picker rooms with default hiding, explicit showCollapsed toggle, and search penetration", () => {
    const collapsed = new Set(["b", "d"]);

    // Default hides collapsed rooms
    expect(
      resolveMobilePickerRooms(rooms, {
        collapsedRoomIds: collapsed,
        activeRoomId: "a",
        showCollapsed: false,
        searchQuery: "",
      }).map((r) => r.id),
    ).toEqual(["a", "c"]);

    // Show collapsed includes all rooms
    expect(
      resolveMobilePickerRooms(rooms, {
        collapsedRoomIds: collapsed,
        activeRoomId: "a",
        showCollapsed: true,
        searchQuery: "",
      }).map((r) => r.id),
    ).toEqual(["a", "b", "c", "d"]);

    // Non-empty search penetrates collapsed rooms even when showCollapsed is false
    expect(
      resolveMobilePickerRooms(rooms, {
        collapsedRoomIds: collapsed,
        activeRoomId: "a",
        showCollapsed: false,
        searchQuery: "b",
      }).map((r) => r.id),
    ).toEqual(["b"]);

    // Whitespace-only query keeps default hidden behavior
    expect(
      resolveMobilePickerRooms(rooms, {
        collapsedRoomIds: collapsed,
        activeRoomId: "a",
        showCollapsed: false,
        searchQuery: "   ",
      }).map((r) => r.id),
    ).toEqual(["a", "c"]);

    // All-collapsed fallback still returns at least one room
    expect(
      resolveMobilePickerRooms(rooms, {
        collapsedRoomIds: new Set(["a", "b", "c", "d"]),
        activeRoomId: "c",
        showCollapsed: false,
        searchQuery: "",
      }).map((r) => r.id),
    ).toEqual(["c"]);
  });
});
