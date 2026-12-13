import type { DeviceChannelMode } from "@/domains/remote/deviceDirectory";
import { normalizeEndpointOrigin } from "@/domains/remote/deviceIdentityPolicy";
import type { RemotePeerTargetView } from "@/services/remotePeersApi";

export interface DeviceChannelBadge {
  id: string;
  mode: DeviceChannelMode;
  origin: string;
  title: string;
  active: boolean;
  authorized: boolean;
  peer?: RemotePeerTargetView;
}

export type DeviceLiveStatus = "checking" | "online" | "offline";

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
  liveStatus?: DeviceLiveStatus;
  source: "local-self" | "local-peer" | "web-gate" | "web-lan";
  peer?: RemotePeerTargetView;
  serverDeviceId?: string;
}

export type RemovalRequest = {
  kind: "device";
  device: UnifiedDeviceRow;
  endpointSummary?: string;
};

export { normalizeEndpointOrigin };

export function formatEndpointTitle(
  origin: string,
  mode: DeviceChannelMode,
  serverDeviceId: string,
): string {
  return mode === "gate" && serverDeviceId ? `${origin} · ${serverDeviceId}` : origin;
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

export function hasDeviceRowMenu(device: UnifiedDeviceRow): boolean {
  return device.canRefresh || device.canRename || device.canRemove;
}
