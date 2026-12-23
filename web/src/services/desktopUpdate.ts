import {
  APP_UPDATE_STATE_EVENT,
  parseAppUpdateSnapshot,
  type AppUpdateSnapshot,
} from "@/services/appUpdateTypes";
import { isDesktopShell } from "@/services/remoteContext";
import { getDesktopShellBridge, type DesktopShellBridge } from "@/services/shell/desktopBridge";

export type PyWebViewUpdateApi = Pick<
  DesktopShellBridge,
  | "app_update_get_state"
  | "app_update_check"
  | "app_update_download"
  | "app_update_cancel"
  | "app_update_install"
  | "app_update_open_download"
>;

function desktopUpdateApi(): PyWebViewUpdateApi | undefined {
  if (typeof window === "undefined" || !isDesktopShell()) {
    return undefined;
  }
  return getDesktopShellBridge();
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
