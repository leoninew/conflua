import type { AggregatedPeerDevice, DeviceChannelMode } from "@/domains/remote/deviceDirectory";
import type {
  AndroidEndpointAuthState,
  AndroidShellDeviceItem,
  AndroidShellEndpointItem,
} from "@/services/capacitorShell";
import type { RemotePeerTargetView } from "@/services/remotePeersApi";

export interface DeviceChannelBadge {
  id: string;
  mode: DeviceChannelMode;
  title: string;
  active: boolean;
  authorized: boolean;
  peer?: RemotePeerTargetView;
  androidEndpoint?: AndroidShellEndpointItem;
}

export interface UnifiedDeviceRow {
  id: string;
  label: string;
  icon: "monitor" | "monitor-cloud";
  isLocalSelf: boolean;
  channels: DeviceChannelBadge[];
  address: string;
  isCurrent: boolean;
  canSwitch: boolean;
  canRefresh: boolean;
  canRename: boolean;
  canRemove: boolean;
  removeDisabled: boolean;
  statusBadge?: RemotePeerTargetView["status"];
  source: "local-self" | "local-peer" | "android-device" | "web-gate" | "web-lan";
  aggregatedPeer?: AggregatedPeerDevice;
  androidDevice?: AndroidShellDeviceItem;
  instanceId?: string;
}

export type RemovalRequest =
  | { kind: "device"; device: UnifiedDeviceRow }
  | { kind: "channel"; device: UnifiedDeviceRow; channel: DeviceChannelBadge };

export function formatEndpointTitle(
  origin: string,
  mode: DeviceChannelMode,
  instanceId: string,
): string {
  return mode === "gate" && instanceId ? `${origin} · ${instanceId}` : origin;
}

export function peerStatusTone(
  status: RemotePeerTargetView["status"],
): "neutral" | "success" | "warning" {
  if (status === "authorized") {
    return "success";
  }
  if (status === "revoked") {
    return "warning";
  }
  return "neutral";
}

export function summarizeAndroidAuthState(
  endpoints: readonly AndroidShellEndpointItem[],
  activeEndpointId: string | null | undefined,
): RemotePeerTargetView["status"] | undefined {
  const active = activeEndpointId
    ? endpoints.find((endpoint) => endpoint.id === activeEndpointId)
    : undefined;
  const states: AndroidEndpointAuthState[] = active
    ? [active.authState]
    : endpoints.map((endpoint) => endpoint.authState);
  if (states.includes("authorized")) {
    return "authorized";
  }
  if (states.includes("revoked")) {
    return "revoked";
  }
  if (states.includes("unpaired")) {
    return "unpaired";
  }
  return undefined;
}

export function localChannelMenuItems(device: UnifiedDeviceRow): DeviceChannelBadge[] {
  if (device.source !== "local-peer") {
    return [];
  }
  if (device.channels.length > 1) {
    return device.channels;
  }
  const single = device.channels[0];
  return single && !single.authorized ? [single] : [];
}

export function removableChannels(device: UnifiedDeviceRow): DeviceChannelBadge[] {
  return device.channels.length > 1 ? device.channels.filter((channel) => !channel.active) : [];
}

export function hasDeviceRowMenu(device: UnifiedDeviceRow): boolean {
  return (
    device.canRefresh ||
    device.canRename ||
    device.canRemove ||
    localChannelMenuItems(device).length > 0 ||
    (device.source === "android-device" && device.channels.length > 0) ||
    removableChannels(device).length > 0
  );
}
