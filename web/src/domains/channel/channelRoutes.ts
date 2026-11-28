import { channelCacheKey } from "@/services/cacheKeys";

export function channelKey(roomId: string, channelId: string): string {
  return channelCacheKey(roomId, channelId);
}

export function draftScope(roomId: string, channelId: string): string {
  return channelKey(roomId, channelId);
}

export function snapshotScope(roomId: string, channelId: string): string {
  return channelKey(roomId, channelId);
}

export function roomResourcePath(_roomId: string, channelId: string, suffix = ""): string {
  const channel = `/api/channel/${encodeURIComponent(channelId)}`;
  return `${channel}${suffix || "/snapshot"}`;
}
