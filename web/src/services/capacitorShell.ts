import { ref } from "vue";

import type { ResolvedLanguage } from "@/i18n";
import {
  APP_UPDATE_STATE_EVENT,
  parseAppUpdateSnapshot,
  type AppUpdateSnapshot,
} from "@/services/appUpdateTypes";
import type { ThemePreference, LanguagePreference } from "@/services/preferencesApi";
import { isDesktopShell } from "@/services/remoteContext";

export interface AndroidClientPreferences {
  synced: boolean;
  theme: ThemePreference;
  language: LanguagePreference;
  autoReadAloud: boolean;
  deviceLabel: string;
}

export type AndroidEndpointAuthState = "unknown" | "authorized" | "unpaired" | "revoked";

export interface AndroidShellEndpointItem {
  id: string;
  mode: "lan" | "gate";
  origin: string;
  serverDeviceId: string;
  lastUsedAt: number;
  authState: AndroidEndpointAuthState;
}

export interface AndroidShellDeviceItem {
  id: string;
  serverDeviceId: string;
  label: string;
  labelCustomized: boolean;
  lastUsedAt: number;
  endpoints: AndroidShellEndpointItem[];
}

export interface AndroidShellInfo {
  apiVersion: number;
  platform: "android";
  appVersion: string;
  deviceLabel: string;
  defaultBootstrapOrigin?: string;
  activeDeviceId: string | null;
  activeEndpointId: string | null;
  devices: AndroidShellDeviceItem[];
  deviceCount: number;
  canScanQr: boolean;
  clientPreferences?: AndroidClientPreferences;
}

export const ANDROID_DEVICE_ACTION_RESULT_EVENT = "conflua-device-action-result";
export const ANDROID_CLIENT_PREFERENCES_CHANGED_EVENT = "conflua-client-preferences-changed";
export const ANDROID_SPEECH_STATE_EVENT = "conflua-tts-state";

export interface AndroidClientPreferencesChangedDetail {
  theme: ThemePreference;
  language: LanguagePreference;
  locale: ResolvedLanguage;
  autoReadAloud: boolean;
  deviceLabel: string;
}

export type AndroidSpeechState = "start" | "done" | "error" | "stopped";

export interface AndroidSpeechStateDetail {
  utteranceId: string;
  state: AndroidSpeechState;
}

export interface AndroidDeviceActionResult {
  ok: boolean;
  pending?: boolean;
  sameOrigin?: boolean;
  reachable?: boolean;
  requestId?: string;
  error?: string;
  message?: string;
  device?: AndroidShellDeviceItem | null;
  endpoint?: AndroidShellEndpointItem | null;
  shellInfo?: AndroidShellInfo | null;
}

export interface AndroidDeviceActionResultDetail {
  requestId?: string;
  action: "add" | "connect";
  ok: boolean;
  reachable?: boolean;
  sameOrigin?: boolean;
  error?: string;
  message?: string;
  device?: AndroidShellDeviceItem | null;
  endpoint?: AndroidShellEndpointItem | null;
  shellInfo?: AndroidShellInfo | null;
}

export interface AndroidDeviceIdentity {
  deviceId: string;
  keyAlgorithm: string;
  publicKey: string;
}

export interface AndroidDevicePairingProof {
  deviceId: string;
  keyAlgorithm: string;
  publicKey: string;
  issuedAt: string;
  signature: string;
}

export interface AndroidDeviceAuthSignature {
  deviceId: string;
  signature: string;
}

