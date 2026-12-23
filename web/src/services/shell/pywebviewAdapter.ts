import type { DesktopShellBridge } from "@/services/shell/desktopBridge";

declare global {
  interface Window {
    pywebview?: {
      api?: DesktopShellBridge;
    };
  }
}

export function getPyWebViewApi(): DesktopShellBridge | undefined {
  return typeof window !== "undefined" ? window.pywebview?.api : undefined;
}

export function onPyWebViewReady(listener: () => void): () => void {
  if (
    typeof window === "undefined" ||
    typeof window.addEventListener !== "function" ||
    typeof window.removeEventListener !== "function"
  ) {
    return () => {};
  }
  const target = window;
  target.addEventListener("pywebviewready", listener);
  return () => {
    target.removeEventListener("pywebviewready", listener);
  };
}
