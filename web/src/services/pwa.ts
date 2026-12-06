import { isDesktopNative } from "@/services/remoteContext";

export async function registerServiceWorker(): Promise<void> {
  if (
    typeof window === "undefined" ||
    isDesktopNative() ||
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
