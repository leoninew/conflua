import {
  normalizeEndpointOrigin,
  type DeviceLiveStatus,
} from "@/domains/settings/unifiedDeviceTypes";
import type { RemotePeerTargetView } from "@/services/remotePeersApi";

export type PeerEndpointIcon = "network" | "globe";
export type PeerDeviceIcon = "monitor" | PeerEndpointIcon;

export interface PeerMenuEndpoint {
  id: string;
  target: RemotePeerTargetView;
  icon: PeerEndpointIcon;
  address: string;
  isActive: boolean;
  liveStatus?: DeviceLiveStatus;
  statusBadge?: Exclude<RemotePeerTargetView["status"], "authorized">;
}

export interface PeerMenuDeviceGroup {
  id: string;
  label: string;
  hasActiveEndpoint: boolean;
  endpoints: PeerMenuEndpoint[];
}

export function peerModeIcon(mode?: RemotePeerTargetView["mode"] | null): PeerDeviceIcon {
  if (mode === "lan") {
    return "network";
  }
  if (mode === "gate") {
    return "globe";
  }
  return "monitor";
}

export function formatCompactPeerAddress(rawUrl: string): string {
  return normalizeEndpointOrigin(rawUrl).replace(/^https?:\/\//i, "");
}

function channelOrder(mode: RemotePeerTargetView["mode"]): number {
  return mode === "lan" ? 0 : 1;
}

export function buildPeerMenuGroups(
  targets: readonly RemotePeerTargetView[],
  activeTargetId: string | undefined,
  liveStatuses: Readonly<Record<string, DeviceLiveStatus>>,
): PeerMenuDeviceGroup[] {
  const groups: PeerMenuDeviceGroup[] = [];
  const byKey = new Map<string, PeerMenuDeviceGroup>();

  for (const target of targets) {
    const serverDeviceId = target.serverDeviceId.trim();
    const key = serverDeviceId ? `device:${serverDeviceId}` : `target:${target.targetId}`;
    const endpoint: PeerMenuEndpoint = {
      id: target.targetId,
      target,
      icon: target.mode === "lan" ? "network" : "globe",
      address: formatCompactPeerAddress(target.baseUrl),
      isActive: activeTargetId === target.targetId,
      liveStatus: liveStatuses[target.targetId],
      statusBadge: target.status !== "authorized" ? target.status : undefined,
    };

    const existing = byKey.get(key);
    if (existing) {
      existing.endpoints.push(endpoint);
      if (endpoint.isActive) {
        existing.hasActiveEndpoint = true;
      }
      if (!existing.label && target.label.trim()) {
        existing.label = target.label.trim();
      }
    } else {
      const group: PeerMenuDeviceGroup = {
        id: key,
        label: target.label.trim() || endpoint.address,
        hasActiveEndpoint: endpoint.isActive,
        endpoints: [endpoint],
      };
      byKey.set(key, group);
      groups.push(group);
    }
  }

  for (const group of groups) {
    if (group.endpoints.length > 1) {
      group.endpoints.sort(
        (left, right) => channelOrder(left.target.mode) - channelOrder(right.target.mode),
      );
    }
  }

  return groups;
}
