import { computed, readonly, ref } from "vue";

import { GITHUB_REPOSITORY_URL } from "@/services/appMeta";
import {
  hasActionableUpdate,
  type AppUpdatePlatform,
  type AppUpdateSnapshot,
} from "@/services/appUpdateTypes";
import {
  canAndroidAppUpdate,
  cancelAndroidAppUpdateDownload,
  checkAndroidAppUpdate,
  downloadAndroidAppUpdate,
  getAndroidAppUpdateState,
  installAndroidAppUpdate,
  subscribeAndroidAppUpdateState,
} from "@/services/capacitorShell";
import {
  canDesktopAppUpdate,
  cancelDesktopAppUpdateDownload,
  checkDesktopAppUpdate,
  downloadDesktopAppUpdate,
  getDesktopAppUpdateState,
  installDesktopAppUpdate,
  openDesktopAppUpdateDownload,
  subscribeDesktopAppUpdateState,
} from "@/services/desktopUpdate";

export type {
  AppUpdatePlatform,
  AppUpdateSnapshot,
  AppUpdateStatus,
} from "@/services/appUpdateTypes";

const STARTUP_CHECK_DELAY_MS = 2500;

const snapshot = ref<AppUpdateSnapshot | null>(null);
const supportedPlatform = ref<AppUpdatePlatform | null>(null);
let initialized = false;
let unsubscribeEvent: (() => void) | null = null;
let readyListener: (() => void) | null = null;
let startupTimer: ReturnType<typeof setTimeout> | null = null;

function detectPlatform(): AppUpdatePlatform | null {
  if (canAndroidAppUpdate()) {
    return "android";
  }
  if (canDesktopAppUpdate()) {
    return "desktop";
  }
  return null;
}

function applySnapshot(next: AppUpdateSnapshot | null): void {
  if (next) {
    snapshot.value = next;
  }
}

function bindPlatformEvents(platform: AppUpdatePlatform): void {
  unsubscribeEvent?.();
  unsubscribeEvent =
    platform === "android"
      ? subscribeAndroidAppUpdateState(applySnapshot)
      : subscribeDesktopAppUpdateState(applySnapshot);
}

export async function refreshAppUpdateState(): Promise<AppUpdateSnapshot | null> {
  const platform = detectPlatform();
  supportedPlatform.value = platform;
  if (!platform) {
    return null;
  }
  bindPlatformEvents(platform);
  const current =
    platform === "android" ? getAndroidAppUpdateState() : await getDesktopAppUpdateState();
  applySnapshot(current);
  return current;
}

export async function checkForAppUpdate(manual = true): Promise<AppUpdateSnapshot | null> {
  const platform = detectPlatform();
  supportedPlatform.value = platform;
  if (!platform) {
    return null;
  }
  bindPlatformEvents(platform);
  const result =
    platform === "android" ? checkAndroidAppUpdate(manual) : await checkDesktopAppUpdate(manual);
  applySnapshot(result);
  return result;
}

export async function downloadAppUpdate(): Promise<AppUpdateSnapshot | null> {
  const platform = detectPlatform();
  supportedPlatform.value = platform;
  if (!platform) {
    return null;
  }
  bindPlatformEvents(platform);
  const result =
    platform === "android" ? downloadAndroidAppUpdate() : await downloadDesktopAppUpdate();
  applySnapshot(result);
  return result;
}

export async function cancelAppUpdateDownload(): Promise<AppUpdateSnapshot | null> {
  const platform = detectPlatform();
  supportedPlatform.value = platform;
  if (!platform) {
    return null;
  }
  const result =
    platform === "android"
      ? cancelAndroidAppUpdateDownload()
      : await cancelDesktopAppUpdateDownload();
  applySnapshot(result);
  return result;
}

export async function installAppUpdate(): Promise<AppUpdateSnapshot | null> {
  const platform = detectPlatform();
  supportedPlatform.value = platform;
  if (!platform) {
    return null;
  }
  const result =
    platform === "android" ? installAndroidAppUpdate() : await installDesktopAppUpdate();
  applySnapshot(result);
  return result;
}

export async function openAppUpdateDownload(): Promise<boolean> {
  if (detectPlatform() !== "desktop") {
    return false;
  }
  return openDesktopAppUpdateDownload();
}

export function initAppUpdate(options?: { checkOnStartup?: boolean; delayMs?: number }): void {
  const platform = detectPlatform();
  supportedPlatform.value = platform;

  if (
    typeof window !== "undefined" &&
    !readyListener &&
    typeof window.addEventListener === "function"
  ) {
    readyListener = () => {
      const detected = detectPlatform();
      if (detected && supportedPlatform.value !== detected) {
        supportedPlatform.value = detected;
        bindPlatformEvents(detected);
        void refreshAppUpdateState().then(() => {
          if (options?.checkOnStartup !== false) {
            void checkForAppUpdate(false);
          }
        });
      }
    };
    window.addEventListener("pywebviewready", readyListener);
  }

  if (!platform) {
    return;
  }
  bindPlatformEvents(platform);
  if (initialized) {
    return;
  }
  initialized = true;
  void refreshAppUpdateState();

  if (options?.checkOnStartup === false) {
    return;
  }
  const delay = options?.delayMs ?? STARTUP_CHECK_DELAY_MS;
  if (delay <= 0) {
    void checkForAppUpdate(false);
    return;
  }
  startupTimer = setTimeout(() => {
    startupTimer = null;
    void checkForAppUpdate(false);
  }, delay);
}

export function useAppUpdate() {
  const available = computed(() => supportedPlatform.value !== null || detectPlatform() !== null);
  const hasUpdate = computed(() => hasActionableUpdate(snapshot.value));
  const platform = computed(() => supportedPlatform.value ?? detectPlatform());
  const releaseUrl = computed(() => {
    const current = snapshot.value;
    if (current?.releaseUrl) {
      return current.releaseUrl;
    }
    if (current?.releaseTag) {
      return `${GITHUB_REPOSITORY_URL}/releases/tag/${encodeURIComponent(current.releaseTag)}`;
    }
    return `${GITHUB_REPOSITORY_URL}/releases`;
  });
  return {
    available,
    platform,
    state: readonly(snapshot),
    hasUpdate,
    releaseUrl,
    refresh: refreshAppUpdateState,
    checkForUpdate: checkForAppUpdate,
    downloadUpdate: downloadAppUpdate,
    cancelDownload: cancelAppUpdateDownload,
    installUpdate: installAppUpdate,
    openDownload: openAppUpdateDownload,
  };
}

export function resetAppUpdateForTest(): void {
  if (startupTimer !== null) {
    clearTimeout(startupTimer);
    startupTimer = null;
  }
  unsubscribeEvent?.();
  unsubscribeEvent = null;
  if (
    readyListener &&
    typeof window !== "undefined" &&
    typeof window.removeEventListener === "function"
  ) {
    window.removeEventListener("pywebviewready", readyListener);
  }
  readyListener = null;
  initialized = false;
  supportedPlatform.value = null;
  snapshot.value = null;
}
