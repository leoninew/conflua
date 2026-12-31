import type { ResolvedLanguage } from "@/i18n";
import {
  androidShellRevision,
  bumpAndroidShellRevision,
  callAndroidBridge,
  getAndroidShell,
  parseBridgeJsonRecord,
  parseBridgeJsonStrict,
  subscribeAndroidWindowEvent,
} from "@/services/capacitorBridgeCore";
import type { LanguagePreference, ThemePreference } from "@/services/preferencesApi";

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

export const ANDROID_CLIENT_PREFERENCES_CHANGED_EVENT = "conflua-client-preferences-changed";
export const ANDROID_DEVICE_PROJECT_SWITCH_RESULT_EVENT = "conflua-device-project-switch-result";
export const ANDROID_DEVICE_STATUSES_CHANGED_EVENT = "conflua-device-statuses-changed";

export type AndroidDeviceLiveStatus = "online" | "offline" | "checking" | "unknown";

export interface AndroidDeviceProjectSummary {
  id: string;
  name: string;
  workspacePath: string;
  repositoryKey: string;
}

export interface AndroidDeviceProjectsEntry {
  deviceId: string;
  serverDeviceId: string;
  label: string;
  isActive: boolean;
  liveStatus?: AndroidDeviceLiveStatus;
  projects: AndroidDeviceProjectSummary[];
}

export interface AndroidDeviceStatusesChangedDetail {
  statuses: Record<string, AndroidDeviceLiveStatus>;
}

export interface AndroidDeviceProjectsIndex {
  ok: boolean;
  devices: AndroidDeviceProjectsEntry[];
}

export interface AndroidDeviceProjectConnectResult {
  ok: boolean;
  pending?: boolean;
  requestId?: string;
  error?: string;
  message?: string;
}

export interface AndroidDeviceProjectSwitchResultDetail {
  requestId?: string;
  ok: boolean;
  deviceId: string;
  error?: string;
  message?: string;
}

export interface AndroidClientPreferencesChangedDetail {
  theme: ThemePreference;
  language: LanguagePreference;
  locale: ResolvedLanguage;
  autoReadAloud: boolean;
  deviceLabel: string;
}

