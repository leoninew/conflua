import { formatProjectPathSummary, projectDisplayPath } from "@/domains/room/projectDisplay";
import type { DeviceLiveStatus } from "@/domains/settings/unifiedDeviceTypes";
import { remoteCacheKey } from "@/services/cacheKeys";
import type {
  AndroidDeviceProjectsEntry,
  AndroidDeviceProjectsIndex,
  AndroidShellDeviceItem,
  AndroidShellInfo,
} from "@/services/capacitorShell";
import type { RemoteInstanceRecord } from "@/services/remoteContext";
import type { PeerProjectsIndex, RemotePeerTargetView } from "@/services/remotePeersApi";
import type { Room } from "@/services/roomApi";
import { readJSON, writeJSON, type JSONStorage } from "@/services/storage";

export type ShuttleLiveStatus = "online" | "offline" | "unauthorized" | "checking" | "unknown";
export type ShuttleModeIcon = "monitor" | "network" | "globe" | "monitor-cloud";

export interface ShuttleRoomItem {
  id: string;
  name: string;
  workspacePath: string;
  rawWorkspacePath: string;
  pathSummary: string;
  isCurrentRoom: boolean;
}

export type ShuttleSwitchPayload =
  | { kind: "local" }
  | { kind: "desktop-peer"; targetId: string; targetIds: string[]; serverDeviceId: string }
  | { kind: "android"; deviceId: string; serverDeviceId: string }
  | { kind: "gate"; serverDeviceId: string };

export interface ShuttleDeviceEntry {
  key: string;
  label: string;
  isCurrentDevice: boolean;
  modeIcon: ShuttleModeIcon;
  liveStatus: ShuttleLiveStatus;
  rooms: ShuttleRoomItem[];
  switchPayload: ShuttleSwitchPayload;
}

export interface CachedGateDeviceProject {
  id: string;
  name: string;
  workspacePath: string;
  rawWorkspacePath?: string;
  repositoryKey: string;
}

export type GateProjectIndexMap = Record<string, CachedGateDeviceProject[]>;

const MAX_PROJECTS_PER_DEVICE = 128;
const SHUTTLE_PATH_MAX_LENGTH = 36;

export function normalizeRepositoryKey(value: string | null | undefined): string | null {
  if (typeof value !== "string") {
    return null;
  }
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : null;
}

export function formatRepositoryShortName(repositoryKey: string | null | undefined): string {
  const normalized = normalizeRepositoryKey(repositoryKey);
  if (!normalized) {
    return "";
  }
  const parts = normalized.split("/").filter(Boolean);
  if (parts.length >= 2) {
    return parts.slice(1).join("/");
  }
  return normalized;
}

function sortShuttleEntries(entries: ShuttleDeviceEntry[]): ShuttleDeviceEntry[] {
  return [...entries].sort((left, right) => {
    const leftIsLocal = left.switchPayload.kind === "local";
    const rightIsLocal = right.switchPayload.kind === "local";
    if (leftIsLocal !== rightIsLocal) {
      return leftIsLocal ? -1 : 1;
    }
    const labelDiff = left.label.localeCompare(right.label, undefined, {
      numeric: true,
      sensitivity: "base",
    });
    if (labelDiff !== 0) {
      return labelDiff;
    }
    return left.key.localeCompare(right.key);
  });
}

