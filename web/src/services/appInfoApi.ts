import { apiClient } from "@/services/api";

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

export async function fetchAppInfo(options?: { local?: boolean }): Promise<AppInfo> {
  const { data } = await apiClient.get<AppInfo>(
    "/api/app",
    options?.local ? { local: true } : undefined,
  );
  return data;
}
