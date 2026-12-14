import { isValidPosition, round, type TaskDagPositions } from "@/domains/room/taskDagTypes";
import { channelCacheKey } from "@/services/cacheKeys";
import { browserStorage, readJSON, writeJSON, type JSONStorage } from "@/services/storage";

export function loadTaskDagPositions(
  roomId: string,
  channelId: string,
  storage: JSONStorage | null = browserStorage(),
): TaskDagPositions {
  if (!storage) {
    return {};
  }
  try {
    const raw = readJSON<unknown>(
      storage,
      channelCacheKey(roomId, channelId, "task-dag-positions"),
      null,
    );
    if (!raw || typeof raw !== "object") {
      return {};
    }
    const result: TaskDagPositions = {};
    for (const [id, entry] of Object.entries(raw as Record<string, unknown>)) {
      if (isValidPosition(entry)) {
        result[id] = { x: round(entry.x), y: round(entry.y) };
      }
    }
    return result;
  } catch {
    return {};
  }
}

export function saveTaskDagPositions(
  roomId: string,
  channelId: string,
  positions: Readonly<TaskDagPositions>,
  storage: JSONStorage | null = browserStorage(),
): void {
  if (!storage) {
    return;
  }
  const key = channelCacheKey(roomId, channelId, "task-dag-positions");
  try {
    const entries = Object.entries(positions).filter(([, value]) => isValidPosition(value));
    if (!entries.length) {
      storage.removeItem(key);
      return;
    }
    const clean: TaskDagPositions = {};
    for (const [id, value] of entries) {
      clean[id] = { x: round(value.x), y: round(value.y) };
    }
    writeJSON(storage, key, clean);
  } catch {
    // Keep the canvas interactive when browser storage is unavailable.
  }
}

export function pruneTaskDagPositions(
  positions: Readonly<TaskDagPositions>,
  validTaskIds: ReadonlySet<string>,
): TaskDagPositions {
  const pruned: TaskDagPositions = {};
  for (const [id, position] of Object.entries(positions)) {
    if (validTaskIds.has(id) && isValidPosition(position)) {
      pruned[id] = position;
    }
  }
  return pruned;
}