function toShuttleRooms(
  rooms: readonly {
    id: string;
    name: string;
    workspacePath: string;
    rawWorkspacePath?: string;
    repositoryKey?: string | null;
  }[],
  repositoryKey: string,
  isCurrentDevice: boolean,
  currentRoomId: string | undefined,
): ShuttleRoomItem[] {
  const matched: ShuttleRoomItem[] = [];
  const seenIds = new Set<string>();
  for (const room of rooms) {
    const key = normalizeRepositoryKey(room.repositoryKey);
    if (key !== repositoryKey || !room.id || seenIds.has(room.id)) {
      continue;
    }
    seenIds.add(room.id);
    const rawWorkspacePath = room.rawWorkspacePath ?? room.workspacePath;
    const displayPath = projectDisplayPath({
      workspacePath: room.workspacePath,
      rawWorkspacePath,
    });
    matched.push({
      id: room.id,
      name: room.name || room.id,
      workspacePath: room.workspacePath,
      rawWorkspacePath,
      pathSummary: formatProjectPathSummary(displayPath, SHUTTLE_PATH_MAX_LENGTH),
      isCurrentRoom: isCurrentDevice && room.id === currentRoomId,
    });
  }
  return matched;
}

function resolveDesktopPeerModeIcon(
  preferredTargetId: string,
  targetIds: readonly string[],
  targets: readonly RemotePeerTargetView[],
): ShuttleModeIcon {
  const preferred =
    targets.find((item) => item.targetId === preferredTargetId) ??
    targets.find((item) => targetIds.includes(item.targetId));
  if (preferred?.mode === "lan") {
    return "network";
  }
  if (preferred?.mode === "gate") {
    return "globe";
  }
  return "monitor-cloud";
}

function resolveDesktopPeerLiveStatus(
  peer: PeerProjectsIndex["peers"][number],
  isCurrentDevice: boolean,
  liveStatuses: Readonly<Record<string, DeviceLiveStatus>> | undefined,
): ShuttleLiveStatus {
  if (isCurrentDevice) {
    return "online";
  }
  if (peer.liveStatus === "unauthorized") {
    return "unauthorized";
  }
  const allTargetIds = Array.from(
    new Set([...peer.targetIds, ...(peer.preferredTargetId ? [peer.preferredTargetId] : [])]),
  ).filter(Boolean);
  if (allTargetIds.length > 0 && liveStatuses) {
    let hasChecking = false;
    let offlineCount = 0;
    for (const id of allTargetIds) {
      const status = liveStatuses[id];
      if (status === "online") {
        return "online";
      }
      if (status === "checking") {
        hasChecking = true;
      } else if (status === "offline") {
        offlineCount += 1;
      }
    }
    if (hasChecking) {
      return "checking";
    }
    if (offlineCount === allTargetIds.length) {
      return "offline";
    }
  }
  return peer.liveStatus;
}

