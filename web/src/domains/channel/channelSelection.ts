import type { JSONStorage } from "@/services/storage";
import { browserStorage, readJSON, writeJSON } from "@/services/storage";
import { roomCacheKey } from "@/services/cacheKeys";
import type { ChannelStatus } from "@/services/channelApi";

export type ActiveChannelCandidate = {
  id: string;
  status?: ChannelStatus;
  archivedAt?: string | null;
};

export function stepActiveChannelId(
  channels: readonly ActiveChannelCandidate[],
  currentChannelId: string | undefined,
  delta: number,
): string | undefined {
  if (delta === 0) {
    return undefined;
  }
  const active = channels.filter(
    (channel) => (channel.status ?? "active") === "active" && !channel.archivedAt,
  );
  if (active.length <= 1) {
    return undefined;
  }
  const index = currentChannelId
    ? active.findIndex((channel) => channel.id === currentChannelId)
    : -1;
  if (index === -1) {
    return delta > 0 ? active[0]?.id : active[active.length - 1]?.id;
  }
  const offset = delta % active.length;
  const nextIndex = (index + offset + active.length) % active.length;
  return active[nextIndex]?.id;
}

export function createChannelSelectionStorage(storage: JSONStorage | null = browserStorage()) {
  return {
    load(roomId: string): string | undefined {
      if (!storage) {
        return undefined;
      }
      const selected = readJSON<unknown>(
        storage,
        roomCacheKey(roomId, "selected-channel"),
        undefined,
      );
      return typeof selected === "string" && selected ? selected : undefined;
    },
    save(roomId: string, channelId: string): void {
      if (storage) {
        writeJSON(storage, roomCacheKey(roomId, "selected-channel"), channelId);
      }
    },
    remove(roomId: string): void {
      storage?.removeItem(roomCacheKey(roomId, "selected-channel"));
    },
  };
}
