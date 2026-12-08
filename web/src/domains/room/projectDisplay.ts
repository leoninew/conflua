import type { Room } from "@/services/roomApi";

export const PROJECT_PATH_MAX_LENGTH = 52;

export function projectDisplayPath(
  room: Pick<Room, "rawWorkspacePath" | "workspacePath"> | undefined,
): string {
  const raw = room?.rawWorkspacePath?.trim();
  if (raw) {
    return raw;
  }
  return room?.workspacePath?.trim() ?? "";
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

export function filterProjects(rooms: readonly Room[], rawQuery: string): Room[] {
  const query = rawQuery.trim().toLowerCase();
  if (!query) {
    return [...rooms];
  }
  return rooms.filter(
    (room) =>
      room.name.toLowerCase().includes(query) ||
      room.rawWorkspacePath.toLowerCase().includes(query) ||
      room.workspacePath.toLowerCase().includes(query),
  );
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