export interface AndroidDeviceActionResult {
  ok: boolean;
  error?: string;
  message?: string;
  device?: AndroidShellDeviceItem | null;
  endpoint?: AndroidShellEndpointItem | null;
  shellInfo?: AndroidShellInfo | null;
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
  const body = parseBridgeJsonRecord(rawResult);
  if (!body || body.platform !== "android") {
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
  const parsed = parseBridgeJsonStrict(rawResult);
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    return { ok: false, error: "invalid_response" };
  }
  const body = parsed as Record<string, unknown>;
  const ok = Boolean(body.ok);
  const error = typeof body.error === "string" && body.error.trim() ? body.error.trim() : undefined;
  const message =
    typeof body.message === "string" && body.message.trim() ? body.message.trim() : undefined;
  const device = body.device !== undefined ? parseDeviceItem(body.device) : undefined;
  const endpoint = body.endpoint !== undefined ? parseDeviceEndpointItem(body.endpoint) : undefined;
  const shellInfo = body.shellInfo !== undefined ? parseShellInfoValue(body.shellInfo) : undefined;
  return {
    ok,
    ...(error ? { error } : {}),
    ...(message ? { message } : {}),
    ...(device !== undefined ? { device } : {}),
    ...(endpoint !== undefined ? { endpoint } : {}),
    ...(shellInfo !== undefined ? { shellInfo } : {}),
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
  const body = parseBridgeJsonRecord(rawDetail);
  if (!body) {
    return null;
  }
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
  return subscribeAndroidWindowEvent(
    ANDROID_CLIENT_PREFERENCES_CHANGED_EVENT,
    parseAndroidClientPreferencesChanged,
    (detail) => {
      bumpAndroidShellRevision();
      listener(detail);
    },
  );
}

export function canOpenAndroidLocalHub(): boolean {
  const shell = getAndroidShell();
  return (
    typeof shell?.openConnections === "function" && typeof shell?.openClientSettings === "function"
  );
}

export function openAndroidConnections(): boolean {
  return callAndroidBridge((shell) => {
    if (typeof shell.openConnections !== "function") {
      return false;
    }
    shell.openConnections();
    return true;
  }, false);
}

export function openAndroidConnectionsWithNotice(
  deviceId: string,
  errorCode: string,
  message: string,
): boolean {
  return callAndroidBridge((shell) => {
    if (typeof shell.openConnectionsWithNotice === "function") {
      shell.openConnectionsWithNotice(deviceId, errorCode, message);
      return true;
    }
    return openAndroidConnections();
  }, false);
}

export function openAndroidClientSettings(): boolean {
  return callAndroidBridge((shell) => {
    if (typeof shell.openClientSettings !== "function") {
      return false;
    }
    shell.openClientSettings();
    return true;
  }, false);
}

export function getAndroidShellInfo(): AndroidShellInfo | null {
  void androidShellRevision.value;
  return callAndroidBridge((shell) => {
    if (typeof shell.getShellInfo !== "function") {
      return null;
    }
    return parseShellInfoValue(shell.getShellInfo());
  }, null);
}

export function isAndroidShell(): boolean {
  const shell = getAndroidShell();
  return typeof shell?.getShellInfo === "function";
}

export function canSyncAndroidDeviceEndpointState(): boolean {
  const shell = getAndroidShell();
  return typeof shell?.syncDeviceEndpointState === "function";
}

export function syncAndroidDeviceEndpointState(
  mode: "lan" | "gate",
  origin: string,
  serverDeviceId: string,
  label = "",
  authState: AndroidEndpointAuthState = "unknown",
): AndroidDeviceActionResult {
  try {
    const shell = getAndroidShell();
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

export function getAndroidClientPreferences(): AndroidClientPreferences | null {
  return getAndroidShellInfo()?.clientPreferences ?? null;
}

export function syncAndroidClientPreferences(payload: {
  theme: ThemePreference;
  language: LanguagePreference;
  locale: ResolvedLanguage;
  autoReadAloud: boolean;
  deviceLabel: string;
}): boolean {
  return callAndroidBridge((shell) => {
    if (typeof shell.syncClientPreferences !== "function") {
      return false;
    }
    shell.syncClientPreferences(
      payload.theme,
      payload.language,
      payload.locale,
      payload.autoReadAloud,
      payload.deviceLabel,
    );
    return true;
  }, false);
}

export function notifyAndroidAppReady(): boolean {
  return callAndroidBridge((shell) => {
    if (typeof shell.notifyAppReady !== "function") {
      return false;
    }
    shell.notifyAppReady();
    return true;
  }, false);
}

function parseDeviceProjectSummary(value: unknown): AndroidDeviceProjectSummary | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return null;
  }
  const raw = value as Record<string, unknown>;
  const id = typeof raw.id === "string" ? raw.id.trim() : "";
  const repositoryKey = typeof raw.repositoryKey === "string" ? raw.repositoryKey.trim() : "";
  if (!id || !repositoryKey) {
    return null;
  }
  const name = typeof raw.name === "string" ? raw.name.trim() : "";
  const workspacePath = typeof raw.workspacePath === "string" ? raw.workspacePath.trim() : "";
  return {
    id,
    name: name || id,
    workspacePath,
    repositoryKey,
  };
}

function parseAndroidDeviceLiveStatus(value: unknown): AndroidDeviceLiveStatus | undefined {
  if (value === "online" || value === "offline" || value === "checking" || value === "unknown") {
    return value;
  }
  return undefined;
}

function parseDeviceProjectsEntry(value: unknown): AndroidDeviceProjectsEntry | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return null;
  }
  const raw = value as Record<string, unknown>;
  const deviceId = typeof raw.deviceId === "string" ? raw.deviceId.trim() : "";
  if (!deviceId) {
    return null;
  }
  const serverDeviceId = typeof raw.serverDeviceId === "string" ? raw.serverDeviceId.trim() : "";
  const label = typeof raw.label === "string" ? raw.label.trim() : "";
  const liveStatus = parseAndroidDeviceLiveStatus(raw.liveStatus);
  const projects = Array.isArray(raw.projects)
    ? raw.projects
        .map(parseDeviceProjectSummary)
        .filter((item): item is AndroidDeviceProjectSummary => item !== null)
    : [];
  return {
    deviceId,
    serverDeviceId,
    label: label || serverDeviceId || deviceId,
    isActive: raw.isActive === true,
    ...(liveStatus ? { liveStatus } : {}),
    projects,
  };
}

export function canUseAndroidDeviceProjects(): boolean {
  const shell = getAndroidShell();
  return (
    typeof shell?.syncDeviceProjects === "function" &&
    typeof shell?.getDeviceProjectsIndex === "function" &&
    typeof shell?.connectDeviceProject === "function"
  );
}

export function syncAndroidDeviceProjects(
  deviceIdOrServerDeviceId: string,
  projects: readonly AndroidDeviceProjectSummary[],
): { ok: boolean; error?: string } {
  try {
    const shell = getAndroidShell();
    if (typeof shell?.syncDeviceProjects !== "function") {
      return { ok: false, error: "unavailable" };
    }
    const sanitized = projects
      .map((item) => ({
        id: item.id.trim(),
        name: item.name.trim(),
        workspacePath: item.workspacePath.trim(),
        repositoryKey: item.repositoryKey.trim(),
      }))
      .filter((item) => item.id.length > 0 && item.repositoryKey.length > 0);
    const body = parseBridgeJsonRecord(
      shell.syncDeviceProjects(deviceIdOrServerDeviceId.trim(), JSON.stringify(sanitized)),
    );
    if (!body) {
      return { ok: false, error: "invalid_response" };
    }
    const ok = body.ok === true;
    const error =
      typeof body.error === "string" && body.error.trim() ? body.error.trim() : undefined;
    if (ok) {
      bumpAndroidShellRevision();
    }
    return {
      ok,
      ...(error ? { error } : {}),
    };
  } catch {
    return { ok: false, error: "bridge_error" };
  }
}

