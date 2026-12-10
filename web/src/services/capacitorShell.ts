import type { ResolvedLanguage } from "@/i18n";
import type { ThemePreference } from "@/services/preferencesApi";
import { isDesktopShell } from "@/services/remoteContext";

export interface AndroidShellGatewayItem {
  id: string;
  label: string;
  origin: string;
  lastUsedAt?: number;
  labelCustomized?: boolean;
}

export interface AndroidShellInfo {
  apiVersion: number;
  platform: "android";
  appVersion: string;
  deviceLabel: string;
  defaultGatewayOrigin?: string;
  activeGateway: AndroidShellGatewayItem | null;
  gateways?: AndroidShellGatewayItem[];
  gatewayCount: number;
  canScanQr: boolean;
}

export const ANDROID_GATEWAY_SWITCH_RESULT_EVENT = "conflua-gateway-switch-result";
export const ANDROID_SPEECH_STATE_EVENT = "conflua-tts-state";

export type AndroidSpeechState = "start" | "done" | "error" | "stopped";

export interface AndroidSpeechStateDetail {
  utteranceId: string;
  state: AndroidSpeechState;
}

export interface AndroidShellMutationResult {
  ok: boolean;
  pending?: boolean;
  requestId?: string;
  error?: string;
  message?: string;
  gateway?: AndroidShellGatewayItem | null;
  shellInfo?: AndroidShellInfo | null;
}

export interface AndroidGatewaySwitchResultDetail {
  requestId?: string;
  id?: string;
  origin?: string;
  ok: boolean;
  error?: string;
  message?: string;
  shellInfo?: AndroidShellInfo | null;
}

interface AndroidShellBridge {
  getShellInfo?: () => string | AndroidShellInfo | null | undefined;
  syncAppearance?: (theme: ThemePreference, locale: ResolvedLanguage) => void;
  consumePendingConnectionsLanding?: () => boolean;
  notifyAppReady?: () => void;
  speakText?: (utteranceId: string, text: string, lang: string) => boolean;
  stopSpeaking?: () => void;
  addGateway?: (
    origin: string,
    label: string,
    connectNow: boolean,
  ) => string | AndroidShellMutationResult;
  addGatewayAndStayOnConnections?: (
    origin: string,
    label: string,
    connectNow: boolean,
  ) => string | AndroidShellMutationResult;
  selectGateway?: (id: string) => string | AndroidShellMutationResult;
  selectGatewayAndStayOnConnections?: (id: string) => string | AndroidShellMutationResult;
  reloadGateway?: () => void;
  renameGateway?: (id: string, label: string) => string | AndroidShellMutationResult;
  removeGateway?: (id: string) => string | AndroidShellMutationResult;
  restoreDefaultGateway?: (connectNow: boolean) => string | AndroidShellMutationResult;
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

function parseGatewayItem(value: unknown): AndroidShellGatewayItem | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return null;
  }
  const raw = value as Record<string, unknown>;
  const id = typeof raw.id === "string" ? raw.id.trim() : "";
  const label = typeof raw.label === "string" ? raw.label.trim() : "";
  const origin = typeof raw.origin === "string" ? raw.origin.trim() : "";
  if (!id || !origin) {
    return null;
  }
  const lastUsedAt =
    typeof raw.lastUsedAt === "number" && Number.isFinite(raw.lastUsedAt)
      ? raw.lastUsedAt
      : undefined;
  const labelCustomized =
    typeof raw.labelCustomized === "boolean" ? raw.labelCustomized : undefined;
  return {
    id,
    label: label || origin,
    origin,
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
  const rawDefaultOrigin =
    typeof body.defaultGatewayOrigin === "string"
      ? body.defaultGatewayOrigin
      : typeof body.defaultGateOrigin === "string"
        ? body.defaultGateOrigin
        : "";
  const defaultGatewayOrigin = rawDefaultOrigin.trim() || undefined;
  const gateways = Array.isArray(body.gateways)
    ? body.gateways
        .map(parseGatewayItem)
        .filter((item): item is AndroidShellGatewayItem => item !== null)
    : undefined;
  const activeGateway = parseGatewayItem(body.activeGateway ?? body.activeHost);
  const rawCount =
    typeof body.gatewayCount === "number" && Number.isFinite(body.gatewayCount)
      ? body.gatewayCount
      : typeof body.hostCount === "number" && Number.isFinite(body.hostCount)
        ? body.hostCount
        : (gateways?.length ?? (activeGateway ? 1 : 0));
  const gatewayCount = Math.max(0, Math.floor(rawCount));
  const canScanQr = Boolean(body.canScanQr);
  return {
    apiVersion,
    platform: "android",
    appVersion,
    deviceLabel,
    ...(defaultGatewayOrigin ? { defaultGatewayOrigin } : {}),
    activeGateway,
    ...(gateways !== undefined ? { gateways } : {}),
    gatewayCount,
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
  const pending = typeof body.pending === "boolean" ? body.pending : undefined;
  const requestId =
    typeof body.requestId === "string" && body.requestId.trim() ? body.requestId.trim() : undefined;
  const error = typeof body.error === "string" && body.error.trim() ? body.error.trim() : undefined;
  const message =
    typeof body.message === "string" && body.message.trim() ? body.message.trim() : undefined;
  const gateway = body.gateway !== undefined ? parseGatewayItem(body.gateway) : undefined;
  const shellInfo = body.shellInfo !== undefined ? parseShellInfoValue(body.shellInfo) : undefined;
  return {
    ok,
    ...(pending !== undefined ? { pending } : {}),
    ...(requestId ? { requestId } : {}),
    ...(error ? { error } : {}),
    ...(message ? { message } : {}),
    ...(gateway !== undefined ? { gateway } : {}),
    ...(shellInfo !== undefined ? { shellInfo } : {}),
  };
}

export function parseAndroidGatewaySwitchResult(
  rawDetail: unknown,
): AndroidGatewaySwitchResultDetail | null {
  let parsed: unknown = rawDetail;
  if (typeof rawDetail === "string") {
    try {
      parsed = JSON.parse(rawDetail) as unknown;
    } catch {
      return null;
    }
  }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    return null;
  }
  const body = parsed as Record<string, unknown>;
  const ok = Boolean(body.ok);
  const requestId =
    typeof body.requestId === "string" && body.requestId.trim() ? body.requestId.trim() : undefined;
  const id = typeof body.id === "string" && body.id.trim() ? body.id.trim() : undefined;
  const origin =
    typeof body.origin === "string" && body.origin.trim() ? body.origin.trim() : undefined;
  const error = typeof body.error === "string" && body.error.trim() ? body.error.trim() : undefined;
  const message =
    typeof body.message === "string" && body.message.trim() ? body.message.trim() : undefined;
  const shellInfo = body.shellInfo !== undefined ? parseShellInfoValue(body.shellInfo) : undefined;
  return {
    ok,
    ...(requestId ? { requestId } : {}),
    ...(id ? { id } : {}),
    ...(origin ? { origin } : {}),
    ...(error ? { error } : {}),
    ...(message ? { message } : {}),
    ...(shellInfo !== undefined ? { shellInfo } : {}),
  };
}

