import { activePeerId, getGateInstanceId } from "@/services/remoteContext";

type RoomResource = "channels" | "channels-order" | "selected-channel";
type ChannelResource =
  | "draft"
  | "publication"
  | "skills"
  | "members-order"
  | "groups-order"
  | "tree-order"
  | "channel-creation"
  | "seen-seq"
  | "task-dag-positions";

function cacheNamespacePrefix(): string {
  if (activePeerId.value) {
    return `conflua:p:${encodeURIComponent(activePeerId.value)}:`;
  }
  const activeInstanceId = getGateInstanceId();
  return activeInstanceId ? `conflua:i:${encodeURIComponent(activeInstanceId)}:` : "conflua:";
}

export function appCacheKey(
  resource:
    | "appearance"
    | "rooms-order"
    | "panels"
    | "message-dots-initialized"
    | "member-model-filter"
    | "member-new-session",
): string {
  return `${cacheNamespacePrefix()}app:${resource}`;
}

export function roomCacheKey(roomId: string, resource?: RoomResource): string {
  const scope = `${cacheNamespacePrefix()}room:${encodeURIComponent(roomId)}`;
  return resource ? `${scope}:${resource}` : scope;
}

export function channelResourceKey(scope: string, resource: ChannelResource): string {
  return `${scope}:${resource}`;
}

export function channelCacheKey(
  roomId: string,
  channelId: string,
  resource?: ChannelResource,
): string {
  const scope = `${roomCacheKey(roomId)}:channel:${encodeURIComponent(channelId)}`;
  return resource ? channelResourceKey(scope, resource) : scope;
}