export function getAndroidDeviceProjectsIndex(): AndroidDeviceProjectsIndex | null {
  void androidShellRevision.value;
  return callAndroidBridge((shell) => {
    if (typeof shell.getDeviceProjectsIndex !== "function") {
      return null;
    }
    const body = parseBridgeJsonRecord(shell.getDeviceProjectsIndex());
    if (!body || body.ok !== true || !Array.isArray(body.devices)) {
      return null;
    }
    const devices = body.devices
      .map(parseDeviceProjectsEntry)
      .filter((item): item is AndroidDeviceProjectsEntry => item !== null);
    return { ok: true, devices };
  }, null);
}

export function connectAndroidDeviceProject(
  deviceId: string,
  roomId: string,
  repositoryKey: string,
): AndroidDeviceProjectConnectResult {
  try {
    const shell = getAndroidShell();
    if (typeof shell?.connectDeviceProject !== "function") {
      return { ok: false, error: "unavailable" };
    }
    const body = parseBridgeJsonRecord(
      shell.connectDeviceProject(deviceId.trim(), roomId.trim(), repositoryKey.trim()),
    );
    if (!body) {
      return { ok: false, error: "invalid_response" };
    }
    const ok = body.ok === true;
    const pending = body.pending === true ? true : undefined;
    const requestId =
      typeof body.requestId === "string" && body.requestId.trim()
        ? body.requestId.trim()
        : undefined;
    const error =
      typeof body.error === "string" && body.error.trim() ? body.error.trim() : undefined;
    const message =
      typeof body.message === "string" && body.message.trim() ? body.message.trim() : undefined;
    return {
      ok,
      ...(pending !== undefined ? { pending } : {}),
      ...(requestId ? { requestId } : {}),
      ...(error ? { error } : {}),
      ...(message ? { message } : {}),
    };
  } catch {
    return { ok: false, error: "bridge_error" };
  }
}

export function parseAndroidDeviceProjectSwitchResult(
  rawDetail: unknown,
): AndroidDeviceProjectSwitchResultDetail | null {
  const body = parseBridgeJsonRecord(rawDetail);
  if (!body || typeof body.ok !== "boolean") {
    return null;
  }
  const deviceId = typeof body.deviceId === "string" ? body.deviceId.trim() : "";
  const requestId =
    typeof body.requestId === "string" && body.requestId.trim() ? body.requestId.trim() : undefined;
  const error = typeof body.error === "string" && body.error.trim() ? body.error.trim() : undefined;
  const message =
    typeof body.message === "string" && body.message.trim() ? body.message.trim() : undefined;
  return {
    ok: body.ok,
    deviceId,
    ...(requestId ? { requestId } : {}),
    ...(error ? { error } : {}),
    ...(message ? { message } : {}),
  };
}

export function onAndroidDeviceProjectSwitchResult(
  listener: (detail: AndroidDeviceProjectSwitchResultDetail) => void,
): () => void {
  return subscribeAndroidWindowEvent(
    ANDROID_DEVICE_PROJECT_SWITCH_RESULT_EVENT,
    parseAndroidDeviceProjectSwitchResult,
    listener,
  );
}

export function probeAndroidDeviceStatuses(): boolean {
  return callAndroidBridge((shell) => {
    if (typeof shell.probeDeviceStatuses !== "function") {
      return false;
    }
    const body = parseBridgeJsonRecord(shell.probeDeviceStatuses());
    return body?.ok === true;
  }, false);
}

export function parseAndroidDeviceStatusesChanged(
  rawDetail: unknown,
): AndroidDeviceStatusesChangedDetail | null {
  const body = parseBridgeJsonRecord(rawDetail);
  const rawStatuses = body?.statuses;
  if (!rawStatuses || typeof rawStatuses !== "object" || Array.isArray(rawStatuses)) {
    return null;
  }
  const statuses: Record<string, AndroidDeviceLiveStatus> = {};
  for (const [deviceId, value] of Object.entries(rawStatuses as Record<string, unknown>)) {
    const cleanId = deviceId.trim();
    const parsed = parseAndroidDeviceLiveStatus(value);
    if (cleanId && parsed) {
      statuses[cleanId] = parsed;
    }
  }
  return { statuses };
}

export function onAndroidDeviceStatusesChanged(
  listener: (detail: AndroidDeviceStatusesChangedDetail) => void,
): () => void {
  return subscribeAndroidWindowEvent(
    ANDROID_DEVICE_STATUSES_CHANGED_EVENT,
    parseAndroidDeviceStatusesChanged,
    listener,
  );
}