export function subscribeAndroidGatewaySwitchResult(
  listener: (detail: AndroidGatewaySwitchResultDetail) => void,
): () => void {
  if (typeof window === "undefined" || typeof window.addEventListener !== "function") {
    return () => {};
  }
  const handler = (event: Event) => {
    const customEvent = event as CustomEvent<unknown>;
    const detail = parseAndroidGatewaySwitchResult(customEvent.detail);
    if (detail) {
      listener(detail);
    }
  };
  window.addEventListener(ANDROID_GATEWAY_SWITCH_RESULT_EVENT, handler);
  return () => {
    window.removeEventListener(ANDROID_GATEWAY_SWITCH_RESULT_EVENT, handler);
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
  return typeof shell?.getShellInfo === "function";
}

export function canManageAndroidGatewaysInline(): boolean {
  const shell = androidShell();
  return (
    typeof shell?.getShellInfo === "function" &&
    typeof shell?.addGateway === "function" &&
    typeof shell?.selectGateway === "function" &&
    typeof shell?.renameGateway === "function" &&
    typeof shell?.removeGateway === "function" &&
    typeof shell?.restoreDefaultGateway === "function"
  );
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

export function addAndroidGateway(
  origin: string,
  label = "",
  connectNow = true,
  options?: { stayOnConnections?: boolean },
): AndroidShellMutationResult {
  try {
    const shell = androidShell();
    if (options?.stayOnConnections && typeof shell?.addGatewayAndStayOnConnections === "function") {
      return parseMutationResult(shell.addGatewayAndStayOnConnections(origin, label, connectNow));
    }
    if (typeof shell?.addGateway !== "function") {
      return { ok: false, error: "unavailable" };
    }
    return parseMutationResult(shell.addGateway(origin, label, connectNow));
  } catch {
    return { ok: false, error: "bridge_error" };
  }
}

export function selectAndroidGateway(
  id: string,
  options?: { stayOnConnections?: boolean },
): AndroidShellMutationResult {
  try {
    const shell = androidShell();
    if (
      options?.stayOnConnections &&
      typeof shell?.selectGatewayAndStayOnConnections === "function"
    ) {
      return parseMutationResult(shell.selectGatewayAndStayOnConnections(id));
    }
    if (typeof shell?.selectGateway !== "function") {
      return { ok: false, error: "unavailable" };
    }
    return parseMutationResult(shell.selectGateway(id));
  } catch {
    return { ok: false, error: "bridge_error" };
  }
}

export function reloadAndroidGateway(): boolean {
  try {
    const shell = androidShell();
    if (typeof shell?.reloadGateway === "function") {
      shell.reloadGateway();
      return true;
    }
  } catch {
    // Fall back to standard browser reload below.
  }
  if (typeof window !== "undefined") {
    window.location.reload();
    return true;
  }
  return false;
}

export function renameAndroidGateway(id: string, label: string): AndroidShellMutationResult {
  try {
    const shell = androidShell();
    if (typeof shell?.renameGateway !== "function") {
      return { ok: false, error: "unavailable" };
    }
    return parseMutationResult(shell.renameGateway(id, label));
  } catch {
    return { ok: false, error: "bridge_error" };
  }
}

export function removeAndroidGateway(id: string): AndroidShellMutationResult {
  try {
    const shell = androidShell();
    if (typeof shell?.removeGateway !== "function") {
      return { ok: false, error: "unavailable" };
    }
    return parseMutationResult(shell.removeGateway(id));
  } catch {
    return { ok: false, error: "bridge_error" };
  }
}

export function restoreAndroidDefaultGateway(connectNow = false): AndroidShellMutationResult {
  try {
    const shell = androidShell();
    if (typeof shell?.restoreDefaultGateway !== "function") {
      return { ok: false, error: "unavailable" };
    }
    return parseMutationResult(shell.restoreDefaultGateway(connectNow));
  } catch {
    return { ok: false, error: "bridge_error" };
  }
}

export function consumeAndroidPendingConnectionsLanding(): boolean {
  try {
    const shell = androidShell();
    if (typeof shell?.consumePendingConnectionsLanding !== "function") {
      return false;
    }
    return Boolean(shell.consumePendingConnectionsLanding());
  } catch {
    return false;
  }
}

export function notifyAndroidAppReady(): boolean {
  try {
    const shell = androidShell();
    if (typeof shell?.notifyAppReady !== "function") {
      return false;
    }
    shell.notifyAppReady();
    return true;
  } catch {
    return false;
  }
}

export function canAndroidSpeak(): boolean {
  const shell = androidShell();
  return typeof shell?.speakText === "function" && typeof shell?.stopSpeaking === "function";
}

export function speakAndroidText(utteranceId: string, text: string, lang: string): boolean {
  try {
    const shell = androidShell();
    if (typeof shell?.speakText !== "function") {
      return false;
    }
    return Boolean(shell.speakText(utteranceId, text, lang));
  } catch {
    return false;
  }
}

export function stopAndroidSpeaking(): boolean {
  try {
    const shell = androidShell();
    if (typeof shell?.stopSpeaking !== "function") {
      return false;
    }
    shell.stopSpeaking();
    return true;
  } catch {
    return false;
  }
}

export function parseAndroidSpeechState(rawDetail: unknown): AndroidSpeechStateDetail | null {
  let parsed: unknown = rawDetail;
  if (typeof rawDetail === "string") {
    try {
      parsed = JSON.parse(rawDetail) as unknown;
    } catch {
      return null;
    }
  }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    return null;
  }
  const body = parsed as Record<string, unknown>;
  const utteranceId = typeof body.utteranceId === "string" ? body.utteranceId.trim() : "";
  const state = body.state;
  if (
    !utteranceId ||
    (state !== "start" && state !== "done" && state !== "error" && state !== "stopped")
  ) {
    return null;
  }
  return { utteranceId, state };
}

export function subscribeAndroidSpeechState(
  listener: (detail: AndroidSpeechStateDetail) => void,
): () => void {
  if (typeof window === "undefined" || typeof window.addEventListener !== "function") {
    return () => {};
  }
  const handler = (event: Event) => {
    const customEvent = event as CustomEvent<unknown>;
    const detail = parseAndroidSpeechState(customEvent.detail);
    if (detail) {
      listener(detail);
    }
  };
  window.addEventListener(ANDROID_SPEECH_STATE_EVENT, handler);
  return () => {
    window.removeEventListener(ANDROID_SPEECH_STATE_EVENT, handler);
  };
}
