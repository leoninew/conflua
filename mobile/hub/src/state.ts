import {
  detectSystemLocale,
  normalizeLanguage,
  normalizeLocale,
  normalizeTheme,
  translate,
  type TextKey,
} from "./i18n.ts";
import { parseAppUpdateSnapshot } from "./shared.ts";
import type {
  ClientPreferencesPayload,
  EndpointLiveStatus,
  HubDevice,
  HubNotice,
  HubState,
  HubView,
  ShowHubPayload,
} from "./types.ts";

const initialSystemLocale = detectSystemLocale();

export const state: HubState = {
  view: "connections",
  enteredSettingsFromConnections: false,
  canReturn: false,
  notice: null,
  appVersion: "",
  defaultDeviceLabel: "",
  theme: "system",
  language: "system",
  locale: initialSystemLocale,
  systemLocale: initialSystemLocale,
  autoReadAloud: false,
  backgroundKeepAlive: false,
  deviceLabel: "",
  deviceLabelFeedback: null,
  deviceLabelFeedbackTimer: null,
  devices: [],
  activeDeviceId: "",
  activeEndpointId: "",
  endpointStatuses: {},
  searchQuery: "",
  openMenuId: null,
  switchingId: null,
  switchingEndpointId: null,
  refreshingDeviceId: null,
  refreshingEndpointId: null,
  addingDevice: false,
  switchError: null,
  renamingId: null,
  deletingId: null,
  deletingEndpointId: null,
  deleteEndpointMode: "",
  deleteLabel: "",
  deleteOrigin: "",
  appUpdate: null,
};

let lastRenderedView: HubView | null = null;

export function getLastRenderedView(): HubView | null {
  return lastRenderedView;
}

export function setLastRenderedView(view: HubView | null): void {
  lastRenderedView = view;
}

export function byId<T extends HTMLElement = HTMLElement>(id: string): T {
  const el = document.getElementById(id);
  if (!el) {
    throw new Error(`Missing required element #${id}`);
  }
  return el as T;
}

export function t(key: TextKey): string {
  return translate(state.locale, key);
}

const systemDarkMedia =
  typeof window.matchMedia === "function"
    ? window.matchMedia("(prefers-color-scheme: dark)")
    : null;

export function applyThemeAttribute(): void {
  const isDark =
    state.theme === "dark" ||
    (state.theme === "system" && Boolean(systemDarkMedia && systemDarkMedia.matches));
  document.documentElement.dataset.theme = state.theme;
  document.documentElement.dataset.resolvedTheme = isDark ? "dark" : "light";
}

export function initSystemThemeListener(): void {
  if (systemDarkMedia && typeof systemDarkMedia.addEventListener === "function") {
    systemDarkMedia.addEventListener("change", applyThemeAttribute);
  }
  applyThemeAttribute();
}

export function findDeviceLabel(deviceId: string): string {
  if (!deviceId || !Array.isArray(state.devices)) return "";
  const found = state.devices.find((d) => d && d.id === deviceId);
  return found && typeof found.label === "string" ? found.label : "";
}

export function normalizeNotice(
  raw: Partial<HubNotice> | null | undefined,
  resolveErrorMessage: (code: string, fallbackMessage: string) => string,
): HubNotice | null {
  if (!raw || typeof raw !== "object") return null;
  const deviceId = typeof raw.deviceId === "string" ? raw.deviceId : "";
  const deviceLabel =
    typeof raw.deviceLabel === "string" && raw.deviceLabel.trim()
      ? raw.deviceLabel.trim()
      : findDeviceLabel(deviceId);
  const origin = typeof raw.origin === "string" ? raw.origin : "";
  const errorCode = typeof raw.errorCode === "string" ? raw.errorCode : "";
  const rawMsg = typeof raw.message === "string" ? raw.message.trim() : "";
  const message = rawMsg || resolveErrorMessage(errorCode, "");
  return {
    deviceId,
    deviceLabel,
    origin,
    errorCode,
    message,
    permissionDenied: Boolean(raw.permissionDenied),
    retryable: raw.retryable !== false,
  };
}

