import { normalizeWorkingDirectory } from "@/domains/room/memberDisplayName";
import type { Channel } from "@/services/channelApi";
import type { Room } from "@/services/roomApi";

export const PROJECT_PATH_MAX_LENGTH = 52;

export function isDirectRoom(room: Pick<Room, "roomKind"> | undefined | null): boolean {
  return room?.roomKind === "direct";
}

export function displayRoomName(
  room: Pick<Room, "name" | "roomKind"> | undefined | null,
  t: (key: string) => string,
): string {
  if (!room) {
    return "";
  }
  return isDirectRoom(room) ? t("navigation.directRoomName") : room.name;
}

export function pinDirectRoomsFirst<RoomItem extends Pick<Room, "roomKind">>(
  rooms: readonly RoomItem[],
): RoomItem[] {
  const direct: RoomItem[] = [];
  const regular: RoomItem[] = [];
  for (const room of rooms) {
    if (isDirectRoom(room)) {
      direct.push(room);
    } else {
      regular.push(room);
    }
  }
  return direct.length > 0 ? [...direct, ...regular] : [...rooms];
}

const DIRECT_ROOM_HIDDEN_MENU_KEYS = new Set(["edit", "collapse", "uncollapse", "delete"]);

export function omitRoomMenuEntries<T extends { kind?: string; key?: string; id?: string }>(
  entries: readonly T[],
  room: Pick<Room, "roomKind"> | undefined | null,
): T[] {
  if (!isDirectRoom(room)) {
    return [...entries];
  }
  const filtered = entries.filter((entry) => {
    if (entry.kind === "separator") {
      return true;
    }
    const key = entry.key ?? entry.id;
    return !key || !DIRECT_ROOM_HIDDEN_MENU_KEYS.has(key);
  });
  const result: T[] = [];
  for (const entry of filtered) {
    if (entry.kind === "separator") {
      if (result.length === 0 || result[result.length - 1]?.kind === "separator") {
        continue;
      }
    }
    result.push(entry);
  }
  while (result.length > 0 && result[result.length - 1]?.kind === "separator") {
    result.pop();
  }
  return result;
}

export function projectDisplayPath(
  room: Pick<Room, "rawWorkspacePath" | "workspacePath"> | undefined | null,
): string {
  const raw = room?.rawWorkspacePath?.trim();
  if (raw) {
    return raw;
  }
  return room?.workspacePath?.trim() ?? "";
}

export function resolveChannelDisplayWorkingPath(options: {
  room?: Pick<Room, "rawWorkspacePath" | "workspacePath"> | null;
  channel?: Pick<Channel, "workspaceKind" | "workingPath"> | null;
  snapshotWorkingPath?: string | null;
}): string {
  const fallback =
    options.snapshotWorkingPath?.trim() || options.channel?.workingPath?.trim() || "";
  const room = options.room;
  if (!room) {
    return fallback;
  }
  const rawRoomPath = projectDisplayPath(room);
  if (!rawRoomPath || options.channel?.workspaceKind === "worktree") {
    return fallback;
  }
  if (
    fallback &&
    room.workspacePath.trim() &&
    normalizeWorkingDirectory(fallback) !== normalizeWorkingDirectory(room.workspacePath)
  ) {
    return fallback;
  }
  return rawRoomPath;
}

export function formatProjectPathSummary(
  rawPath: string | undefined,
  maxLength = PROJECT_PATH_MAX_LENGTH,
): string {
  const trimmed = (rawPath ?? "").trim();
  if (!trimmed) {
    return "";
  }
  const normalized = trimmed.replace(/[\\/]+$/, "") || trimmed;
  if (normalized.length <= maxLength) {
    return normalized;
  }
  const parts = normalized.split(/[\\/]+/).filter(Boolean);
  if (!parts.length) {
    return `…${normalized.slice(-Math.max(1, maxLength - 1))}`;
  }
  const kept: string[] = [];
  for (let index = parts.length - 1; index >= 0; index -= 1) {
    const candidate = `…/${[parts[index], ...kept].join("/")}`;
    if (candidate.length > maxLength) {
      break;
    }
    kept.unshift(parts[index]);
  }
  if (kept.length > 0) {
    return `…/${kept.join("/")}`;
  }
  const last = parts[parts.length - 1];
  return `…${last.slice(-Math.max(1, maxLength - 1))}`;
}

export function filterProjects(
  rooms: readonly Room[],
  rawQuery: string,
  t?: (key: string) => string,
): Room[] {
  const query = rawQuery.trim().toLowerCase();
  if (!query) {
    return [...rooms];
  }
  return rooms.filter((room) => {
    const localizedName = t ? displayRoomName(room, t).toLowerCase() : "";
    return (
      room.name.toLowerCase().includes(query) ||
      (localizedName.length > 0 && localizedName.includes(query)) ||
      room.rawWorkspacePath.toLowerCase().includes(query) ||
      room.workspacePath.toLowerCase().includes(query)
    );
  });
}

export function countUnreadProjects(
  rooms: readonly Room[],
  activeRoomId: string | undefined,
  hasActivity: (roomId: string) => boolean,
): number {
  let count = 0;
  for (const room of rooms) {
    if (room.id !== activeRoomId && hasActivity(room.id)) {
      count += 1;
    }
  }
  return count;
}