interface AndroidShellBridge {
  getShellInfo?: () => string | AndroidShellInfo | null | undefined;
  addDeviceAddress?: (
    rawAddress: string,
    label: string,
    connectNow: boolean,
  ) => string | AndroidDeviceActionResult;
  connectDevice?: (deviceId: string) => string | AndroidDeviceActionResult;
  connectDeviceEndpoint?: (
    deviceId: string,
    endpointId: string,
  ) => string | AndroidDeviceActionResult;
  renameDevice?: (deviceId: string, label: string) => string | AndroidDeviceActionResult;
  removeDevice?: (deviceId: string) => string | AndroidDeviceActionResult;
  removeDeviceEndpoint?: (
    deviceId: string,
    endpointId: string,
  ) => string | AndroidDeviceActionResult;
  syncDeviceEndpointState?: (
    mode: string,
    origin: string,
    serverDeviceId: string,
    label: string,
    authState: string,
  ) => string | AndroidDeviceActionResult;
  reloadActiveDevice?: () => void;
  openConnections?: () => void;
  openConnectionsWithNotice?: (deviceId: string, errorCode: string, message: string) => void;
  openClientSettings?: () => void;
  syncAppearance?: (theme: ThemePreference, locale: ResolvedLanguage) => void;
  syncClientPreferences?: (
    theme: ThemePreference,
    language: LanguagePreference,
    locale: ResolvedLanguage,
    autoReadAloud: boolean,
    deviceLabel: string,
  ) => void;
  notifyAppReady?: () => void;
  speakText?: (utteranceId: string, text: string, lang: string) => boolean;
  stopSpeaking?: () => void;
  getAppUpdateState?: () => string | AppUpdateSnapshot | null | undefined;
  checkForAppUpdate?: (manual: boolean) => string | AppUpdateSnapshot | null | undefined;
  downloadAppUpdate?: () => string | AppUpdateSnapshot | null | undefined;
  cancelAppUpdateDownload?: () => string | AppUpdateSnapshot | null | undefined;
  installAppUpdate?: () => string | AppUpdateSnapshot | null | undefined;
  getDeviceIdentity?: () => string | AndroidDeviceIdentity | null | undefined;
  signDevicePairingProof?: (
    targetServerDeviceId: string,
    accessMode: "lan" | "gate",
    issuedAt: string,
  ) => string | AndroidDevicePairingProof | null | undefined;
  signDeviceAuthChallenge?: (
    challengeId: string,
    nonce: string,
    targetServerDeviceId: string,
    accessMode: "lan" | "gate",
  ) => string | AndroidDeviceAuthSignature | null | undefined;
}

declare global {
  interface Window {
    __confluaAndroidShell?: AndroidShellBridge;
  }
}

const androidShellRevision = ref(0);

function bumpAndroidShellRevision(): void {
  androidShellRevision.value += 1;
}

function androidShell(): AndroidShellBridge | undefined {
  if (typeof window === "undefined" || isDesktopShell()) {
    return undefined;
  }
  return window.__confluaAndroidShell;
}

function parseEndpointAuthState(value: unknown): AndroidEndpointAuthState {
  if (value === "authorized" || value === "unpaired" || value === "revoked") {
    return value;
  }
  return "unknown";
}

function parseDeviceEndpointItem(value: unknown): AndroidShellEndpointItem | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return null;
  }
  const raw = value as Record<string, unknown>;
  const id = typeof raw.id === "string" ? raw.id.trim() : "";
  const mode = raw.mode === "lan" || raw.mode === "gate" ? raw.mode : null;
  const origin = typeof raw.origin === "string" ? raw.origin.trim() : "";
  if (!id || !mode || !origin) {
    return null;
  }
  const serverDeviceId = typeof raw.serverDeviceId === "string" ? raw.serverDeviceId.trim() : "";
  const lastUsedAt =
    typeof raw.lastUsedAt === "number" && Number.isFinite(raw.lastUsedAt) ? raw.lastUsedAt : 0;
  return {
    id,
    mode,
    origin,
    serverDeviceId,
    lastUsedAt,
    authState: parseEndpointAuthState(raw.authState),
  };
}

function parseDeviceItem(value: unknown): AndroidShellDeviceItem | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return null;
  }
  const raw = value as Record<string, unknown>;
  const id = typeof raw.id === "string" ? raw.id.trim() : "";
  if (!id) {
    return null;
  }
  const serverDeviceId = typeof raw.serverDeviceId === "string" ? raw.serverDeviceId.trim() : "";
  const endpoints = Array.isArray(raw.endpoints)
    ? raw.endpoints
        .map(parseDeviceEndpointItem)
        .filter((item): item is AndroidShellEndpointItem => item !== null)
    : [];
  const label = typeof raw.label === "string" ? raw.label.trim() : "";
  const fallbackLabel = serverDeviceId || endpoints[0]?.origin || id;
  const lastUsedAt =
    typeof raw.lastUsedAt === "number" && Number.isFinite(raw.lastUsedAt) ? raw.lastUsedAt : 0;
  return {
    id,
    serverDeviceId,
    label: label || fallbackLabel,
    labelCustomized: raw.labelCustomized === true,
    lastUsedAt,
    endpoints,
  };
}

