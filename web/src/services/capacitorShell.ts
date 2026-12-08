import type { ResolvedLanguage } from "@/i18n";
import type { ThemePreference } from "@/services/preferencesApi";
import { isDesktopShell } from "@/services/remoteContext";

export type AndroidHostManagerMode = "switch" | "add" | "manage";

export interface AndroidShellActiveHost {
  id: string;
  label: string;
  mode: "lan" | "gate";
  origin: string;
  instanceId?: string;
}

export interface AndroidShellHostItem extends AndroidShellActiveHost {
  lastUsedAt?: number;
  labelCustomized?: boolean;
}

export interface AndroidShellInfo {
  apiVersion: number;
  platform: "android";
  appVersion: string;
  deviceLabel: string;
  gateOrigin?: string;
  defaultGateOrigin?: string;
  activeHost: AndroidShellActiveHost | null;
  hosts?: AndroidShellHostItem[];
  hostCount: number;
  canScanQr: boolean;
}

export interface AndroidShellMutationResult {
  ok: boolean;
  error?: string;
  shellInfo?: AndroidShellInfo | null;
}

interface AndroidShellBridge {
  openServerSwitcher?: () => void;
  getShellInfo?: () => string | AndroidShellInfo | null | undefined;
  openHostManager?: (mode?: AndroidHostManagerMode) => void;
  syncAppearance?: (theme: ThemePreference, locale: ResolvedLanguage) => void;
  reportHostLabel?: (label: string) => void;
  setGateOrigin?: (origin: string, connectNow: boolean) => string | AndroidShellMutationResult;
  addHost?: (
    input: string,
    label: string,
    connectNow: boolean,
  ) => string | AndroidShellMutationResult;
  selectHost?: (id: string) => string | AndroidShellMutationResult;
  renameHost?: (id: string, label: string) => string | AndroidShellMutationResult;
  removeHost?: (id: string) => string | AndroidShellMutationResult;
}

declare global {
  interface Window {
    __confluaAndroidShell?: AndroidShellBridge;
  }
}

function androidShell(): AndroidShellBridge | undefined {
  if (typeof window === "undefined" || isDesktopShell()) {
    return undefined;
  }
  return window.__confluaAndroidShell;
}

function parseHostItem(value: unknown): AndroidShellHostItem | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return null;
  }
  const raw = value as Record<string, unknown>;
  const id = typeof raw.id === "string" ? raw.id.trim() : "";
  const label = typeof raw.label === "string" ? raw.label.trim() : "";
  const mode = raw.mode === "lan" || raw.mode === "gate" ? raw.mode : null;
  const origin = typeof raw.origin === "string" ? raw.origin.trim() : "";
  if (!id || !mode || !origin) {
    return null;
  }
  const instanceId =
    typeof raw.instanceId === "string" && raw.instanceId.trim() ? raw.instanceId.trim() : undefined;
  const lastUsedAt =
    typeof raw.lastUsedAt === "number" && Number.isFinite(raw.lastUsedAt)
      ? raw.lastUsedAt
      : undefined;
  const labelCustomized =
    typeof raw.labelCustomized === "boolean" ? raw.labelCustomized : undefined;
  return {
    id,
    label: label || instanceId || origin,
    mode,
    origin,
    ...(instanceId ? { instanceId } : {}),
    ...(lastUsedAt !== undefined ? { lastUsedAt } : {}),
    ...(labelCustomized !== undefined ? { labelCustomized } : {}),
  };
}

function parseShellInfoValue(rawResult: unknown): AndroidShellInfo | null {
  const parsed: unknown =
    typeof rawResult === "string" ? (JSON.parse(rawResult) as unknown) : rawResult;
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    return null;
  }
  const body = parsed as Record<string, unknown>;
  if (body.platform !== "android") {
    return null;
  }
  const apiVersion = typeof body.apiVersion === "number" ? body.apiVersion : 1;
  const appVersion = typeof body.appVersion === "string" ? body.appVersion.trim() : "";
  const deviceLabel = typeof body.deviceLabel === "string" ? body.deviceLabel.trim() : "";
  const gateOrigin =
    typeof body.gateOrigin === "string" && body.gateOrigin.trim()
      ? body.gateOrigin.trim()
      : undefined;
  const defaultGateOrigin =
    typeof body.defaultGateOrigin === "string" && body.defaultGateOrigin.trim()
      ? body.defaultGateOrigin.trim()
      : undefined;
  const hosts = Array.isArray(body.hosts)
    ? body.hosts.map(parseHostItem).filter((item): item is AndroidShellHostItem => item !== null)
    : undefined;
  const hostCount =
    typeof body.hostCount === "number" && Number.isFinite(body.hostCount)
      ? Math.max(0, Math.floor(body.hostCount))
      : (hosts?.length ?? 0);
  const canScanQr = Boolean(body.canScanQr);
  return {
    apiVersion,
    platform: "android",
    appVersion,
    deviceLabel,
    ...(gateOrigin ? { gateOrigin } : {}),
    ...(defaultGateOrigin ? { defaultGateOrigin } : {}),
    activeHost: parseHostItem(body.activeHost),
    ...(hosts !== undefined ? { hosts } : {}),
    hostCount,
    canScanQr,
  };
}

