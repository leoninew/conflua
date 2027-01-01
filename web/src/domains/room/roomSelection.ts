import { appCacheKey } from "@/services/cacheKeys";
import type { RoomKind } from "@/services/roomApi";
import type { JSONStorage } from "@/services/storage";
import { browserStorage, readJSON, writeJSON } from "@/services/storage";

export function createRoomSelectionStorage(storage?: JSONStorage | null) {
  function resolveStorage(): JSONStorage | null {
    return storage === undefined ? browserStorage() : storage;
  }

  return {
    load(): string | undefined {
      const target = resolveStorage();
      if (!target) {
        return undefined;
      }
      const selected = readJSON<unknown>(target, appCacheKey("selected-room"), undefined);
      return typeof selected === "string" && selected ? selected : undefined;
    },
    save(roomId: string): void {
      const target = resolveStorage();
      if (target && roomId) {
        writeJSON(target, appCacheKey("selected-room"), roomId);
      }
    },
    remove(): void {
      resolveStorage()?.removeItem(appCacheKey("selected-room"));
    },
  };
}

export function readStoredRoomOrder(storage?: JSONStorage | null): string[] {
  const target = storage === undefined ? browserStorage() : storage;
  if (!target) {
    return [];
  }
  const saved = readJSON<unknown>(target, appCacheKey("rooms-order"), []);
  return Array.isArray(saved) && saved.every((id) => typeof id === "string") ? saved : [];
}

export function resolveEntryRoomId<RoomItem extends { id: string; roomKind?: RoomKind }>(
  rooms: readonly RoomItem[],
  options: {
    preferredRoomId?: string;
    orderedRoomIds?: readonly string[];
  } = {},
): string | undefined {
  if (!rooms.length) {
    return undefined;
  }
  if (options.preferredRoomId && rooms.some((room) => room.id === options.preferredRoomId)) {
    return options.preferredRoomId;
  }
  const directRoom = rooms.find((room) => room.roomKind === "direct");
  if (directRoom) {
    return directRoom.id;
  }
  const orderedIds = options.orderedRoomIds ?? [];
  if (orderedIds.length) {
    const positions = new Map(orderedIds.map((id, index) => [id, index]));
    const sorted = rooms.toSorted(
      (left, right) =>
        (positions.get(left.id) ?? positions.size) - (positions.get(right.id) ?? positions.size),
    );
    if (sorted[0]) {
      return sorted[0].id;
    }
  }
  return rooms[0]?.id;
}