export function buildDesktopShuttleEntries(options: {
  currentRepositoryKey: string | null | undefined;
  currentRoomId: string | undefined;
  activePeerTarget: RemotePeerTargetView | undefined;
  index: PeerProjectsIndex | null;
  targets: readonly RemotePeerTargetView[];
  localFallbackLabel: string;
  liveStatuses?: Readonly<Record<string, DeviceLiveStatus>>;
  currentRooms?: readonly Room[];
}): ShuttleDeviceEntry[] {
  const repositoryKey = normalizeRepositoryKey(options.currentRepositoryKey);
  const index = options.index;
  if (!repositoryKey || !index) {
    return [];
  }

  const entries: ShuttleDeviceEntry[] = [];
  const localServerDeviceId = index.localDevice.serverDeviceId.trim();
  const isLocalCurrent = !options.activePeerTarget;
  const localRoomsSource =
    isLocalCurrent && options.currentRooms && options.currentRooms.length > 0
      ? options.currentRooms
      : index.localDevice.rooms;
  const localMatched = toShuttleRooms(
    localRoomsSource,
    repositoryKey,
    isLocalCurrent,
    options.currentRoomId,
  );
  if (localMatched.length > 0) {
    entries.push({
      key: "local",
      label: index.localDevice.label.trim() || options.localFallbackLabel,
      isCurrentDevice: isLocalCurrent,
      modeIcon: "monitor",
      liveStatus: "online",
      rooms: localMatched,
      switchPayload: { kind: "local" },
    });
  }

  const seenDeviceKeys = new Set<string>(
    localServerDeviceId ? [`device:${localServerDeviceId}`] : [],
  );
  for (const peer of index.peers) {
    const peerServerDeviceId = peer.serverDeviceId.trim();
    const dedupeKey = peerServerDeviceId ? `device:${peerServerDeviceId}` : peer.deviceKey;
    if (seenDeviceKeys.has(dedupeKey)) {
      continue;
    }

    const isCurrentDevice = Boolean(
      options.activePeerTarget &&
      (peer.targetIds.includes(options.activePeerTarget.targetId) ||
        (peerServerDeviceId && options.activePeerTarget.serverDeviceId === peerServerDeviceId)),
    );
    const peerRoomsSource =
      isCurrentDevice && options.currentRooms && options.currentRooms.length > 0
        ? options.currentRooms
        : peer.rooms;
    const matchedRooms = toShuttleRooms(
      peerRoomsSource,
      repositoryKey,
      isCurrentDevice,
      options.currentRoomId,
    );
    if (matchedRooms.length === 0) {
      continue;
    }

    seenDeviceKeys.add(dedupeKey);
    const targetId = peer.preferredTargetId || peer.targetIds[0] || "";
    const liveStatus = resolveDesktopPeerLiveStatus(peer, isCurrentDevice, options.liveStatuses);

    entries.push({
      key: peer.deviceKey,
      label: peer.label || peerServerDeviceId || peer.deviceKey,
      isCurrentDevice,
      modeIcon: resolveDesktopPeerModeIcon(targetId, peer.targetIds, options.targets),
      liveStatus,
      rooms: matchedRooms,
      switchPayload: {
        kind: "desktop-peer",
        targetId,
        targetIds: [...peer.targetIds],
        serverDeviceId: peerServerDeviceId,
      },
    });
  }

  return sortShuttleEntries(entries);
}

function resolveAndroidModeIcon(shellDevice: AndroidShellDeviceItem | undefined): ShuttleModeIcon {
  if (!shellDevice || shellDevice.endpoints.length === 0) {
    return "monitor-cloud";
  }
  const hasLan = shellDevice.endpoints.some((ep) => ep.mode === "lan");
  const hasGate = shellDevice.endpoints.some((ep) => ep.mode === "gate");
  if (hasLan && hasGate) {
    return "monitor-cloud";
  }
  return hasLan ? "network" : "globe";
}

function resolveAndroidLiveStatus(
  isCurrentDevice: boolean,
  device: AndroidDeviceProjectsEntry,
  shellDevice: AndroidShellDeviceItem | undefined,
  liveStatuses: Readonly<Record<string, ShuttleLiveStatus>> | undefined,
): ShuttleLiveStatus {
  if (isCurrentDevice) {
    return "online";
  }
  if (
    shellDevice &&
    shellDevice.endpoints.length > 0 &&
    shellDevice.endpoints.every((ep) => ep.authState === "unpaired" || ep.authState === "revoked")
  ) {
    return "unauthorized";
  }
  const serverDeviceId = device.serverDeviceId.trim();
  const override =
    liveStatuses?.[device.deviceId] ??
    (serverDeviceId ? liveStatuses?.[serverDeviceId] : undefined);
  if (override && override !== "unknown") {
    return override;
  }
  if (device.liveStatus && device.liveStatus !== "unknown") {
    return device.liveStatus;
  }
  return "unknown";
}

