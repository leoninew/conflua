import {
  formatCompactPeerAddress,
  peerModeIcon,
  type PeerEndpointIcon,
} from "@/domains/remote/peerMenuGroups";
import type { UnifiedDeviceRow } from "@/domains/settings/unifiedDeviceTypes";

export interface SettingsDeviceEndpoint {
  id: string;
  device: UnifiedDeviceRow;
  icon: PeerEndpointIcon;
  mode: "lan" | "gate";
  address: string;
}

export type SettingsDeviceGroup =
  | {
      kind: "local";
      id: string;
      device: UnifiedDeviceRow;
    }
  | {
      kind: "single";
      id: string;
      label: string;
      endpoint: SettingsDeviceEndpoint;
    }
  | {
      kind: "multi";
      id: string;
      label: string;
      primaryDevice: UnifiedDeviceRow;
      endpoints: SettingsDeviceEndpoint[];
    };

function resolveEndpointMode(device: UnifiedDeviceRow): "lan" | "gate" {
  if (device.channels[0]?.mode) {
    return device.channels[0].mode;
  }
  return device.source === "web-lan" ? "lan" : "gate";
}

function resolveEndpointAddress(device: UnifiedDeviceRow): string {
  const origin = device.channels[0]?.origin || device.address;
  return formatCompactPeerAddress(origin);
}

function channelOrder(mode: "lan" | "gate"): number {
  return mode === "lan" ? 0 : 1;
}

export function buildSettingsDeviceGroups(
  devices: readonly UnifiedDeviceRow[],
): SettingsDeviceGroup[] {
  interface MutableRemoteGroup {
    id: string;
    label: string;
    endpoints: SettingsDeviceEndpoint[];
  }

  const orderedEntries: Array<
    | { kind: "local"; id: string; device: UnifiedDeviceRow }
    | { kind: "remote"; group: MutableRemoteGroup }
  > = [];
  const remoteByKey = new Map<string, MutableRemoteGroup>();

  for (const device of devices) {
    if (device.isLocalSelf) {
      orderedEntries.push({ kind: "local", id: device.id, device });
      continue;
    }
    const mode = resolveEndpointMode(device);
    const icon = peerModeIcon(mode) === "network" ? "network" : "globe";
    const endpoint: SettingsDeviceEndpoint = {
      id: device.id,
      device,
      icon,
      mode,
      address: resolveEndpointAddress(device),
    };
    const serverDeviceId = device.serverDeviceId?.trim() ?? "";
    const key = serverDeviceId ? `device:${serverDeviceId}` : `row:${device.id}`;
    const existing = remoteByKey.get(key);
    if (existing) {
      existing.endpoints.push(endpoint);
      if (!existing.label && device.label.trim()) {
        existing.label = device.label.trim();
      }
    } else {
      const group: MutableRemoteGroup = {
        id: key,
        label: device.label.trim() || endpoint.address,
        endpoints: [endpoint],
      };
      remoteByKey.set(key, group);
      orderedEntries.push({ kind: "remote", group });
    }
  }

  return orderedEntries.map((entry) => {
    if (entry.kind === "local") {
      return entry;
    }
    const { group } = entry;
    if (group.endpoints.length === 1) {
      return {
        kind: "single",
        id: group.id,
        label: group.label,
        endpoint: group.endpoints[0],
      };
    }
    group.endpoints.sort((left, right) => channelOrder(left.mode) - channelOrder(right.mode));
    return {
      kind: "multi",
      id: group.id,
      label: group.label,
      primaryDevice: group.endpoints[0].device,
      endpoints: group.endpoints,
    };
  });
}