function parseMutationResult(rawResult: unknown): AndroidShellMutationResult {
  const parsed: unknown =
    typeof rawResult === "string" ? (JSON.parse(rawResult) as unknown) : rawResult;
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    return { ok: false, error: "invalid_response" };
  }
  const body = parsed as Record<string, unknown>;
  const ok = Boolean(body.ok);
  const error = typeof body.error === "string" && body.error.trim() ? body.error.trim() : undefined;
  const shellInfo = body.shellInfo !== undefined ? parseShellInfoValue(body.shellInfo) : undefined;
  return {
    ok,
    ...(error ? { error } : {}),
    ...(shellInfo !== undefined ? { shellInfo } : {}),
  };
}

export function getAndroidShellInfo(): AndroidShellInfo | null {
  try {
    const shell = androidShell();
    if (typeof shell?.getShellInfo !== "function") {
      return null;
    }
    return parseShellInfoValue(shell.getShellInfo());
  } catch {
    return null;
  }
}

export function isAndroidShell(): boolean {
  const shell = androidShell();
  return (
    typeof shell?.openHostManager === "function" ||
    typeof shell?.openServerSwitcher === "function" ||
    typeof shell?.getShellInfo === "function"
  );
}

export function canOpenAndroidServerSwitcher(): boolean {
  const shell = androidShell();
  return (
    typeof shell?.openHostManager === "function" || typeof shell?.openServerSwitcher === "function"
  );
}

export function canManageAndroidHostsInline(): boolean {
  const shell = androidShell();
  return (
    typeof shell?.getShellInfo === "function" &&
    typeof shell?.setGateOrigin === "function" &&
    typeof shell?.addHost === "function" &&
    typeof shell?.selectHost === "function" &&
    typeof shell?.renameHost === "function" &&
    typeof shell?.removeHost === "function"
  );
}

export function openAndroidHostManager(mode: AndroidHostManagerMode = "switch"): boolean {
  try {
    const shell = androidShell();
    if (typeof shell?.openHostManager === "function") {
      shell.openHostManager(mode);
      return true;
    }
    if (typeof shell?.openServerSwitcher === "function") {
      shell.openServerSwitcher();
      return true;
    }
    return false;
  } catch {
    return false;
  }
}

export function openAndroidServerSwitcher(): boolean {
  return openAndroidHostManager("switch");
}

export function syncAndroidAppearance(theme: ThemePreference, locale: ResolvedLanguage): boolean {
  try {
    const shell = androidShell();
    if (typeof shell?.syncAppearance !== "function") {
      return false;
    }
    shell.syncAppearance(theme, locale);
    return true;
  } catch {
    return false;
  }
}

export function reportAndroidHostLabel(label: string | undefined): boolean {
  const trimmed = label?.trim();
  if (!trimmed) {
    return false;
  }
  try {
    const shell = androidShell();
    if (typeof shell?.reportHostLabel !== "function") {
      return false;
    }
    shell.reportHostLabel(trimmed);
    return true;
  } catch {
    return false;
  }
}

export function setAndroidGateOrigin(
  origin: string,
  connectNow = false,
): AndroidShellMutationResult {
  try {
    const shell = androidShell();
    if (typeof shell?.setGateOrigin !== "function") {
      return { ok: false, error: "unavailable" };
    }
    return parseMutationResult(shell.setGateOrigin(origin, connectNow));
  } catch {
    return { ok: false, error: "bridge_error" };
  }
}

export function addAndroidHost(
  input: string,
  label = "",
  connectNow = true,
): AndroidShellMutationResult {
  try {
    const shell = androidShell();
    if (typeof shell?.addHost !== "function") {
      return { ok: false, error: "unavailable" };
    }
    return parseMutationResult(shell.addHost(input, label, connectNow));
  } catch {
    return { ok: false, error: "bridge_error" };
  }
}

export function selectAndroidHost(id: string): AndroidShellMutationResult {
  try {
    const shell = androidShell();
    if (typeof shell?.selectHost !== "function") {
      return { ok: false, error: "unavailable" };
    }
    return parseMutationResult(shell.selectHost(id));
  } catch {
    return { ok: false, error: "bridge_error" };
  }
}

export function renameAndroidHost(id: string, label: string): AndroidShellMutationResult {
  try {
    const shell = androidShell();
    if (typeof shell?.renameHost !== "function") {
      return { ok: false, error: "unavailable" };
    }
    return parseMutationResult(shell.renameHost(id, label));
  } catch {
    return { ok: false, error: "bridge_error" };
  }
}

export function removeAndroidHost(id: string): AndroidShellMutationResult {
  try {
    const shell = androidShell();
    if (typeof shell?.removeHost !== "function") {
      return { ok: false, error: "unavailable" };
    }
    return parseMutationResult(shell.removeHost(id));
  } catch {
    return { ok: false, error: "bridge_error" };
  }
}
