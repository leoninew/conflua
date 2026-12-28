import { activePeerId, getGateServerDeviceId } from "@/services/remoteContext";

export type ClientResource =
  | "theme"
  | "language"
  | "device-label"
  | "auto-read-aloud"
  | "keyboard-shortcuts"
  | "message-alerts"
  | "ui-zoom";
export type RemoteResource =
  "instances" | "current-instance" | "current-peer" | "lan-label" | "project-index";
export type MobileSessionResource = "splash-shown" | "skip-splash";

export type DeviceCacheScope =
  { kind: "local" } | { kind: "peer"; id: string } | { kind: "instance"; id: string };

export type AppResource =
  | "appearance"
  | "selected-room"
  | "rooms-order"
  | "mobile-projects-sort"
  | "panels"
  | "message-dots-initialized"
  | "member-model-filter"
  | "member-new-session";

export type RoomResource =
  "channels" | "channels-order" | "selected-channel" | "main-tab" | "sidebar-view";
export type ChannelResource =
  | "draft"
  | "publication"
  | "skills"
  | "members-order"
  | "groups-order"
  | "tree-order"
  | "channel-creation"
  | "seen-seq"
  | "task-dag-positions";

export function clientCacheKey(resource: ClientResource): string {
  return `conflua:client:${resource}`;
}

export function remoteCacheKey(resource: RemoteResource): string {
  return `conflua:remote:${resource}`;
}

export function mobileSessionCacheKey(resource: MobileSessionResource): string {
  return `conflua:mobile:${resource}`;
}

export function deviceCachePrefix(scope?: DeviceCacheScope): string {
  if (scope) {
    if (scope.kind === "peer") {
      return `conflua:p:${encodeURIComponent(scope.id)}:`;
    }
    if (scope.kind === "instance") {
      return `conflua:i:${encodeURIComponent(scope.id)}:`;
    }
    return "conflua:";
  }
  if (activePeerId.value) {
    return `conflua:p:${encodeURIComponent(activePeerId.value)}:`;
  }
  const activeServerDeviceId = getGateServerDeviceId();
  return activeServerDeviceId
    ? `conflua:i:${encodeURIComponent(activeServerDeviceId)}:`
    : "conflua:";
}

export function appCacheKey(resource: AppResource, scope?: DeviceCacheScope): string {
  return `${deviceCachePrefix(scope)}app:${resource}`;
}

export function roomCacheKey(
  roomId: string,
  resource?: RoomResource,
  scope?: DeviceCacheScope,
): string {
  const base = `${deviceCachePrefix(scope)}room:${encodeURIComponent(roomId)}`;
  return resource ? `${base}:${resource}` : base;
}

export function channelResourceKey(scope: string, resource: ChannelResource): string {
  return `${scope}:${resource}`;
}

export function channelCacheKey(
  roomId: string,
  channelId: string,
  resource?: ChannelResource,
  scope?: DeviceCacheScope,
): string {
  const base = `${roomCacheKey(roomId, undefined, scope)}:channel:${encodeURIComponent(channelId)}`;
  return resource ? channelResourceKey(base, resource) : base;
}
