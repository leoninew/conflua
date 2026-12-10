import {
  APP_UPDATE_STATE_EVENT,
  parseAppUpdateSnapshot,
  type AppUpdateSnapshot,
} from "@/services/appUpdateTypes";
import { isDesktopShell } from "@/services/remoteContext";

export interface PyWebViewUpdateApi {
  app_update_get_state?: () => Promise<unknown> | unknown;
  app_update_check?: (manual?: boolean) => Promise<unknown> | unknown;
  app_update_download?: () => Promise<unknown> | unknown;
  app_update_cancel?: () => Promise<unknown> | unknown;
  app_update_install?: () => Promise<unknown> | unknown;
  app_update_open_download?: () => Promise<unknown> | unknown;
}

declare global {
  interface PyWebViewApi {
    app_update_get_state?: () => Promise<unknown> | unknown;
    app_update_check?: (manual?: boolean) => Promise<unknown> | unknown;
    app_update_download?: () => Promise<unknown> | unknown;
    app_update_cancel?: () => Promise<unknown> | unknown;
    app_update_install?: () => Promise<unknown> | unknown;
    app_update_open_download?: () => Promise<unknown> | unknown;
  }
}

function desktopUpdateApi(): PyWebViewUpdateApi | undefined {
  if (typeof window === "undefined" || !isDesktopShell()) {
    return undefined;
  }
  return window.pywebview?.api;
}

export function canDesktopAppUpdate(): boolean {
  const api = desktopUpdateApi();
  return (
    typeof api?.app_update_get_state === "function" &&
    typeof api?.app_update_check === "function" &&
    typeof api?.app_update_download === "function"
  );
}

export async function getDesktopAppUpdateState(): Promise<AppUpdateSnapshot | null> {
  try {
    const api = desktopUpdateApi();
    if (typeof api?.app_update_get_state !== "function") {
      return null;
    }
    return parseAppUpdateSnapshot(await api.app_update_get_state());
  } catch {
    return null;
  }
}

export async function checkDesktopAppUpdate(manual = true): Promise<AppUpdateSnapshot | null> {
  try {
    const api = desktopUpdateApi();
    if (typeof api?.app_update_check !== "function") {
      return null;
    }
    return parseAppUpdateSnapshot(await api.app_update_check(manual));
  } catch {
    return null;
  }
}

export async function downloadDesktopAppUpdate(): Promise<AppUpdateSnapshot | null> {
  try {
    const api = desktopUpdateApi();
    if (typeof api?.app_update_download !== "function") {
      return null;
    }
    return parseAppUpdateSnapshot(await api.app_update_download());
  } catch {
    return null;
  }
}

export async function cancelDesktopAppUpdateDownload(): Promise<AppUpdateSnapshot | null> {
  try {
    const api = desktopUpdateApi();
    if (typeof api?.app_update_cancel !== "function") {
      return null;
    }
    return parseAppUpdateSnapshot(await api.app_update_cancel());
  } catch {
    return null;
  }
}

export async function installDesktopAppUpdate(): Promise<AppUpdateSnapshot | null> {
  try {
    const api = desktopUpdateApi();
    if (typeof api?.app_update_install !== "function") {
      return null;
    }
    return parseAppUpdateSnapshot(await api.app_update_install());
  } catch {
    return null;
  }
}

export async function openDesktopAppUpdateDownload(): Promise<boolean> {
  try {
    const api = desktopUpdateApi();
    if (typeof api?.app_update_open_download !== "function") {
      return false;
    }
    const result = await api.app_update_open_download();
    return Boolean(
      result &&
      typeof result === "object" &&
      !Array.isArray(result) &&
      (result as Record<string, unknown>).ok === true,
    );
  } catch {
    return false;
  }
}

export function subscribeDesktopAppUpdateState(
  listener: (snapshot: AppUpdateSnapshot) => void,
): () => void {
  if (typeof window === "undefined" || typeof window.addEventListener !== "function") {
    return () => {};
  }
  const handler = (event: Event) => {
    const customEvent = event as CustomEvent<unknown>;
    const parsed = parseAppUpdateSnapshot(customEvent.detail);
    if (parsed && parsed.platform === "desktop") {
      listener(parsed);
    }
  };
  window.addEventListener(APP_UPDATE_STATE_EVENT, handler);
  return () => {
    window.removeEventListener(APP_UPDATE_STATE_EVENT, handler);
  };
}
