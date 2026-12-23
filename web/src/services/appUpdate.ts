import { computed, readonly, ref } from "vue";

import { GITHUB_REPOSITORY_URL } from "@/services/appMeta";
import {
  hasActionableUpdate,
  type AppUpdatePlatform,
  type AppUpdateSnapshot,
} from "@/services/appUpdateTypes";
import { androidAppUpdateBridge } from "@/services/capacitorShell";
import { desktopAppUpdateBridge } from "@/services/desktopUpdate";
import {
  resolveShellAppUpdateBridge,
  type MaybePromise,
  type ShellAppUpdateBridge,
} from "@/services/shell/appUpdateBridge";
import { onDesktopShellReady } from "@/services/shell/desktopBridge";

export type {
  AppUpdatePlatform,
  AppUpdateSnapshot,
  AppUpdateStatus,
} from "@/services/appUpdateTypes";

const STARTUP_CHECK_DELAY_MS = 2500;
const UPDATE_BRIDGES: readonly ShellAppUpdateBridge[] = [
  androidAppUpdateBridge,
  desktopAppUpdateBridge,
];

const snapshot = ref<AppUpdateSnapshot | null>(null);
const supportedPlatform = ref<AppUpdatePlatform | null>(null);
let initialized = false;
let unsubscribeEvent: (() => void) | null = null;
let unsubscribeReady: (() => void) | null = null;
let startupTimer: ReturnType<typeof setTimeout> | null = null;

function detectBridge(): ShellAppUpdateBridge | null {
  return resolveShellAppUpdateBridge(UPDATE_BRIDGES);
}

function applySnapshot(next: AppUpdateSnapshot | null): void {
  if (next) {
    snapshot.value = next;
  }
}

function isPromiseLike<T>(value: MaybePromise<T>): value is Promise<T> {
  return Boolean(value) && typeof (value as Promise<T>).then === "function";
}

function applyAndResolveSnapshot(
  result: MaybePromise<AppUpdateSnapshot | null>,
): Promise<AppUpdateSnapshot | null> {
  if (isPromiseLike(result)) {
    return result.then((resolved) => {
      applySnapshot(resolved);
      return resolved;
    });
  }
  applySnapshot(result);
  return Promise.resolve(result);
}

function bindPlatformEvents(bridge: ShellAppUpdateBridge): void {
  unsubscribeEvent?.();
  unsubscribeEvent = bridge.subscribeState(applySnapshot);
}

export function refreshAppUpdateState(): Promise<AppUpdateSnapshot | null> {
  const bridge = detectBridge();
  supportedPlatform.value = bridge?.platform ?? null;
  if (!bridge) {
    return Promise.resolve(null);
  }
  bindPlatformEvents(bridge);
  return applyAndResolveSnapshot(bridge.getState());
}

export function checkForAppUpdate(manual = true): Promise<AppUpdateSnapshot | null> {
  const bridge = detectBridge();
  supportedPlatform.value = bridge?.platform ?? null;
  if (!bridge) {
    return Promise.resolve(null);
  }
  bindPlatformEvents(bridge);
  return applyAndResolveSnapshot(bridge.checkForUpdate(manual));
}

export function downloadAppUpdate(): Promise<AppUpdateSnapshot | null> {
  const bridge = detectBridge();
  supportedPlatform.value = bridge?.platform ?? null;
  if (!bridge) {
    return Promise.resolve(null);
  }
  bindPlatformEvents(bridge);
  return applyAndResolveSnapshot(bridge.downloadUpdate());
}

export function cancelAppUpdateDownload(): Promise<AppUpdateSnapshot | null> {
  const bridge = detectBridge();
  supportedPlatform.value = bridge?.platform ?? null;
  if (!bridge) {
    return Promise.resolve(null);
  }
  return applyAndResolveSnapshot(bridge.cancelDownload());
}

export function installAppUpdate(): Promise<AppUpdateSnapshot | null> {
  const bridge = detectBridge();
  supportedPlatform.value = bridge?.platform ?? null;
  if (!bridge) {
    return Promise.resolve(null);
  }
  return applyAndResolveSnapshot(bridge.installUpdate());
}

export async function openAppUpdateDownload(): Promise<boolean> {
  const bridge = detectBridge();
  if (!bridge?.openDownload) {
    return false;
  }
  return Boolean(await bridge.openDownload());
}

export function initAppUpdate(options?: { checkOnStartup?: boolean; delayMs?: number }): void {
  const bridge = detectBridge();
  supportedPlatform.value = bridge?.platform ?? null;

  if (
    typeof window !== "undefined" &&
    !unsubscribeReady &&
    typeof window.addEventListener === "function"
  ) {
    unsubscribeReady = onDesktopShellReady(() => {
      const detected = detectBridge();
      if (detected && supportedPlatform.value !== detected.platform) {
        supportedPlatform.value = detected.platform;
        bindPlatformEvents(detected);
        void refreshAppUpdateState().then(() => {
          if (options?.checkOnStartup !== false) {
            void checkForAppUpdate(false);
          }
        });
      }
    });
  }

  if (!bridge) {
    return;
  }
  bindPlatformEvents(bridge);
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
  const available = computed(() => supportedPlatform.value !== null || detectBridge() !== null);
  const hasUpdate = computed(() => hasActionableUpdate(snapshot.value));
  const platform = computed(() => supportedPlatform.value ?? detectBridge()?.platform ?? null);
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
  unsubscribeReady?.();
  unsubscribeReady = null;
  initialized = false;
  supportedPlatform.value = null;
  snapshot.value = null;
}
