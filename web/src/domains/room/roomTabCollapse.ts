import { filterProjects, isDirectRoom, pinDirectRoomsFirst } from "@/domains/room/projectDisplay";
import type { Room } from "@/services/roomApi";

/**
 * Filters collapsed room IDs down to existing non-direct rooms while ensuring at least one room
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
    if (!isDirectRoom(room) && collapsedRoomIds.has(room.id)) {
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
 * - Built-in direct rooms are always pinned first and never collapsed.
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
    t?: (key: string) => string;
  },
): Room[] {
  if (!rooms.length) {
    return [];
  }
  const query = options.searchQuery.trim();
  if (query.length > 0) {
    return pinDirectRoomsFirst(filterProjects(rooms, query, options.t));
  }
  if (options.showCollapsed) {
    return pinDirectRoomsFirst(rooms);
  }
  const collapsed = normalizeEffectiveCollapsedRoomIds(
    rooms,
    options.collapsedRoomIds,
    options.activeRoomId,
  );
  if (collapsed.size === 0) {
    return pinDirectRoomsFirst(rooms);
  }
  return pinDirectRoomsFirst(rooms.filter((room) => !collapsed.has(room.id)));
}

/**
 * Returns the rooms shown in the desktop top tab strip.
 * Built-in direct rooms are always visible and pinned first.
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
  const pinned = pinDirectRoomsFirst(rooms);
  const visible = pinned.filter((room) => {
    if (isDirectRoom(room) || !collapsedRoomIds.has(room.id)) {
      return true;
    }
    return room.id === activeRoomId && room.id !== collapsingRoomId;
  });
  return visible.length > 0 ? visible : [pinned[0]];
}

/**
 * Returns whether a room can currently be collapsed from the desktop tab strip.
 * Built-in direct rooms can never be collapsed, and collapsing is disabled once only one
 * visible room remains so the top bar never becomes empty.
 */
export function canCollapseRoom(
  rooms: readonly Room[],
  collapsedRoomIds: ReadonlySet<string>,
  activeRoomId: string | undefined,
  roomId: string,
  collapsingRoomId?: string,
): boolean {
  const target = rooms.find((room) => room.id === roomId);
  if (!target || isDirectRoom(target)) {
    return false;
  }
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
 * built-in direct rooms pinned first and every collapsed room anchored in its existing slot.
 */
export function mergeVisibleRoomOrder(
  allRooms: readonly Room[],
  nextVisibleRooms: readonly Room[],
): Room[] {
  const directIds = new Set(allRooms.filter((room) => isDirectRoom(room)).map((room) => room.id));
  const directRooms = allRooms.filter((room) => directIds.has(room.id));
  const regularAll = allRooms.filter((room) => !directIds.has(room.id));
  const nextRegularVisible = nextVisibleRooms.filter((room) => !directIds.has(room.id));
  const visibleRegularIds = new Set(nextRegularVisible.map((room) => room.id));
  let nextIndex = 0;
  const mergedRegular = regularAll.map((room) => {
    if (!visibleRegularIds.has(room.id)) {
      return room;
    }
    const replacement = nextRegularVisible[nextIndex];
    nextIndex += 1;
    return replacement ?? room;
  });
  while (nextIndex < nextRegularVisible.length) {
    mergedRegular.push(nextRegularVisible[nextIndex]);
    nextIndex += 1;
  }
  return [...directRooms, ...mergedRegular];
}

/**
 * Moves a visible room left/right by `offset` within the visible tab strip and merges
 * the updated visible order back into the full room list without disturbing direct or
 * collapsed rooms.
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
  if (isDirectRoom(visibleRooms[index]) || isDirectRoom(visibleRooms[target])) {
    return undefined;
  }
  const reorderedVisible = [...visibleRooms];
  const [moved] = reorderedVisible.splice(index, 1);
  reorderedVisible.splice(target, 0, moved);
  return mergeVisibleRoomOrder(allRooms, reorderedVisible);
}
