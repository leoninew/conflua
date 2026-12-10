import { deviceCachePrefix, roomCacheKey } from "@/services/cacheKeys";

function removeByPrefix(prefix: string): void {
  if (typeof window === "undefined" || !prefix) {
    return;
  }
  for (const kind of ["localStorage", "sessionStorage"] as const) {
    try {
      const storage = window[kind];
      const keys = Array.from({ length: storage.length }, (_, index) => storage.key(index));
      for (const key of keys) {
        if (key?.startsWith(prefix)) {
          storage.removeItem(key);
        }
      }
    } catch {
      continue;
    }
  }
}

export function removeRoomCacheStorage(roomId: string): void {
  removeByPrefix(`${roomCacheKey(roomId)}:`);
}

export function removeDeviceCacheStorage(scope: { kind: "peer" | "instance"; id: string }): void {
  const id = scope.id.trim();
  if (!id) {
    return;
  }
  const prefix = deviceCachePrefix({ kind: scope.kind, id });
  if (prefix === deviceCachePrefix({ kind: "local" })) {
    return;
  }
  removeByPrefix(prefix);
}
