import { filterProjects } from "@/domains/room/projectDisplay";
import type { Room } from "@/services/roomApi";

/**
 * Filters collapsed room IDs down to existing rooms while ensuring at least one room
 * stays uncollapsed whenever `rooms` is non-empty.
 */
export function normalizeEffectiveCollapsedRoomIds(
  rooms: readonly Room[],
  collapsedRoomIds: ReadonlySet<string> | undefined,
  activeRoomId?: string,
): Set<string> {
  if (!rooms.length || !collapsedRoomIds || collapsedRoomIds.size === 0) {
    return new Set();
  }
  const valid = new Set<string>();
  for (const room of rooms) {
    if (collapsedRoomIds.has(room.id)) {
      valid.add(room.id);
    }
  }
  if (valid.size >= rooms.length) {
    const keepId =
      activeRoomId && rooms.some((room) => room.id === activeRoomId) ? activeRoomId : rooms[0].id;
    valid.delete(keepId);
  }
  return valid;
}

/**
 * Resolves the rooms shown in the mobile project picker before sorting:
 * - A non-empty search query matches across all rooms (including collapsed ones).
 * - When `showCollapsed` is true, all rooms are included.
 * - Otherwise collapsed rooms are hidden while preserving at least one visible room.
 */
export function resolveMobilePickerRooms(
  rooms: readonly Room[],
  options: {
    collapsedRoomIds?: ReadonlySet<string>;
    activeRoomId?: string;
    showCollapsed: boolean;
    searchQuery: string;
  },
): Room[] {
  if (!rooms.length) {
    return [];
  }
  const query = options.searchQuery.trim();
  if (query.length > 0) {
    return filterProjects(rooms, query);
  }
  if (options.showCollapsed) {
    return [...rooms];
  }
  const collapsed = normalizeEffectiveCollapsedRoomIds(
    rooms,
    options.collapsedRoomIds,
    options.activeRoomId,
  );
  if (collapsed.size === 0) {
    return [...rooms];
  }
  return rooms.filter((room) => !collapsed.has(room.id));
}

/**
 * Returns the rooms shown in the desktop top tab strip.
 * The active room is always shown (unless currently transitioning away during a collapse),
 * and at least one room remains visible whenever `rooms` is non-empty.
 */
export function resolveVisibleRooms(
  rooms: readonly Room[],
  collapsedRoomIds: ReadonlySet<string>,
  activeRoomId: string | undefined,
  collapsingRoomId?: string,
): Room[] {
  if (rooms.length === 0) {
    return [];
  }
  const visible = rooms.filter((room) => {
    if (!collapsedRoomIds.has(room.id)) {
      return true;
    }
    return room.id === activeRoomId && room.id !== collapsingRoomId;
  });
  return visible.length > 0 ? visible : [rooms[0]];
}

/**
 * Returns whether a room can currently be collapsed from the desktop tab strip.
 * Collapsing is disabled once only one visible room remains so the top bar never becomes empty.
 */
export function canCollapseRoom(
  rooms: readonly Room[],
  collapsedRoomIds: ReadonlySet<string>,
  activeRoomId: string | undefined,
  roomId: string,
  collapsingRoomId?: string,
): boolean {
  const visible = resolveVisibleRooms(rooms, collapsedRoomIds, activeRoomId, collapsingRoomId);
  if (visible.length <= 1) {
    return false;
  }
  return visible.some((room) => room.id === roomId);
}

/**
 * Picks the adjacent visible room to activate when collapsing the currently active room.
 */
export function nextRoomAfterCollapse(
  visibleRooms: readonly Room[],
  collapsingRoomId: string,
): Room | undefined {
  if (visibleRooms.length <= 1) {
    return undefined;
  }
  const index = visibleRooms.findIndex((room) => room.id === collapsingRoomId);
  if (index < 0) {
    return visibleRooms[0];
  }
  return visibleRooms[index + 1] ?? visibleRooms[index - 1];
}

/**
 * Merges a reordered subset of visible rooms back into the full room list while keeping
 * every collapsed room anchored in its existing slot.
 */
export function mergeVisibleRoomOrder(
  allRooms: readonly Room[],
  nextVisibleRooms: readonly Room[],
): Room[] {
  const visibleIds = new Set(nextVisibleRooms.map((room) => room.id));
  let nextIndex = 0;
  const merged = allRooms.map((room) => {
    if (!visibleIds.has(room.id)) {
      return room;
    }
    const replacement = nextVisibleRooms[nextIndex];
    nextIndex += 1;
    return replacement ?? room;
  });
  while (nextIndex < nextVisibleRooms.length) {
    merged.push(nextVisibleRooms[nextIndex]);
    nextIndex += 1;
  }
  return merged;
}

/**
 * Moves a visible room left/right by `offset` within the visible tab strip and merges
 * the updated visible order back into the full room list without disturbing collapsed rooms.
 */
export function moveVisibleRoomOrder(
  allRooms: readonly Room[],
  visibleRooms: readonly Room[],
  roomId: string,
  offset: number,
): Room[] | undefined {
  const index = visibleRooms.findIndex((room) => room.id === roomId);
  const target = index + offset;
  if (index < 0 || target < 0 || target >= visibleRooms.length) {
    return undefined;
  }
  const reorderedVisible = [...visibleRooms];
  const [moved] = reorderedVisible.splice(index, 1);
  reorderedVisible.splice(target, 0, moved);
  return mergeVisibleRoomOrder(allRooms, reorderedVisible);
}
