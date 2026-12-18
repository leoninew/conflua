import {
  formatCompactPeerAddress,
  groupEndpointsByDevice,
  peerModeIcon,
  type PeerEndpointIcon,
} from "@/domains/remote/peerMenuGroups";
import {
  normalizeEndpointOrigin,
  type UnifiedDeviceRow,
} from "@/domains/settings/unifiedDeviceTypes";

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
      endpointCount: number;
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

export function resolveEndpointShareUrl(endpoint: SettingsDeviceEndpoint): string | null {
  if (endpoint.device.statusBadge === "revoked") {
    return null;
  }
  const rawOrigin = endpoint.device.channels[0]?.origin ?? "";
  const origin = normalizeEndpointOrigin(rawOrigin);
  if (!/^https?:\/\//i.test(origin)) {
    return null;
  }
  try {
    const parsed = new URL(origin);
    if (parsed.username || parsed.password) {
      return null;
    }
  } catch {
    return null;
  }
  if (endpoint.mode === "lan") {
    return origin;
  }
  const serverDeviceId = endpoint.device.serverDeviceId?.trim();
  if (!serverDeviceId) {
    return null;
  }
  return `${origin}/remote/pair?device=${encodeURIComponent(serverDeviceId)}`;
}

export function buildSettingsDeviceGroups(
  devices: readonly UnifiedDeviceRow[],
): SettingsDeviceGroup[] {
  const remoteDevices = devices.filter((device) => !device.isLocalSelf);
  const groupedRemote = groupEndpointsByDevice<UnifiedDeviceRow, SettingsDeviceEndpoint>(
    remoteDevices,
    {
      getServerDeviceId: (device) => device.serverDeviceId,
      getFallbackKey: (device) => `row:${device.id}`,
      getLabel: (device) => device.label,
      toEndpoint: (device) => {
        const mode = resolveEndpointMode(device);
        return {
          id: device.id,
          device,
          icon: peerModeIcon(mode) === "network" ? "network" : "globe",
          mode,
          address: resolveEndpointAddress(device),
        };
      },
      getFallbackLabel: (endpoint) => endpoint.address,
      getMode: (endpoint) => endpoint.mode,
    },
  );

  const remoteByKey = new Map(groupedRemote.map((group) => [group.id, group]));
  const emittedRemoteKeys = new Set<string>();
  const result: SettingsDeviceGroup[] = [];

  for (const device of devices) {
    if (device.isLocalSelf) {
      result.push({ kind: "local", id: device.id, device });
      continue;
    }
    const serverDeviceId = device.serverDeviceId?.trim() ?? "";
    const key = serverDeviceId ? `device:${serverDeviceId}` : `row:${device.id}`;
    if (emittedRemoteKeys.has(key)) {
      continue;
    }
    emittedRemoteKeys.add(key);
    const group = remoteByKey.get(key);
    if (!group) {
      continue;
    }
    for (const endpoint of group.endpoints) {
      result.push({
        kind: "single",
        id: endpoint.id,
        label: group.label,
        endpoint,
        endpointCount: group.endpoints.length,
      });
    }
  }

  return result;
}