function parseClientPreferences(raw: unknown): AndroidClientPreferences | undefined {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
    return undefined;
  }
  const body = raw as Record<string, unknown>;
  const theme: ThemePreference =
    body.theme === "light" || body.theme === "dark" || body.theme === "system"
      ? body.theme
      : "system";
  const language: LanguagePreference =
    body.language === "system" || body.language === "zh-CN" || body.language === "en"
      ? body.language
      : "system";
  const autoReadAloud = body.autoReadAloud === true;
  const deviceLabel =
    typeof body.deviceLabel === "string"
      ? Array.from(body.deviceLabel.trim()).slice(0, 64).join("")
      : "";
  const synced = body.synced === true;
  return {
    synced,
    theme,
    language,
    autoReadAloud,
    deviceLabel,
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
  const apiVersion = typeof body.apiVersion === "number" ? body.apiVersion : 6;
  const appVersion = typeof body.appVersion === "string" ? body.appVersion.trim() : "";
  const deviceLabel = typeof body.deviceLabel === "string" ? body.deviceLabel.trim() : "";
  const rawDefaultBootstrapOrigin =
    typeof body.defaultBootstrapOrigin === "string" ? body.defaultBootstrapOrigin.trim() : "";
  const defaultBootstrapOrigin = rawDefaultBootstrapOrigin || undefined;
  const activeDeviceId =
    typeof body.activeDeviceId === "string" && body.activeDeviceId.trim()
      ? body.activeDeviceId.trim()
      : null;
  const activeEndpointId =
    typeof body.activeEndpointId === "string" && body.activeEndpointId.trim()
      ? body.activeEndpointId.trim()
      : null;
  const devices = Array.isArray(body.devices)
    ? body.devices
        .map(parseDeviceItem)
        .filter((item): item is AndroidShellDeviceItem => item !== null)
    : [];
  const deviceCount =
    typeof body.deviceCount === "number" && Number.isFinite(body.deviceCount)
      ? Math.max(0, Math.floor(body.deviceCount))
      : devices.length;
  const canScanQr = Boolean(body.canScanQr);
  const clientPreferences = parseClientPreferences(body.clientPreferences);
  return {
    apiVersion,
    platform: "android",
    appVersion,
    deviceLabel,
    ...(defaultBootstrapOrigin ? { defaultBootstrapOrigin } : {}),
    activeDeviceId,
    activeEndpointId,
    devices,
    deviceCount,
    canScanQr,
    ...(clientPreferences ? { clientPreferences } : {}),
  };
}

function parseDeviceActionResult(rawResult: unknown): AndroidDeviceActionResult {
  const parsed: unknown =
    typeof rawResult === "string" ? (JSON.parse(rawResult) as unknown) : rawResult;
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    return { ok: false, error: "invalid_response" };
  }
  const body = parsed as Record<string, unknown>;
  const ok = Boolean(body.ok);
  const pending = typeof body.pending === "boolean" ? body.pending : undefined;
  const sameOrigin = typeof body.sameOrigin === "boolean" ? body.sameOrigin : undefined;
  const reachable = typeof body.reachable === "boolean" ? body.reachable : undefined;
  const requestId =
    typeof body.requestId === "string" && body.requestId.trim() ? body.requestId.trim() : undefined;
  const error = typeof body.error === "string" && body.error.trim() ? body.error.trim() : undefined;
  const message =
    typeof body.message === "string" && body.message.trim() ? body.message.trim() : undefined;
  const device = body.device !== undefined ? parseDeviceItem(body.device) : undefined;
  const endpoint = body.endpoint !== undefined ? parseDeviceEndpointItem(body.endpoint) : undefined;
  const shellInfo = body.shellInfo !== undefined ? parseShellInfoValue(body.shellInfo) : undefined;
  return {
    ok,
    ...(pending !== undefined ? { pending } : {}),
    ...(sameOrigin !== undefined ? { sameOrigin } : {}),
    ...(reachable !== undefined ? { reachable } : {}),
    ...(requestId ? { requestId } : {}),
    ...(error ? { error } : {}),
    ...(message ? { message } : {}),
    ...(device !== undefined ? { device } : {}),
    ...(endpoint !== undefined ? { endpoint } : {}),
    ...(shellInfo !== undefined ? { shellInfo } : {}),
  };
}