export function applyHubPayload(
  payload: ShowHubPayload,
  resolveErrorMessage: (code: string, fallbackMessage: string) => string,
): void {
  state.view = payload.view === "settings" ? "settings" : "connections";
  lastRenderedView = state.view;
  state.enteredSettingsFromConnections = false;
  state.canReturn = Boolean(payload.canReturn);
  state.appVersion = typeof payload.appVersion === "string" ? payload.appVersion.trim() : "";
  state.defaultDeviceLabel =
    typeof payload.defaultDeviceLabel === "string" ? payload.defaultDeviceLabel.trim() : "";
  state.devices = Array.isArray(payload.devices) ? payload.devices : [];
  state.activeDeviceId = payload.activeDeviceId || "";
  state.activeEndpointId = payload.activeEndpointId || "";
  state.endpointStatuses =
    payload.endpointStatuses && typeof payload.endpointStatuses === "object"
      ? { ...payload.endpointStatuses }
      : {};
  state.theme = normalizeTheme(payload.theme);
  state.language = normalizeLanguage(payload.language);
  if (state.language === "zh-CN" || state.language === "en") {
    state.locale = state.language;
  } else {
    state.locale = normalizeLocale(payload.locale, state.systemLocale);
    state.systemLocale = state.locale;
  }
  state.notice = normalizeNotice(payload.notice, resolveErrorMessage);
  state.searchQuery = "";
  state.openMenuId = null;
  state.switchingId = null;
  state.switchingEndpointId = null;
  state.refreshingDeviceId = null;
  state.refreshingEndpointId = null;
  state.switchError = null;
  state.deviceLabelFeedback = null;

  state.autoReadAloud = Boolean(payload.autoReadAloud);
  state.backgroundKeepAlive = Boolean(payload.backgroundKeepAlive);
  state.deviceLabel =
    typeof payload.deviceLabel === "string" ? payload.deviceLabel.trim().slice(0, 64) : "";
  state.appUpdate = parseAppUpdateSnapshot(payload.appUpdate);
  applyThemeAttribute();
}

export function applyClientPreferencesPayload(
  prefs: ClientPreferencesPayload,
): { deviceLabelUpdated: boolean } {
  let deviceLabelUpdated = false;
  if (typeof prefs.theme === "string") {
    state.theme = normalizeTheme(prefs.theme);
    applyThemeAttribute();
  }
  if (typeof prefs.language === "string") {
    state.language = normalizeLanguage(prefs.language);
  }
  if (state.language === "zh-CN" || state.language === "en") {
    state.locale = state.language;
  } else if (typeof prefs.locale === "string") {
    state.locale = normalizeLocale(prefs.locale, state.systemLocale);
    state.systemLocale = state.locale;
  }
  if (typeof prefs.autoReadAloud === "boolean") {
    state.autoReadAloud = prefs.autoReadAloud;
  }
  if (typeof prefs.backgroundKeepAlive === "boolean") {
    state.backgroundKeepAlive = prefs.backgroundKeepAlive;
  }
  if (typeof prefs.deviceLabel === "string") {
    state.deviceLabel = prefs.deviceLabel.trim().slice(0, 64);
    deviceLabelUpdated = true;
  }
  return { deviceLabelUpdated };
}

export function applyDeviceStateUpdate(
  devices: HubDevice[] | null | undefined,
  activeDeviceId?: string,
  activeEndpointId?: string,
): void {
  state.devices = Array.isArray(devices) ? devices : [];
  state.activeDeviceId = activeDeviceId || "";
  state.activeEndpointId = activeEndpointId || "";
}

export function applyEndpointStatusUpdate(endpointId: string, status: string): boolean {
  if (!endpointId) return false;
  if (status === "online" || status === "offline" || status === "checking") {
    state.endpointStatuses[endpointId] = status as EndpointLiveStatus;
  } else {
    delete state.endpointStatuses[endpointId];
  }
  return true;
}

export function applyUpdateSnapshot(snapshot: unknown): void {
  state.appUpdate = parseAppUpdateSnapshot(snapshot);
}
