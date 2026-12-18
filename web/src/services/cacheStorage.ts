import { deviceCachePrefix, remoteCacheKey, roomCacheKey } from "@/services/cacheKeys";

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
  if (scope.kind === "peer") {
    removeCurrentPeerEntry(id);
    return;
  }
  if (scope.kind === "instance") {
    removeRemoteProjectIndexEntry(id);
  }
}

function removeCurrentPeerEntry(peerId: string): void {
  const id = peerId.trim();
  if (typeof window === "undefined" || !id) {
    return;
  }
  try {
    const storage = window.sessionStorage;
    const key = remoteCacheKey("current-peer");
    if (storage?.getItem(key)?.trim() === id) {
      storage.removeItem(key);
    }
  } catch {
    // Ignore storage access errors.
  }
}

export function removeRemoteProjectIndexEntry(serverDeviceId: string): void {
  const id = serverDeviceId.trim();
  if (typeof window === "undefined" || !id) {
    return;
  }
  try {
    const storage = window.localStorage;
    const key = remoteCacheKey("project-index");
    const raw = storage.getItem(key);
    if (!raw) {
      return;
    }
    const parsed = JSON.parse(raw) as unknown;
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      return;
    }
    const record = { ...(parsed as Record<string, unknown>) };
    if (!(id in record)) {
      return;
    }
    delete record[id];
    if (Object.keys(record).length === 0) {
      storage.removeItem(key);
    } else {
      storage.setItem(key, JSON.stringify(record));
    }
  } catch {
    // Ignore storage access or malformed JSON errors.
  }
}