export function buildAndroidShuttleEntries(options: {
  currentRepositoryKey: string | null | undefined;
  currentRoomId: string | undefined;
  index: AndroidDeviceProjectsIndex | null;
  shellInfo: AndroidShellInfo | null;
  liveStatuses?: Readonly<Record<string, ShuttleLiveStatus>>;
  currentRooms?: readonly Room[];
}): ShuttleDeviceEntry[] {
  const repositoryKey = normalizeRepositoryKey(options.currentRepositoryKey);
  if (!repositoryKey || !options.index?.ok) {
    return [];
  }

  const entries: ShuttleDeviceEntry[] = [];
  const seenKeys = new Set<string>();
  const shellDevices = options.shellInfo?.devices ?? [];
  const activeDeviceId = options.shellInfo?.activeDeviceId ?? null;

  for (const device of options.index.devices) {
    const serverDeviceId = device.serverDeviceId.trim();
    const dedupeKey = serverDeviceId ? `device:${serverDeviceId}` : `android:${device.deviceId}`;
    if (seenKeys.has(dedupeKey)) {
      continue;
    }

    const isCurrentDevice = device.isActive || activeDeviceId === device.deviceId;
    const roomsSource =
      isCurrentDevice && options.currentRooms && options.currentRooms.length > 0
        ? options.currentRooms
        : device.projects;
    const matchedRooms = toShuttleRooms(
      roomsSource,
      repositoryKey,
      isCurrentDevice,
      options.currentRoomId,
    );
    if (matchedRooms.length === 0) {
      continue;
    }

    seenKeys.add(dedupeKey);
    const shellDevice = shellDevices.find(
      (item) =>
        item.id === device.deviceId || (serverDeviceId && item.serverDeviceId === serverDeviceId),
    );
    entries.push({
      key: `android:${device.deviceId}`,
      label: shellDevice?.label || device.label || serverDeviceId || device.deviceId,
      isCurrentDevice,
      modeIcon: resolveAndroidModeIcon(shellDevice),
      liveStatus: resolveAndroidLiveStatus(
        isCurrentDevice,
        device,
        shellDevice,
        options.liveStatuses,
      ),
      rooms: matchedRooms,
      switchPayload: {
        kind: "android",
        deviceId: device.deviceId,
        serverDeviceId,
      },
    });
  }

  return sortShuttleEntries(entries);
}

export function buildGateShuttleEntries(options: {
  currentRepositoryKey: string | null | undefined;
  currentRoomId: string | undefined;
  currentServerDeviceId: string | undefined;
  knownInstances: readonly RemoteInstanceRecord[];
  projectIndex: GateProjectIndexMap;
  liveStatuses?: Readonly<Record<string, ShuttleLiveStatus>>;
  currentRooms?: readonly Room[];
}): ShuttleDeviceEntry[] {
  const repositoryKey = normalizeRepositoryKey(options.currentRepositoryKey);
  if (!repositoryKey) {
    return [];
  }

  const deviceOrder: { serverDeviceId: string; label?: string }[] = [];
  const seen = new Set<string>();
  if (options.currentServerDeviceId) {
    const currentRecord = options.knownInstances.find(
      (item) => item.serverDeviceId === options.currentServerDeviceId,
    );
    deviceOrder.push({
      serverDeviceId: options.currentServerDeviceId,
      label: currentRecord?.label,
    });
    seen.add(options.currentServerDeviceId);
  }
  for (const instance of options.knownInstances) {
    if (!seen.has(instance.serverDeviceId)) {
      seen.add(instance.serverDeviceId);
      deviceOrder.push({
        serverDeviceId: instance.serverDeviceId,
        label: instance.label,
      });
    }
  }

  const entries: ShuttleDeviceEntry[] = [];
  for (const device of deviceOrder) {
    const isCurrentDevice = device.serverDeviceId === options.currentServerDeviceId;
    const roomsSource =
      isCurrentDevice && options.currentRooms && options.currentRooms.length > 0
        ? options.currentRooms
        : (options.projectIndex[device.serverDeviceId] ?? []);
    const matchedRooms = toShuttleRooms(
      roomsSource,
      repositoryKey,
      isCurrentDevice,
      options.currentRoomId,
    );
    if (matchedRooms.length === 0) {
      continue;
    }

    entries.push({
      key: `device:${device.serverDeviceId}`,
      label: device.label?.trim() || device.serverDeviceId,
      isCurrentDevice,
      modeIcon: "globe",
      liveStatus: isCurrentDevice
        ? "online"
        : (options.liveStatuses?.[device.serverDeviceId] ?? "unknown"),
      rooms: matchedRooms,
      switchPayload: {
        kind: "gate",
        serverDeviceId: device.serverDeviceId,
      },
    });
  }

  return sortShuttleEntries(entries);
}

