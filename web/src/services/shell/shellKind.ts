export type ShellKind = "desktop" | "android" | "browser";
export type TauriUpdaterMode = "tauri" | "bridge";

export interface DesktopShellMarker {
  kind: string;
  apiVersion: number;
  token?: string;
  updaterMode?: TauriUpdaterMode;
}

declare global {
  interface Window {
    __confluaDesktopShell?: DesktopShellMarker;
  }
}

type ShellProbeWindow = Window & {
  pywebview?: unknown;
  __confluaAndroidShell?: unknown;
  __TAURI_INTERNALS__?: unknown;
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

/** True only when the page was initialized by the Tauri desktop shell marker. */
export function isTauriShell(): boolean {
  return typeof window !== "undefined" && window.__confluaDesktopShell?.kind === "tauri";
}

/** True only when the Tauri IPC runtime internals are injected on window. */
export function hasTauriInternals(): boolean {
  if (typeof window === "undefined") {
    return false;
  }
  return Boolean((window as ShellProbeWindow).__TAURI_INTERNALS__);
}

/** Reads the per-run desktop API token injected by the Tauri shell (plan C05). */
export function getTauriDesktopToken(): string | undefined {
  if (!isTauriShell()) {
    return undefined;
  }
  const raw = window.__confluaDesktopShell?.token;
  if (typeof raw !== "string") {
    return undefined;
  }
  const trimmed = raw.trim();
  return trimmed.length > 0 ? trimmed : undefined;
}

/** Returns the active updater mode for the Tauri desktop shell (defaults to "bridge"). */
export function getTauriUpdaterMode(): TauriUpdaterMode {
  if (isTauriShell() && window.__confluaDesktopShell?.updaterMode === "tauri") {
    return "tauri";
  }
  return "bridge";
}