export function parseAndroidDeviceActionResult(
  rawDetail: unknown,
): AndroidDeviceActionResultDetail | null {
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
  const action = body.action === "add" || body.action === "connect" ? body.action : "connect";
  const ok = Boolean(body.ok);
  const requestId =
    typeof body.requestId === "string" && body.requestId.trim() ? body.requestId.trim() : undefined;
  const reachable = typeof body.reachable === "boolean" ? body.reachable : undefined;
  const sameOrigin = typeof body.sameOrigin === "boolean" ? body.sameOrigin : undefined;
  const error = typeof body.error === "string" && body.error.trim() ? body.error.trim() : undefined;
  const message =
    typeof body.message === "string" && body.message.trim() ? body.message.trim() : undefined;
  const device = body.device !== undefined ? parseDeviceItem(body.device) : undefined;
  const endpoint = body.endpoint !== undefined ? parseDeviceEndpointItem(body.endpoint) : undefined;
  const shellInfo = body.shellInfo !== undefined ? parseShellInfoValue(body.shellInfo) : undefined;
  return {
    ...(requestId ? { requestId } : {}),
    action,
    ok,
    ...(reachable !== undefined ? { reachable } : {}),
    ...(sameOrigin !== undefined ? { sameOrigin } : {}),
    ...(error ? { error } : {}),
    ...(message ? { message } : {}),
    ...(device !== undefined ? { device } : {}),
    ...(endpoint !== undefined ? { endpoint } : {}),
    ...(shellInfo !== undefined ? { shellInfo } : {}),
  };
}

export function onAndroidDeviceActionResult(
  listener: (detail: AndroidDeviceActionResultDetail) => void,
): () => void {
  if (typeof window === "undefined" || typeof window.addEventListener !== "function") {
    return () => {};
  }
  const handler = (event: Event) => {
    const customEvent = event as CustomEvent<unknown>;
    const detail = parseAndroidDeviceActionResult(customEvent.detail);
    if (detail) {
      bumpAndroidShellRevision();
      listener(detail);
    }
  };
  window.addEventListener(ANDROID_DEVICE_ACTION_RESULT_EVENT, handler);
  return () => {
    window.removeEventListener(ANDROID_DEVICE_ACTION_RESULT_EVENT, handler);
  };
}

function detectDefaultLocaleFallback(): ResolvedLanguage {
  try {
    const primary =
      Array.isArray(window?.navigator?.languages) && window.navigator.languages.length > 0
        ? window.navigator.languages[0]
        : window?.navigator?.language;
    if (typeof primary === "string" && /^zh\b/i.test(primary.trim())) {
      return "zh-CN";
    }
  } catch {
    // Ignore restricted navigator access.
  }
  return "en";
}

export function parseAndroidClientPreferencesChanged(
  rawDetail: unknown,
): AndroidClientPreferencesChangedDetail | null {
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
  const theme: ThemePreference =
    body.theme === "light" || body.theme === "dark" || body.theme === "system"
      ? body.theme
      : "system";
  const language: LanguagePreference =
    body.language === "system" || body.language === "zh-CN" || body.language === "en"
      ? body.language
      : "system";
  const locale: ResolvedLanguage =
    body.locale === "zh-CN" || body.locale === "en"
      ? body.locale
      : language === "zh-CN" || language === "en"
        ? language
        : detectDefaultLocaleFallback();
  const autoReadAloud = body.autoReadAloud === true;
  const deviceLabel =
    typeof body.deviceLabel === "string"
      ? Array.from(body.deviceLabel.trim()).slice(0, 64).join("")
      : "";
  return {
    theme,
    language,
    locale,
    autoReadAloud,
    deviceLabel,
  };
}

export function onAndroidClientPreferencesChanged(
  listener: (detail: AndroidClientPreferencesChangedDetail) => void,
): () => void {
  if (typeof window === "undefined" || typeof window.addEventListener !== "function") {
    return () => {};
  }
  const handler = (event: Event) => {
    const customEvent = event as CustomEvent<unknown>;
    const detail = parseAndroidClientPreferencesChanged(customEvent.detail);
    if (detail) {
      bumpAndroidShellRevision();
      listener(detail);
    }
  };
  window.addEventListener(ANDROID_CLIENT_PREFERENCES_CHANGED_EVENT, handler);
  return () => {
    window.removeEventListener(ANDROID_CLIENT_PREFERENCES_CHANGED_EVENT, handler);
  };
}

