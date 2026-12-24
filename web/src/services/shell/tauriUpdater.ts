import { GITHUB_REPOSITORY_URL } from "@/services/appMeta";
import { APP_UPDATE_STATE_EVENT, type AppUpdateSnapshot } from "@/services/appUpdateTypes";
import { hasTauriInternals, isTauriShell } from "@/services/shell/shellKind";

export type TauriUpdaterDownloadEvent =
  | { event: "Started"; data: { contentLength?: number } }
  | { event: "Progress"; data: { chunkLength: number } }
  | { event: "Finished" };

export interface TauriPendingUpdate {
  currentVersion: string;
  version: string;
  date?: string;
  body?: string;
  rawJson?: Record<string, unknown>;
  download: (onEvent?: (event: TauriUpdaterDownloadEvent) => void) => Promise<void>;
  install: () => Promise<void>;
  close?: () => Promise<void>;
}

const VERIFICATION_ERROR_PATTERN =
  /signature|pubkey|public\s*key|minisign|verify|verification|checksum|sha-?256|digest|hash/i;
const TIMEOUT_ERROR_PATTERN = /timeout|timed\s*out|abort/i;
const RATE_LIMIT_ERROR_PATTERN = /429|rate\s*limit/i;
const DOWNLOAD_INTERRUPTED_ERROR_PATTERN =
  /unexpected\s*eof|early\s*eof|incomplete\s*(message|body|read)|truncat/i;
const NETWORK_ERROR_PATTERN = /network|fetch|dns|connect|socket|offline|econn|enotfound|tls|ssl/i;

function createInitialSnapshot(): AppUpdateSnapshot {
  return {
    platform: "desktop",
    status: "idle",
    currentVersion: "",
    latestVersion: null,
    releaseTag: null,
    releaseName: null,
    releaseUrl: null,
    releaseNotes: null,
    publishedAt: null,
    assetName: null,
    assetSize: null,
    downloadedBytes: 0,
    totalBytes: null,
    progress: null,
    downloadedPath: null,
    canApplyInPlace: true,
    errorCode: null,
    errorMessage: null,
    checkedAt: null,
  };
}

let currentSnapshot: AppUpdateSnapshot = createInitialSnapshot();
let pendingUpdate: TauriPendingUpdate | null = null;
let updateDownloaded = false;
let operationGeneration = 0;

function ensureTauriRuntime(): void {
  if (!isTauriShell() || !hasTauriInternals()) {
    throw new Error("Tauri shell runtime is unavailable.");
  }
}

function cloneSnapshot(snapshot: AppUpdateSnapshot): AppUpdateSnapshot {
  return { ...snapshot };
}

function updateSnapshot(patch: Partial<AppUpdateSnapshot>): AppUpdateSnapshot {
  currentSnapshot = {
    ...currentSnapshot,
    ...patch,
    platform: "desktop",
  };
  const emitted = cloneSnapshot(currentSnapshot);
  if (
    typeof window !== "undefined" &&
    typeof window.dispatchEvent === "function" &&
    typeof CustomEvent === "function"
  ) {
    window.dispatchEvent(new CustomEvent(APP_UPDATE_STATE_EVENT, { detail: emitted }));
  }
  return emitted;
}

function asNonEmptyString(value: unknown): string | null {
  if (typeof value !== "string") {
    return null;
  }
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : null;
}

function asHttpUrl(value: unknown): string | null {
  const text = asNonEmptyString(value);
  if (!text || !/^https?:\/\//i.test(text)) {
    return null;
  }
  return text;
}

function deriveReleaseTag(version: string, rawJson?: Record<string, unknown>): string | null {
  const explicit = asNonEmptyString(rawJson?.releaseTag) ?? asNonEmptyString(rawJson?.tag);
  if (explicit) {
    return explicit;
  }
  const normalized = asNonEmptyString(version);
  if (!normalized) {
    return null;
  }
  return normalized.startsWith("v") ? normalized : `v${normalized}`;
}

function extractErrorMessage(caught: unknown): string {
  if (caught instanceof Error && caught.message.trim().length > 0) {
    return caught.message.trim();
  }
  if (typeof caught === "string" && caught.trim().length > 0) {
    return caught.trim();
  }
  return String(caught);
}

function classifyUpdaterError(
  caught: unknown,
  fallbackCode: "check_failed" | "download_failed" | "install_failed",
): { errorCode: string; errorMessage: string } {
  const errorMessage = extractErrorMessage(caught);
  if (VERIFICATION_ERROR_PATTERN.test(errorMessage)) {
    return { errorCode: "verification_failed", errorMessage };
  }
  if (TIMEOUT_ERROR_PATTERN.test(errorMessage)) {
    return { errorCode: "timeout", errorMessage };
  }
  if (RATE_LIMIT_ERROR_PATTERN.test(errorMessage)) {
    return { errorCode: "rate_limited", errorMessage };
  }
  if (DOWNLOAD_INTERRUPTED_ERROR_PATTERN.test(errorMessage)) {
    return { errorCode: "download_interrupted", errorMessage };
  }
  if (NETWORK_ERROR_PATTERN.test(errorMessage)) {
    return { errorCode: "network_error", errorMessage };
  }
  return { errorCode: fallbackCode, errorMessage };
}

