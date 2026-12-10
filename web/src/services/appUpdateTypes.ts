export type AppUpdatePlatform = "android" | "desktop";

export type AppUpdateStatus =
  | "idle"
  | "checking"
  | "up_to_date"
  | "available"
  | "downloading"
  | "verifying"
  | "permission_required"
  | "ready_to_install"
  | "installing"
  | "error";

export interface AppUpdateSnapshot {
  platform: AppUpdatePlatform;
  status: AppUpdateStatus;
  currentVersion: string;
  latestVersion: string | null;
  releaseTag: string | null;
  releaseName: string | null;
  releaseUrl: string | null;
  releaseNotes: string | null;
  publishedAt: string | null;
  assetName: string | null;
  assetSize: number | null;
  downloadedBytes: number;
  totalBytes: number | null;
  progress: number | null;
  downloadedPath: string | null;
  canApplyInPlace: boolean;
  errorCode: string | null;
  errorMessage: string | null;
  checkedAt: number | null;
}

export const APP_UPDATE_STATE_EVENT = "conflua-app-update-state";

const VALID_STATUSES: ReadonlySet<string> = new Set<AppUpdateStatus>([
  "idle",
  "checking",
  "up_to_date",
  "available",
  "downloading",
  "verifying",
  "permission_required",
  "ready_to_install",
  "installing",
  "error",
]);

function asOptionalString(value: unknown): string | null {
  if (typeof value !== "string") {
    return null;
  }
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : null;
}

function asOptionalNonNegativeNumber(value: unknown): number | null {
  if (typeof value !== "number" || !Number.isFinite(value) || value < 0) {
    return null;
  }
  return value;
}

export function parseAppUpdateSnapshot(raw: unknown): AppUpdateSnapshot | null {
  let parsed: unknown = raw;
  if (typeof raw === "string") {
    try {
      parsed = JSON.parse(raw) as unknown;
    } catch {
      return null;
    }
  }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    return null;
  }
  const body = parsed as Record<string, unknown>;
  const platform = body.platform;
  if (platform !== "android" && platform !== "desktop") {
    return null;
  }
  const status = body.status;
  if (typeof status !== "string" || !VALID_STATUSES.has(status)) {
    return null;
  }
  const currentVersion = asOptionalString(body.currentVersion) ?? "";
  const downloadedBytes = asOptionalNonNegativeNumber(body.downloadedBytes) ?? 0;
  const rawProgress = asOptionalNonNegativeNumber(body.progress);
  const progress = rawProgress !== null ? Math.min(100, Math.round(rawProgress)) : null;

  return {
    platform,
    status: status as AppUpdateStatus,
    currentVersion,
    latestVersion: asOptionalString(body.latestVersion),
    releaseTag: asOptionalString(body.releaseTag),
    releaseName: asOptionalString(body.releaseName),
    releaseUrl: asOptionalString(body.releaseUrl),
    releaseNotes: asOptionalString(body.releaseNotes),
    publishedAt: asOptionalString(body.publishedAt),
    assetName: asOptionalString(body.assetName),
    assetSize: asOptionalNonNegativeNumber(body.assetSize),
    downloadedBytes,
    totalBytes: asOptionalNonNegativeNumber(body.totalBytes),
    progress,
    downloadedPath: asOptionalString(body.downloadedPath),
    canApplyInPlace: Boolean(body.canApplyInPlace),
    errorCode: asOptionalString(body.errorCode),
    errorMessage: asOptionalString(body.errorMessage),
    checkedAt: asOptionalNonNegativeNumber(body.checkedAt),
  };
}

export function hasActionableUpdate(snapshot: AppUpdateSnapshot | null): boolean {
  if (!snapshot) {
    return false;
  }
  return (
    snapshot.status === "available" ||
    snapshot.status === "downloading" ||
    snapshot.status === "verifying" ||
    snapshot.status === "permission_required" ||
    snapshot.status === "ready_to_install" ||
    snapshot.status === "installing"
  );
}