export function canOpenAndroidLocalHub(): boolean {
  const shell = androidShell();
  return (
    typeof shell?.openConnections === "function" && typeof shell?.openClientSettings === "function"
  );
}

export function openAndroidConnections(): boolean {
  try {
    const shell = androidShell();
    if (typeof shell?.openConnections !== "function") {
      return false;
    }
    shell.openConnections();
    return true;
  } catch {
    return false;
  }
}

export function openAndroidConnectionsWithNotice(
  deviceId: string,
  errorCode: string,
  message: string,
): boolean {
  try {
    const shell = androidShell();
    if (typeof shell?.openConnectionsWithNotice === "function") {
      shell.openConnectionsWithNotice(deviceId, errorCode, message);
      return true;
    }
    return openAndroidConnections();
  } catch {
    return false;
  }
}

export function openAndroidClientSettings(): boolean {
  try {
    const shell = androidShell();
    if (typeof shell?.openClientSettings !== "function") {
      return false;
    }
    shell.openClientSettings();
    return true;
  } catch {
    return false;
  }
}

export function getAndroidShellInfo(): AndroidShellInfo | null {
  void androidShellRevision.value;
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

export function canManageAndroidDevices(): boolean {
  const shell = androidShell();
  return (
    typeof shell?.getShellInfo === "function" &&
    typeof shell?.addDeviceAddress === "function" &&
    typeof shell?.connectDevice === "function" &&
    typeof shell?.connectDeviceEndpoint === "function" &&
    typeof shell?.renameDevice === "function" &&
    typeof shell?.removeDevice === "function" &&
    typeof shell?.removeDeviceEndpoint === "function"
  );
}

export function canSyncAndroidDeviceEndpointState(): boolean {
  const shell = androidShell();
  return typeof shell?.syncDeviceEndpointState === "function";
}

export function addAndroidDeviceAddress(
  rawAddress: string,
  label = "",
  connectNow = true,
): AndroidDeviceActionResult {
  try {
    const shell = androidShell();
    if (typeof shell?.addDeviceAddress !== "function") {
      return { ok: false, error: "unavailable" };
    }
    const result = parseDeviceActionResult(shell.addDeviceAddress(rawAddress, label, connectNow));
    if (result.ok || result.shellInfo !== undefined) {
      bumpAndroidShellRevision();
    }
    return result;
  } catch {
    return { ok: false, error: "bridge_error" };
  }
}

export function connectAndroidDevice(deviceId: string): AndroidDeviceActionResult {
  try {
    const shell = androidShell();
    if (typeof shell?.connectDevice !== "function") {
      return { ok: false, error: "unavailable" };
    }
    const result = parseDeviceActionResult(shell.connectDevice(deviceId));
    if (result.ok || result.shellInfo !== undefined) {
      bumpAndroidShellRevision();
    }
    return result;
  } catch {
    return { ok: false, error: "bridge_error" };
  }
}

export function connectAndroidDeviceEndpoint(
  deviceId: string,
  endpointId: string,
): AndroidDeviceActionResult {
  try {
    const shell = androidShell();
    if (typeof shell?.connectDeviceEndpoint !== "function") {
      return { ok: false, error: "unavailable" };
    }
    const result = parseDeviceActionResult(shell.connectDeviceEndpoint(deviceId, endpointId));
    if (result.ok || result.shellInfo !== undefined) {
      bumpAndroidShellRevision();
    }
    return result;
  } catch {
    return { ok: false, error: "bridge_error" };
  }
}

export function renameAndroidDevice(deviceId: string, label: string): AndroidDeviceActionResult {
  try {
    const shell = androidShell();
    if (typeof shell?.renameDevice !== "function") {
      return { ok: false, error: "unavailable" };
    }
    const result = parseDeviceActionResult(shell.renameDevice(deviceId, label));
    if (result.ok || result.shellInfo !== undefined) {
      bumpAndroidShellRevision();
    }
    return result;
  } catch {
    return { ok: false, error: "bridge_error" };
  }
}

export function removeAndroidDevice(deviceId: string): AndroidDeviceActionResult {
  try {
    const shell = androidShell();
    if (typeof shell?.removeDevice !== "function") {
      return { ok: false, error: "unavailable" };
    }
    const result = parseDeviceActionResult(shell.removeDevice(deviceId));
    if (result.ok || result.shellInfo !== undefined) {
      bumpAndroidShellRevision();
    }
    return result;
  } catch {
    return { ok: false, error: "bridge_error" };
  }
}

export function removeAndroidDeviceEndpoint(
  deviceId: string,
  endpointId: string,
): AndroidDeviceActionResult {
  try {
    const shell = androidShell();
    if (typeof shell?.removeDeviceEndpoint !== "function") {
      return { ok: false, error: "unavailable" };
    }
    const result = parseDeviceActionResult(shell.removeDeviceEndpoint(deviceId, endpointId));
    if (result.ok || result.shellInfo !== undefined) {
      bumpAndroidShellRevision();
    }
    return result;
  } catch {
    return { ok: false, error: "bridge_error" };
  }
}

export function syncAndroidDeviceEndpointState(
  mode: "lan" | "gate",
  origin: string,
  serverDeviceId: string,
  label = "",
  authState: AndroidEndpointAuthState = "unknown",
): AndroidDeviceActionResult {
  try {
    const shell = androidShell();
    if (typeof shell?.syncDeviceEndpointState !== "function") {
      return { ok: false, error: "unavailable" };
    }
    const result = parseDeviceActionResult(
      shell.syncDeviceEndpointState(mode, origin, serverDeviceId, label, authState),
    );
    if (result.ok || result.shellInfo !== undefined) {
      bumpAndroidShellRevision();
    }
    return result;
  } catch {
    return { ok: false, error: "bridge_error" };
  }
}

export function reloadAndroidActiveDevice(): boolean {
  try {
    const shell = androidShell();
    if (typeof shell?.reloadActiveDevice === "function") {
      shell.reloadActiveDevice();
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

export function getAndroidClientPreferences(): AndroidClientPreferences | null {
  return getAndroidShellInfo()?.clientPreferences ?? null;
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

export function syncAndroidClientPreferences(payload: {
  theme: ThemePreference;
  language: LanguagePreference;
  locale: ResolvedLanguage;
  autoReadAloud: boolean;
  deviceLabel: string;
}): boolean {
  try {
    const shell = androidShell();
    if (typeof shell?.syncClientPreferences === "function") {
      shell.syncClientPreferences(
        payload.theme,
        payload.language,
        payload.locale,
        payload.autoReadAloud,
        payload.deviceLabel,
      );
      return true;
    }
    return syncAndroidAppearance(payload.theme, payload.locale);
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

export function canAndroidAppUpdate(): boolean {
  const shell = androidShell();
  return (
    typeof shell?.getAppUpdateState === "function" &&
    typeof shell?.checkForAppUpdate === "function" &&
    typeof shell?.downloadAppUpdate === "function"
  );
}

export function getAndroidAppUpdateState(): AppUpdateSnapshot | null {
  try {
    const shell = androidShell();
    if (typeof shell?.getAppUpdateState !== "function") {
      return null;
    }
    return parseAppUpdateSnapshot(shell.getAppUpdateState());
  } catch {
    return null;
  }
}

export function checkAndroidAppUpdate(manual = true): AppUpdateSnapshot | null {
  try {
    const shell = androidShell();
    if (typeof shell?.checkForAppUpdate !== "function") {
      return null;
    }
    return parseAppUpdateSnapshot(shell.checkForAppUpdate(manual));
  } catch {
    return null;
  }
}

export function downloadAndroidAppUpdate(): AppUpdateSnapshot | null {
  try {
    const shell = androidShell();
    if (typeof shell?.downloadAppUpdate !== "function") {
      return null;
    }
    return parseAppUpdateSnapshot(shell.downloadAppUpdate());
  } catch {
    return null;
  }
}

export function cancelAndroidAppUpdateDownload(): AppUpdateSnapshot | null {
  try {
    const shell = androidShell();
    if (typeof shell?.cancelAppUpdateDownload !== "function") {
      return null;
    }
    return parseAppUpdateSnapshot(shell.cancelAppUpdateDownload());
  } catch {
    return null;
  }
}

export function installAndroidAppUpdate(): AppUpdateSnapshot | null {
  try {
    const shell = androidShell();
    if (typeof shell?.installAppUpdate !== "function") {
      return null;
    }
    return parseAppUpdateSnapshot(shell.installAppUpdate());
  } catch {
    return null;
  }
}

export function subscribeAndroidAppUpdateState(
  listener: (snapshot: AppUpdateSnapshot) => void,
): () => void {
  if (typeof window === "undefined" || typeof window.addEventListener !== "function") {
    return () => {};
  }
  const handler = (event: Event) => {
    const customEvent = event as CustomEvent<unknown>;
    const parsed = parseAppUpdateSnapshot(customEvent.detail);
    if (parsed && parsed.platform === "android") {
      listener(parsed);
    }
  };
  window.addEventListener(APP_UPDATE_STATE_EVENT, handler);
  return () => {
    window.removeEventListener(APP_UPDATE_STATE_EVENT, handler);
  };
}

function parseBridgeJsonRecord(rawResult: unknown): Record<string, unknown> | null {
  if (rawResult === null || rawResult === undefined) {
    return null;
  }
  let parsed: unknown = rawResult;
  if (typeof rawResult === "string") {
    if (!rawResult.trim()) {
      return null;
    }
    parsed = JSON.parse(rawResult) as unknown;
  }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    return null;
  }
  return parsed as Record<string, unknown>;
}

function nonEmptyTrimmedString(value: unknown): string | null {
  if (typeof value !== "string") {
    return null;
  }
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : null;
}

export function getAndroidDeviceIdentity(): AndroidDeviceIdentity | null {
  try {
    const shell = androidShell();
    if (typeof shell?.getDeviceIdentity !== "function") {
      return null;
    }
    const body = parseBridgeJsonRecord(shell.getDeviceIdentity());
    if (!body) {
      return null;
    }
    const deviceId = nonEmptyTrimmedString(body.deviceId);
    const keyAlgorithm = nonEmptyTrimmedString(body.keyAlgorithm);
    const publicKey = nonEmptyTrimmedString(body.publicKey);
    if (!deviceId || !keyAlgorithm || !publicKey) {
      return null;
    }
    return { deviceId, keyAlgorithm, publicKey };
  } catch {
    return null;
  }
}

export function signAndroidDevicePairingProof(
  targetServerDeviceId: string,
  accessMode: "lan" | "gate",
  issuedAt: string,
): AndroidDevicePairingProof | null {
  try {
    const shell = androidShell();
    if (typeof shell?.signDevicePairingProof !== "function") {
      return null;
    }
    const body = parseBridgeJsonRecord(
      shell.signDevicePairingProof(targetServerDeviceId, accessMode, issuedAt),
    );
    if (!body) {
      return null;
    }
    const deviceId = nonEmptyTrimmedString(body.deviceId);
    const keyAlgorithm = nonEmptyTrimmedString(body.keyAlgorithm);
    const publicKey = nonEmptyTrimmedString(body.publicKey);
    const proofIssuedAt = nonEmptyTrimmedString(body.issuedAt);
    const signature = nonEmptyTrimmedString(body.signature);
    if (!deviceId || !keyAlgorithm || !publicKey || !proofIssuedAt || !signature) {
      return null;
    }
    return { deviceId, keyAlgorithm, publicKey, issuedAt: proofIssuedAt, signature };
  } catch {
    return null;
  }
}

export function signAndroidDeviceAuthChallenge(
  challengeId: string,
  nonce: string,
  targetServerDeviceId: string,
  accessMode: "lan" | "gate",
): AndroidDeviceAuthSignature | null {
  try {
    const shell = androidShell();
    if (typeof shell?.signDeviceAuthChallenge !== "function") {
      return null;
    }
    const body = parseBridgeJsonRecord(
      shell.signDeviceAuthChallenge(challengeId, nonce, targetServerDeviceId, accessMode),
    );
    if (!body) {
      return null;
    }
    const deviceId = nonEmptyTrimmedString(body.deviceId);
    const signature = nonEmptyTrimmedString(body.signature);
    if (!deviceId || !signature) {
      return null;
    }
    return { deviceId, signature };
  } catch {
    return null;
  }
}