function closePendingUpdate(target: TauriPendingUpdate | null): void {
  if (target && typeof target.close === "function") {
    void target.close().catch(() => {});
  }
}

/** Returns the current in-memory snapshot managed by the Tauri updater state machine. */
export function getTauriUpdateState(): AppUpdateSnapshot {
  return cloneSnapshot(currentSnapshot);
}

/** Checks for signed updates via @tauri-apps/plugin-updater and emits snapshot transitions. */
export async function checkTauriUpdate(): Promise<AppUpdateSnapshot> {
  ensureTauriRuntime();
  if (currentSnapshot.status === "downloading" || currentSnapshot.status === "installing") {
    return cloneSnapshot(currentSnapshot);
  }

  const generation = ++operationGeneration;
  updateSnapshot({
    status: "checking",
    errorCode: null,
    errorMessage: null,
  });

  try {
    const { check } = await import("@tauri-apps/plugin-updater");
    const update = (await check()) as TauriPendingUpdate | null;
    if (generation !== operationGeneration) {
      closePendingUpdate(update);
      return cloneSnapshot(currentSnapshot);
    }

    const previous = pendingUpdate;
    pendingUpdate = update;
    updateDownloaded = false;
    if (previous && previous !== update) {
      closePendingUpdate(previous);
    }

    const checkedAt = Date.now();
    if (!update) {
      return updateSnapshot({
        status: "up_to_date",
        latestVersion: null,
        releaseTag: null,
        releaseName: null,
        releaseUrl: null,
        releaseNotes: null,
        publishedAt: null,
        assetName: null,
        assetSize: null,
        downloadedBytes: 0,
        totalBytes: null,
        progress: null,
        downloadedPath: null,
        canApplyInPlace: true,
        errorCode: null,
        errorMessage: null,
        checkedAt,
      });
    }

    const rawJson = update.rawJson;
    const latestVersion = asNonEmptyString(update.version);
    const currentVersion =
      asNonEmptyString(update.currentVersion) ?? currentSnapshot.currentVersion;
    const releaseUrl =
      asHttpUrl(rawJson?.releaseUrl) ?? asHttpUrl(rawJson?.html_url) ?? asHttpUrl(rawJson?.url);
    const releaseName = asNonEmptyString(rawJson?.releaseName) ?? asNonEmptyString(rawJson?.name);

    return updateSnapshot({
      status: "available",
      currentVersion,
      latestVersion,
      releaseTag: latestVersion ? deriveReleaseTag(latestVersion, rawJson) : null,
      releaseName,
      releaseUrl,
      releaseNotes: asNonEmptyString(update.body),
      publishedAt: asNonEmptyString(update.date),
      assetName: null,
      assetSize: null,
      downloadedBytes: 0,
      totalBytes: null,
      progress: null,
      downloadedPath: null,
      canApplyInPlace: true,
      errorCode: null,
      errorMessage: null,
      checkedAt,
    });
  } catch (caught) {
    if (generation !== operationGeneration) {
      return cloneSnapshot(currentSnapshot);
    }
    const { errorCode, errorMessage } = classifyUpdaterError(caught, "check_failed");
    return updateSnapshot({
      status: "error",
      errorCode,
      errorMessage,
      checkedAt: Date.now(),
    });
  }
}

