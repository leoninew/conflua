import { isDesktopNative } from "@/services/remoteContext";

declare global {
  interface Window {
    __confluaAndroidShell?: { openServerSwitcher?: () => void };
  }
}

function androidShell() {
  if (typeof window === "undefined" || isDesktopNative()) {
    return undefined;
  }
  return window.__confluaAndroidShell;
}

export function canOpenAndroidServerSwitcher(): boolean {
  return typeof androidShell()?.openServerSwitcher === "function";
}

export function openAndroidServerSwitcher(): boolean {
  try {
    const shell = androidShell();
    if (typeof shell?.openServerSwitcher !== "function") {
      return false;
    }
    shell.openServerSwitcher();
    return true;
  } catch {
    return false;
  }
}
