import {
  APP_UPDATE_STATE_EVENT,
  parseAppUpdateSnapshot,
  type AppUpdatePlatform,
  type AppUpdateSnapshot,
} from "@/services/appUpdateTypes";

export type MaybePromise<T> = Promise<T> | T;

/**
 * Shared contract implemented by native shell updaters (desktop and Android).
 * Methods may return synchronously (Android WebView bridge) or asynchronously (desktop bridge).
 */
export interface ShellAppUpdateBridge {
  readonly platform: AppUpdatePlatform;
  isAvailable: () => boolean;
  getState: () => MaybePromise<AppUpdateSnapshot | null>;
  checkForUpdate: (manual?: boolean) => MaybePromise<AppUpdateSnapshot | null>;
  downloadUpdate: () => MaybePromise<AppUpdateSnapshot | null>;
  cancelDownload: () => MaybePromise<AppUpdateSnapshot | null>;
  installUpdate: () => MaybePromise<AppUpdateSnapshot | null>;
  openDownload?: () => MaybePromise<boolean>;
  subscribeState: (listener: (snapshot: AppUpdateSnapshot) => void) => () => void;
}

/** Subscribes to APP_UPDATE_STATE_EVENT on window, filtering snapshots to one platform. */
export function subscribeShellAppUpdateEvent(
  platform: AppUpdatePlatform,
  listener: (snapshot: AppUpdateSnapshot) => void,
): () => void {
  if (typeof window === "undefined" || typeof window.addEventListener !== "function") {
    return () => {};
  }
  const handler = (event: Event) => {
    const customEvent = event as CustomEvent<unknown>;
    const parsed = parseAppUpdateSnapshot(customEvent.detail);
    if (parsed && parsed.platform === platform) {
      listener(parsed);
    }
  };
  window.addEventListener(APP_UPDATE_STATE_EVENT, handler);
  return () => {
    window.removeEventListener(APP_UPDATE_STATE_EVENT, handler);
  };
}

/** Returns the first available update bridge in priority order, or null when unsupported. */
export function resolveShellAppUpdateBridge(
  bridges: readonly ShellAppUpdateBridge[],
): ShellAppUpdateBridge | null {
  for (const bridge of bridges) {
    if (bridge.isAvailable()) {
      return bridge;
    }
  }
  return null;
}
