import { formatCompactPeerAddress } from "@/domains/remote/deviceIdentityPolicy";
import { type DeviceLiveStatus } from "@/domains/settings/unifiedDeviceTypes";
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

export { formatCompactPeerAddress };

export function channelModeOrder(mode: RemotePeerTargetView["mode"]): number {
  return mode === "lan" ? 0 : 1;
}

export interface GroupedRemoteDevice<TEndpoint> {
  id: string;
  label: string;
  endpoints: TEndpoint[];
}

export function groupEndpointsByDevice<TItem, TEndpoint>(
  items: readonly TItem[],
  options: {
    getServerDeviceId: (item: TItem) => string | undefined;
    getFallbackKey: (item: TItem) => string;
    getLabel: (item: TItem) => string;
    toEndpoint: (item: TItem) => TEndpoint;
    getFallbackLabel: (endpoint: TEndpoint) => string;
    getMode: (endpoint: TEndpoint) => RemotePeerTargetView["mode"];
  },
): GroupedRemoteDevice<TEndpoint>[] {
  const groups: GroupedRemoteDevice<TEndpoint>[] = [];
  const byKey = new Map<string, GroupedRemoteDevice<TEndpoint>>();

  for (const item of items) {
    const serverDeviceId = options.getServerDeviceId(item)?.trim() ?? "";
    const key = serverDeviceId ? `device:${serverDeviceId}` : options.getFallbackKey(item);
    const endpoint = options.toEndpoint(item);
    const trimmedLabel = options.getLabel(item).trim();

    const existing = byKey.get(key);
    if (existing) {
      existing.endpoints.push(endpoint);
      if (!existing.label && trimmedLabel) {
        existing.label = trimmedLabel;
      }
    } else {
      const group: GroupedRemoteDevice<TEndpoint> = {
        id: key,
        label: trimmedLabel || options.getFallbackLabel(endpoint),
        endpoints: [endpoint],
      };
      byKey.set(key, group);
      groups.push(group);
    }
  }

  for (const group of groups) {
    if (group.endpoints.length > 1) {
      group.endpoints.sort(
        (left, right) =>
          channelModeOrder(options.getMode(left)) - channelModeOrder(options.getMode(right)),
      );
    }
  }

  return groups;
}

export function buildPeerMenuGroups(
  targets: readonly RemotePeerTargetView[],
  activeTargetId: string | undefined,
  liveStatuses: Readonly<Record<string, DeviceLiveStatus>>,
): PeerMenuDeviceGroup[] {
  const visibleTargets = targets.filter(
    (target) =>
      target.status !== "revoked" &&
      (activeTargetId === target.targetId || liveStatuses[target.targetId] !== "offline"),
  );
  return groupEndpointsByDevice<RemotePeerTargetView, PeerMenuEndpoint>(visibleTargets, {
    getServerDeviceId: (target) => target.serverDeviceId,
    getFallbackKey: (target) => `target:${target.targetId}`,
    getLabel: (target) => target.label,
    toEndpoint: (target) => ({
      id: target.targetId,
      target,
      icon: target.mode === "lan" ? "network" : "globe",
      address: formatCompactPeerAddress(target.baseUrl),
      isActive: activeTargetId === target.targetId,
      liveStatus: liveStatuses[target.targetId],
      statusBadge: target.status !== "authorized" ? target.status : undefined,
    }),
    getFallbackLabel: (endpoint) => endpoint.address,
    getMode: (endpoint) => endpoint.target.mode,
  }).map((group) => ({
    ...group,
    hasActiveEndpoint: group.endpoints.some((endpoint) => endpoint.isActive),
  }));
}

export function countHiddenOfflinePeerDevices(
  targets: readonly RemotePeerTargetView[],
  activeTargetId: string | undefined,
  liveStatuses: Readonly<Record<string, DeviceLiveStatus>>,
): number {
  const nonRevoked = targets.filter((target) => target.status !== "revoked");
  if (nonRevoked.length === 0) {
    return 0;
  }
  const allGroups = groupEndpointsByDevice<RemotePeerTargetView, RemotePeerTargetView>(nonRevoked, {
    getServerDeviceId: (target) => target.serverDeviceId,
    getFallbackKey: (target) => `target:${target.targetId}`,
    getLabel: (target) => target.label,
    toEndpoint: (target) => target,
    getFallbackLabel: (target) => target.targetId,
    getMode: (target) => target.mode,
  });
  return allGroups.filter((group) =>
    group.endpoints.every(
      (target) => activeTargetId !== target.targetId && liveStatuses[target.targetId] === "offline",
    ),
  ).length;
}
