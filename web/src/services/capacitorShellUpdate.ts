import {
  APP_UPDATE_STATE_EVENT,
  parseAppUpdateSnapshot,
  type AppUpdateSnapshot,
} from "@/services/appUpdateTypes";
import {
  callAndroidBridge,
  getAndroidShell,
  subscribeAndroidWindowEvent,
} from "@/services/capacitorBridgeCore";

export function canAndroidAppUpdate(): boolean {
  const shell = getAndroidShell();
  return (
    typeof shell?.getAppUpdateState === "function" &&
    typeof shell?.checkForAppUpdate === "function" &&
    typeof shell?.downloadAppUpdate === "function"
  );
}

export function getAndroidAppUpdateState(): AppUpdateSnapshot | null {
  return callAndroidBridge((shell) => {
    if (typeof shell.getAppUpdateState !== "function") {
      return null;
    }
    return parseAppUpdateSnapshot(shell.getAppUpdateState());
  }, null);
}

export function checkAndroidAppUpdate(manual = true): AppUpdateSnapshot | null {
  return callAndroidBridge((shell) => {
    if (typeof shell.checkForAppUpdate !== "function") {
      return null;
    }
    return parseAppUpdateSnapshot(shell.checkForAppUpdate(manual));
  }, null);
}

export function downloadAndroidAppUpdate(): AppUpdateSnapshot | null {
  return callAndroidBridge((shell) => {
    if (typeof shell.downloadAppUpdate !== "function") {
      return null;
    }
    return parseAppUpdateSnapshot(shell.downloadAppUpdate());
  }, null);
}

export function cancelAndroidAppUpdateDownload(): AppUpdateSnapshot | null {
  return callAndroidBridge((shell) => {
    if (typeof shell.cancelAppUpdateDownload !== "function") {
      return null;
    }
    return parseAppUpdateSnapshot(shell.cancelAppUpdateDownload());
  }, null);
}

export function installAndroidAppUpdate(): AppUpdateSnapshot | null {
  return callAndroidBridge((shell) => {
    if (typeof shell.installAppUpdate !== "function") {
      return null;
    }
    return parseAppUpdateSnapshot(shell.installAppUpdate());
  }, null);
}

export function subscribeAndroidAppUpdateState(
  listener: (snapshot: AppUpdateSnapshot) => void,
): () => void {
  return subscribeAndroidWindowEvent(
    APP_UPDATE_STATE_EVENT,
    (detail) => {
      const parsed = parseAppUpdateSnapshot(detail);
      return parsed && parsed.platform === "android" ? parsed : null;
    },
    listener,
  );
}
