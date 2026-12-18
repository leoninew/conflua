import { apiClient } from "@/services/api";
import { activePeerId, getActiveServerDeviceId, useRemoteContext } from "@/services/remoteContext";

export type AppInfo = {
  version: string | null;
  sessionNameMaxLength?: number;
  remoteAccessVisible?: boolean;
};

export const DEFAULT_SESSION_NAME_MAX_LENGTH = 40;

export function normalizeSessionNameMaxLength(value: unknown): number {
  return typeof value === "number" && Number.isInteger(value) && value >= 1 && value <= 500
    ? value
    : DEFAULT_SESSION_NAME_MAX_LENGTH;
}

const cachedAppInfo = new Map<string, AppInfo>();
const pendingAppInfo = new Map<string, Promise<AppInfo>>();

function resolveAppInfoCacheKey(options?: { local?: boolean }): string {
  if (options?.local) {
    return "local";
  }
  const peer = activePeerId.value;
  if (peer) {
    return `peer:${peer}`;
  }
  const remote = useRemoteContext();
  if (remote.accessMode.value === "local") {
    return "local";
  }
  return `${remote.accessMode.value}:${getActiveServerDeviceId() ?? ""}`;
}

export async function fetchAppInfo(options?: {
  local?: boolean;
  force?: boolean;
}): Promise<AppInfo> {
  const key = resolveAppInfoCacheKey(options);
  if (!options?.force) {
    const cached = cachedAppInfo.get(key);
    if (cached) {
      return cached;
    }
    const inflight = pendingAppInfo.get(key);
    if (inflight) {
      return inflight;
    }
  }
  const request = apiClient
    .get<AppInfo>("/api/app", options?.local ? { local: true } : undefined)
    .then(({ data }) => {
      cachedAppInfo.set(key, data);
      return data;
    })
    .finally(() => {
      if (pendingAppInfo.get(key) === request) {
        pendingAppInfo.delete(key);
      }
    });
  pendingAppInfo.set(key, request);
  return request;
}

export function resetAppInfoCacheForTest(): void {
  cachedAppInfo.clear();
  pendingAppInfo.clear();
}
