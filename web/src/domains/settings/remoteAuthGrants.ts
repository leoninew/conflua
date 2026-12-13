import type { DeviceGrantItem } from "@/services/remoteAccessBridge";
import type { AccessMode } from "@/services/remoteContext";

export type RemoteAccessChannel = Exclude<AccessMode, "local">;
export type GrantDeviceIcon = "monitor" | "smartphone" | "monitor-cloud";

export function resolveGrantDeviceIcon(deviceLabel: string): GrantDeviceIcon {
  const normalized = deviceLabel.trim().toLowerCase();
  if (/\b(android|iphone|ipad|ios|mobile|phone)\b/.test(normalized)) {
    return "smartphone";
  }
  if (/\b(desktop|windows|macos|linux|macbook|pc)\b/.test(normalized)) {
    return "monitor";
  }
  return "monitor-cloud";
}

export interface AggregatedDeviceGrant {
  key: string;
  clientDeviceId: string | null;
  revokeGrantId: string;
  grantIds: string[];
  accessModes: RemoteAccessChannel[];
  deviceLabel: string;
  fingerprint: string;
  createdAt: string;
  lastSeenAt: string | null;
  status: "active" | "revoked";
}

const CHANNEL_ORDER: readonly RemoteAccessChannel[] = ["lan", "gate"];

function parseTimestampMs(value: string | null | undefined): number | null {
  if (!value) {
    return null;
  }
  const ms = Date.parse(value);
  return Number.isFinite(ms) ? ms : null;
}

function pickEarliestTimestamp(current: string, candidate: string): string {
  const currentMs = parseTimestampMs(current);
  const candidateMs = parseTimestampMs(candidate);
  if (candidateMs !== null && (currentMs === null || candidateMs < currentMs)) {
    return candidate;
  }
  return current;
}

function pickLatestTimestamp(current: string | null, candidate: string | null): string | null {
  if (!candidate) {
    return current;
  }
  if (!current) {
    return candidate;
  }
  const currentMs = parseTimestampMs(current);
  const candidateMs = parseTimestampMs(candidate);
  if (candidateMs !== null && (currentMs === null || candidateMs > currentMs)) {
    return candidate;
  }
  return current;
}

function sortAccessModes(modes: Iterable<RemoteAccessChannel>): RemoteAccessChannel[] {
  const set = new Set(modes);
  return CHANNEL_ORDER.filter((mode) => set.has(mode));
}

function isMoreRecentGrant(
  candidateLastSeen: string | null,
  candidateCreatedAt: string,
  currentLastSeen: string | null,
  currentLatestCreatedAt: string,
): boolean {
  const candidateSeenMs = parseTimestampMs(candidateLastSeen);
  const currentSeenMs = parseTimestampMs(currentLastSeen);
  if (candidateSeenMs !== null && currentSeenMs !== null && candidateSeenMs !== currentSeenMs) {
    return candidateSeenMs > currentSeenMs;
  }
  if (candidateSeenMs !== null && currentSeenMs === null) {
    return true;
  }
  if (candidateSeenMs === null && currentSeenMs !== null) {
    return false;
  }
  const candidateCreatedMs = parseTimestampMs(candidateCreatedAt);
  const currentCreatedMs = parseTimestampMs(currentLatestCreatedAt);
  if (
    candidateCreatedMs !== null &&
    currentCreatedMs !== null &&
    candidateCreatedMs !== currentCreatedMs
  ) {
    return candidateCreatedMs > currentCreatedMs;
  }
  return false;
}

/**
 * Aggregate active/revoked device grants by non-empty `clientDeviceId` + `status`
 * so a single trusted device authorized across LAN and Gate appears as one row,
 * while legacy or browser grants without `clientDeviceId` remain individual rows.
 */
export function aggregateDeviceGrants(grants: readonly DeviceGrantItem[]): AggregatedDeviceGrant[] {
  const rows: AggregatedDeviceGrant[] = [];
  const grouped = new Map<string, { row: AggregatedDeviceGrant; latestCreatedAt: string }>();

  for (const grant of grants) {
    const clientDeviceId =
      typeof grant.clientDeviceId === "string" && grant.clientDeviceId.trim()
        ? grant.clientDeviceId.trim()
        : null;
    const lastSeen = grant.lastSeenAt ?? grant.firstUsedAt;

    if (!clientDeviceId) {
      rows.push({
        key: grant.grantId,
        clientDeviceId: null,
        revokeGrantId: grant.grantId,
        grantIds: [grant.grantId],
        accessModes: [grant.accessMode],
        deviceLabel: grant.deviceLabel,
        fingerprint: grant.fingerprint,
        createdAt: grant.createdAt,
        lastSeenAt: lastSeen,
        status: grant.status,
      });
      continue;
    }

    const groupKey = `device:${clientDeviceId}:${grant.status}`;
    const existing = grouped.get(groupKey);
    if (!existing) {
      const row: AggregatedDeviceGrant = {
        key: groupKey,
        clientDeviceId,
        revokeGrantId: grant.grantId,
        grantIds: [grant.grantId],
        accessModes: [grant.accessMode],
        deviceLabel: grant.deviceLabel,
        fingerprint: grant.fingerprint,
        createdAt: grant.createdAt,
        lastSeenAt: lastSeen,
        status: grant.status,
      };
      grouped.set(groupKey, { row, latestCreatedAt: grant.createdAt });
      rows.push(row);
      continue;
    }

    const { row } = existing;
    row.grantIds.push(grant.grantId);
    row.accessModes = sortAccessModes([...row.accessModes, grant.accessMode]);
    if (isMoreRecentGrant(lastSeen, grant.createdAt, row.lastSeenAt, existing.latestCreatedAt)) {
      if (grant.deviceLabel.trim()) {
        row.deviceLabel = grant.deviceLabel;
      }
      if (grant.fingerprint.trim()) {
        row.fingerprint = grant.fingerprint;
      }
      existing.latestCreatedAt = grant.createdAt;
    }
    row.createdAt = pickEarliestTimestamp(row.createdAt, grant.createdAt);
    row.lastSeenAt = pickLatestTimestamp(row.lastSeenAt, lastSeen);
  }

  return rows;
}