/** Downloads and verifies the pending update package with chunked progress updates. */
export async function downloadTauriUpdate(): Promise<AppUpdateSnapshot> {
  ensureTauriRuntime();
  if (!pendingUpdate) {
    return updateSnapshot({
      status: "error",
      errorCode: "download_failed",
      errorMessage: "No pending update is available to download.",
    });
  }
  if (updateDownloaded && currentSnapshot.status === "ready_to_install") {
    return cloneSnapshot(currentSnapshot);
  }

  const generation = ++operationGeneration;
  const target = pendingUpdate;
  updateDownloaded = false;
  let downloadedBytes = 0;
  let totalBytes: number | null = null;

  updateSnapshot({
    status: "downloading",
    downloadedBytes: 0,
    totalBytes: null,
    progress: 0,
    errorCode: null,
    errorMessage: null,
  });

  try {
    await target.download((event) => {
      if (generation !== operationGeneration) {
        return;
      }
      if (event.event === "Started") {
        const contentLength = event.data?.contentLength;
        if (
          typeof contentLength === "number" &&
          Number.isFinite(contentLength) &&
          contentLength > 0
        ) {
          totalBytes = Math.trunc(contentLength);
        }
        updateSnapshot({
          status: "downloading",
          downloadedBytes,
          totalBytes,
          assetSize: totalBytes ?? currentSnapshot.assetSize,
          progress: totalBytes
            ? Math.min(100, Math.round((downloadedBytes / totalBytes) * 100))
            : 0,
        });
        return;
      }
      if (event.event === "Progress") {
        const chunkLength = event.data?.chunkLength;
        if (typeof chunkLength === "number" && Number.isFinite(chunkLength) && chunkLength > 0) {
          downloadedBytes += Math.trunc(chunkLength);
        }
        const progress =
          totalBytes && totalBytes > 0
            ? Math.min(100, Math.round((downloadedBytes / totalBytes) * 100))
            : null;
        updateSnapshot({
          status: "downloading",
          downloadedBytes,
          totalBytes,
          progress,
        });
        return;
      }
      if (event.event === "Finished") {
        updateSnapshot({
          status: "verifying",
          downloadedBytes,
          totalBytes: totalBytes ?? (downloadedBytes > 0 ? downloadedBytes : null),
          progress: 100,
        });
      }
    });

    if (generation !== operationGeneration) {
      return cloneSnapshot(currentSnapshot);
    }

    updateDownloaded = true;
    const finalTotal = totalBytes ?? (downloadedBytes > 0 ? downloadedBytes : null);
    return updateSnapshot({
      status: "ready_to_install",
      downloadedBytes,
      totalBytes: finalTotal,
      assetSize: finalTotal ?? currentSnapshot.assetSize,
      progress: 100,
      canApplyInPlace: true,
      errorCode: null,
      errorMessage: null,
    });
  } catch (caught) {
    if (generation !== operationGeneration) {
      return cloneSnapshot(currentSnapshot);
    }
    updateDownloaded = false;
    const { errorCode, errorMessage } = classifyUpdaterError(caught, "download_failed");
    return updateSnapshot({
      status: "error",
      errorCode,
      errorMessage,
    });
  }
}

/** Cancels the active download by advancing the operation generation and restoring prior state. */
export function cancelTauriUpdateDownload(): AppUpdateSnapshot {
  operationGeneration += 1;
  updateDownloaded = false;
  return updateSnapshot({
    status: pendingUpdate ? "available" : "idle",
    downloadedBytes: 0,
    totalBytes: null,
    progress: null,
    errorCode: null,
    errorMessage: null,
  });
}

/**
 * Installs a verified update strictly in order:
 * 1) emit installing state -> 2) invoke prepare_update_install -> 3) update.install() -> 4) relaunch().
 */
export async function installTauriUpdate(): Promise<AppUpdateSnapshot> {
  ensureTauriRuntime();
  if (!pendingUpdate || !updateDownloaded) {
    return updateSnapshot({
      status: "error",
      errorCode: "download_missing",
      errorMessage: "Update package has not been downloaded yet.",
    });
  }

  const generation = ++operationGeneration;
  const target = pendingUpdate;
  updateSnapshot({
    status: "installing",
    errorCode: null,
    errorMessage: null,
  });

  try {
    const { invoke } = await import("@tauri-apps/api/core");
    await invoke("prepare_update_install");
    if (generation !== operationGeneration) {
      return cloneSnapshot(currentSnapshot);
    }
    await target.install();
    if (generation !== operationGeneration) {
      return cloneSnapshot(currentSnapshot);
    }
    const { relaunch } = await import("@tauri-apps/plugin-process");
    await relaunch();
    return cloneSnapshot(currentSnapshot);
  } catch (caught) {
    if (generation !== operationGeneration) {
      return cloneSnapshot(currentSnapshot);
    }
    const { errorCode, errorMessage } = classifyUpdaterError(caught, "install_failed");
    return updateSnapshot({
      status: "error",
      errorCode,
      errorMessage,
    });
  }
}

function resolveReleaseUrl(snapshot: AppUpdateSnapshot): string {
  const explicit = asHttpUrl(snapshot.releaseUrl);
  if (explicit) {
    return explicit;
  }
  const tag = asNonEmptyString(snapshot.releaseTag);
  if (tag) {
    return `${GITHUB_REPOSITORY_URL}/releases/tag/${encodeURIComponent(tag)}`;
  }
  return `${GITHUB_REPOSITORY_URL}/releases`;
}

/** Opens the release page in a browser tab, falling back to the release tag or releases index. */
export function openTauriUpdateDownload(): { ok: boolean } {
  if (typeof window === "undefined" || typeof window.open !== "function") {
    return { ok: false };
  }
  window.open(resolveReleaseUrl(currentSnapshot), "_blank", "noopener,noreferrer");
  return { ok: true };
}

/** Resets updater state machine and pending resources (for unit tests). */
export function resetTauriUpdaterForTest(): void {
  operationGeneration += 1;
  closePendingUpdate(pendingUpdate);
  pendingUpdate = null;
  updateDownloaded = false;
  currentSnapshot = createInitialSnapshot();
}
