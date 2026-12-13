import type { DeviceChannelMode } from "@/domains/remote/deviceDirectory";
import type {
  AndroidEndpointAuthState,
  AndroidShellDeviceItem,
  AndroidShellEndpointItem,
} from "@/services/capacitorShell";
import type { RemotePeerTargetView } from "@/services/remotePeersApi";

export interface DeviceChannelBadge {
  id: string;
  mode: DeviceChannelMode;
  origin: string;
  title: string;
  active: boolean;
  authorized: boolean;
  peer?: RemotePeerTargetView;
  androidEndpoint?: AndroidShellEndpointItem;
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
  source: "local-self" | "local-peer" | "android-device" | "web-gate" | "web-lan";
  peer?: RemotePeerTargetView;
  androidDevice?: AndroidShellDeviceItem;
  androidEndpoint?: AndroidShellEndpointItem;
  serverDeviceId?: string;
}

export type RemovalRequest = {
  kind: "device";
  device: UnifiedDeviceRow;
  endpointSummary?: string;
};

export function normalizeEndpointOrigin(raw: string): string {
  return raw
    .trim()
    .replace(/[?#].*$/, "")
    .replace(/\/+$/, "");
}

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

export function hasDeviceRowMenu(device: UnifiedDeviceRow): boolean {
  return device.canRefresh || device.canRename || device.canRemove;
}
