export type ShellKind = "desktop" | "android" | "browser";

export interface DesktopShellMarker {
  kind: string;
  apiVersion: number;
}

declare global {
  interface Window {
    __confluaDesktopShell?: DesktopShellMarker;
  }
}

type ShellProbeWindow = Window & {
  pywebview?: unknown;
  __confluaAndroidShell?: unknown;
};

/**
 * Returns the active host shell kind by reading window markers on every call.
 * Kept synchronous, side-effect-free, and uncached so startup and tests stay consistent.
 */
export function shellKind(): ShellKind {
  if (typeof window === "undefined") {
    return "browser";
  }
  const probe = window as ShellProbeWindow;
  if (probe.__confluaDesktopShell || probe.pywebview) {
    return "desktop";
  }
  if (probe.__confluaAndroidShell) {
    return "android";
  }
  return "browser";
}
