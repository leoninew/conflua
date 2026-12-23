import { shellKind } from "@/services/shell/shellKind";

type CapacitorWindow = Window & {
  Capacitor?: {
    isNativePlatform?: () => boolean;
  };
};

export function isCapacitorNative(): boolean {
  if (typeof window === "undefined") {
    return false;
  }
  try {
    return Boolean((window as CapacitorWindow).Capacitor?.isNativePlatform?.());
  } catch {
    return false;
  }
}

export async function registerServiceWorker(): Promise<void> {
  if (
    typeof window === "undefined" ||
    shellKind() === "desktop" ||
    isCapacitorNative() ||
    !window.isSecureContext ||
    !("serviceWorker" in navigator)
  ) {
    return;
  }

  try {
    await navigator.serviceWorker.register("/sw.js", { scope: "/" });
  } catch {
    return;
  }
}