export function hasCrossDeviceShuttleTargets(entries: readonly ShuttleDeviceEntry[]): boolean {
  return entries.length >= 2;
}

function normalizeCachedGateProject(value: unknown): CachedGateDeviceProject | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return null;
  }
  const raw = value as Record<string, unknown>;
  const id = typeof raw.id === "string" ? raw.id.trim() : "";
  const repositoryKey = normalizeRepositoryKey(
    typeof raw.repositoryKey === "string" ? raw.repositoryKey : null,
  );
  if (!id || !repositoryKey) {
    return null;
  }
  const name = typeof raw.name === "string" ? raw.name.trim() : "";
  const workspacePath = typeof raw.workspacePath === "string" ? raw.workspacePath.trim() : "";
  const rawWorkspacePath =
    typeof raw.rawWorkspacePath === "string" && raw.rawWorkspacePath.trim()
      ? raw.rawWorkspacePath.trim()
      : undefined;
  return {
    id,
    name: name || id,
    workspacePath,
    ...(rawWorkspacePath ? { rawWorkspacePath } : {}),
    repositoryKey,
  };
}

export function readGateProjectIndex(storage: JSONStorage | null | undefined): GateProjectIndexMap {
  if (!storage) {
    return {};
  }
  try {
    const raw = readJSON<unknown>(storage, remoteCacheKey("project-index"), {});
    if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
      return {};
    }
    const result: GateProjectIndexMap = {};
    for (const [deviceId, list] of Object.entries(raw as Record<string, unknown>)) {
      const cleanDeviceId = deviceId.trim();
      if (!cleanDeviceId || !Array.isArray(list)) {
        continue;
      }
      const projects = list
        .map(normalizeCachedGateProject)
        .filter((item): item is CachedGateDeviceProject => item !== null)
        .slice(0, MAX_PROJECTS_PER_DEVICE);
      if (projects.length > 0) {
        result[cleanDeviceId] = projects;
      }
    }
    return result;
  } catch {
    return {};
  }
}

export function writeGateDeviceProjects(
  storage: JSONStorage | null | undefined,
  serverDeviceId: string,
  rooms: readonly Pick<
    Room,
    "id" | "name" | "workspacePath" | "rawWorkspacePath" | "repositoryKey"
  >[],
): GateProjectIndexMap {
  const cleanId = serverDeviceId.trim();
  const current = readGateProjectIndex(storage);
  if (!cleanId) {
    return current;
  }
  const summaries: CachedGateDeviceProject[] = [];
  for (const room of rooms) {
    const repositoryKey = normalizeRepositoryKey(room.repositoryKey);
    const id = room.id.trim();
    if (!id || !repositoryKey) {
      continue;
    }
    const rawWorkspacePath = room.rawWorkspacePath?.trim();
    summaries.push({
      id,
      name: room.name.trim() || id,
      workspacePath: room.workspacePath.trim(),
      ...(rawWorkspacePath && rawWorkspacePath !== room.workspacePath.trim()
        ? { rawWorkspacePath }
        : {}),
      repositoryKey,
    });
    if (summaries.length >= MAX_PROJECTS_PER_DEVICE) {
      break;
    }
  }
  const next: GateProjectIndexMap = { ...current };
  if (summaries.length > 0) {
    next[cleanId] = summaries;
  } else {
    delete next[cleanId];
  }
  if (storage) {
    try {
      if (Object.keys(next).length === 0) {
        storage.removeItem(remoteCacheKey("project-index"));
      } else {
        writeJSON(storage, remoteCacheKey("project-index"), next);
      }
    } catch {
      // Ignore storage quota or private-mode errors.
    }
  }
  return next;
}
