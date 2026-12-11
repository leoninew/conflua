import type { ResolvedLanguage } from "@/i18n";
import { clientCacheKey } from "@/services/cacheKeys";
import {
  getAndroidClientPreferences,
  syncAndroidClientPreferences,
} from "@/services/capacitorShell";
import type { LanguagePreference, ThemePreference } from "@/services/preferencesApi";
import { browserStorage, readJSON, writeJSON } from "@/services/storage";

export const CLIENT_THEME_STORAGE_KEY = clientCacheKey("theme");
export const CLIENT_LANGUAGE_STORAGE_KEY = clientCacheKey("language");
export const CLIENT_AUTO_READ_STORAGE_KEY = clientCacheKey("auto-read-aloud");
export const CLIENT_DEVICE_LABEL_STORAGE_KEY = clientCacheKey("device-label");
export const CLIENT_DEVICE_LABEL_MAX_LENGTH = 64;

export function isThemePreference(value: unknown): value is ThemePreference {
  return value === "system" || value === "light" || value === "dark";
}

export function isLanguagePreference(value: unknown): value is LanguagePreference {
  return value === "system" || value === "zh-CN" || value === "en";
}

export function isResolvedLanguage(value: unknown): value is ResolvedLanguage {
  return value === "zh-CN" || value === "en";
}

export function detectDefaultLanguage(): ResolvedLanguage {
  try {
    const nav =
      (typeof window !== "undefined" ? window.navigator : undefined) ??
      (typeof navigator !== "undefined" ? navigator : undefined);
    const primary =
      Array.isArray(nav?.languages) && nav.languages.length > 0 ? nav.languages[0] : nav?.language;
    if (typeof primary === "string" && /^zh\b/i.test(primary.trim())) {
      return "zh-CN";
    }
  } catch {
    // Ignore restricted navigator access.
  }
  return "en";
}

export function resolveLanguagePreference(pref: LanguagePreference): ResolvedLanguage {
  if (pref === "zh-CN" || pref === "en") {
    return pref;
  }
  return detectDefaultLanguage();
}

export function normalizeClientDeviceLabel(value: string): string {
  return Array.from(value.trim()).slice(0, CLIENT_DEVICE_LABEL_MAX_LENGTH).join("");
}

function readStoredClientTheme(): ThemePreference | null {
  try {
    const storage = browserStorage();
    if (!storage) {
      return null;
    }
    const stored = readJSON<unknown>(storage, CLIENT_THEME_STORAGE_KEY, null);
    return isThemePreference(stored) ? stored : null;
  } catch {
    return null;
  }
}

function writeStoredClientTheme(theme: ThemePreference): void {
  try {
    const storage = browserStorage();
    if (!storage) {
      return;
    }
    writeJSON(storage, CLIENT_THEME_STORAGE_KEY, theme);
  } catch {
    // Ignore storage quota or private-mode errors.
  }
}

function readStoredClientLanguage(): LanguagePreference | null {
  try {
    const storage = browserStorage();
    if (!storage) {
      return null;
    }
    const stored = readJSON<unknown>(storage, CLIENT_LANGUAGE_STORAGE_KEY, null);
    return isLanguagePreference(stored) ? stored : null;
  } catch {
    return null;
  }
}

function writeStoredClientLanguage(language: LanguagePreference): void {
  try {
    const storage = browserStorage();
    if (!storage) {
      return;
    }
    writeJSON(storage, CLIENT_LANGUAGE_STORAGE_KEY, language);
  } catch {
    // Ignore storage quota or private-mode errors.
  }
}

function readStoredAutoRead(): boolean {
  if (typeof window === "undefined") {
    return false;
  }
  try {
    return window.localStorage.getItem(CLIENT_AUTO_READ_STORAGE_KEY) === "true";
  } catch {
    return false;
  }
}

function writeStoredAutoRead(enabled: boolean): void {
  if (typeof window === "undefined") {
    return;
  }
  try {
    window.localStorage.setItem(CLIENT_AUTO_READ_STORAGE_KEY, enabled ? "true" : "false");
  } catch {
    // Ignore storage write failures in private browsing or restricted WebViews.
  }
}

function readStoredDeviceLabel(): string | null {
  try {
    const storage = browserStorage();
    if (!storage) {
      return null;
    }
    const raw = storage.getItem(CLIENT_DEVICE_LABEL_STORAGE_KEY);
    if (!raw) {
      return null;
    }
    const normalized = normalizeClientDeviceLabel(raw);
    return normalized || null;
  } catch {
    return null;
  }
}

function writeStoredDeviceLabel(value: string): string | null {
  const normalized = normalizeClientDeviceLabel(value);
  try {
    const storage = browserStorage();
    if (!storage) {
      return normalized || null;
    }
    if (!normalized) {
      storage.removeItem(CLIENT_DEVICE_LABEL_STORAGE_KEY);
      return null;
    }
    storage.setItem(CLIENT_DEVICE_LABEL_STORAGE_KEY, normalized);
    return normalized;
  } catch {
    return normalized || null;
  }
}

export function readClientThemePreference(): ThemePreference | null {
  const androidPrefs = getAndroidClientPreferences();
  if (androidPrefs?.synced) {
    if (readStoredClientTheme() !== androidPrefs.theme) {
      writeStoredClientTheme(androidPrefs.theme);
    }
    return androidPrefs.theme;
  }
  const stored = readStoredClientTheme();
  if (stored !== null) {
    return stored;
  }
  if (androidPrefs && androidPrefs.theme !== "system") {
    writeStoredClientTheme(androidPrefs.theme);
    return androidPrefs.theme;
  }
  return null;
}

export function readClientLanguagePreference(): LanguagePreference | null {
  const androidPrefs = getAndroidClientPreferences();
  if (androidPrefs?.synced) {
    if (readStoredClientLanguage() !== androidPrefs.language) {
      writeStoredClientLanguage(androidPrefs.language);
    }
    return androidPrefs.language;
  }
  return readStoredClientLanguage();
}

export function readClientAppearance(): {
  theme: ThemePreference;
  language: LanguagePreference;
  resolvedLanguage: ResolvedLanguage;
} {
  const theme = readClientThemePreference() ?? "system";
  const language = readClientLanguagePreference() ?? "system";
  return {
    theme,
    language,
    resolvedLanguage: resolveLanguagePreference(language),
  };
}

export function readClientAutoReadPreference(): boolean {
  const androidPrefs = getAndroidClientPreferences();
  if (androidPrefs?.synced) {
    if (readStoredAutoRead() !== androidPrefs.autoReadAloud) {
      writeStoredAutoRead(androidPrefs.autoReadAloud);
    }
    return androidPrefs.autoReadAloud;
  }
  return readStoredAutoRead();
}

export function readClientDeviceLabelPreference(): string | null {
  const androidPrefs = getAndroidClientPreferences();
  if (androidPrefs?.synced) {
    const normalized = normalizeClientDeviceLabel(androidPrefs.deviceLabel) || null;
    if (readStoredDeviceLabel() !== normalized) {
      writeStoredDeviceLabel(normalized ?? "");
    }
    return normalized;
  }
  return readStoredDeviceLabel();
}

function currentAndroidSyncPayload() {
  const appearance = readClientAppearance();
  return {
    theme: appearance.theme,
    language: appearance.language,
    locale: appearance.resolvedLanguage,
    autoReadAloud: readClientAutoReadPreference(),
    deviceLabel: readClientDeviceLabelPreference() ?? "",
  };
}

export function syncCurrentClientPreferencesToAndroid(): boolean {
  return syncAndroidClientPreferences(currentAndroidSyncPayload());
}

export function writeClientThemePreference(theme: ThemePreference): void {
  writeStoredClientTheme(theme);
  const payload = currentAndroidSyncPayload();
  syncAndroidClientPreferences({
    ...payload,
    theme,
  });
}

export function writeClientLanguagePreference(language: LanguagePreference): ResolvedLanguage {
  const resolved = resolveLanguagePreference(language);
  writeStoredClientLanguage(language);
  const payload = currentAndroidSyncPayload();
  syncAndroidClientPreferences({
    ...payload,
    language,
    locale: resolved,
  });
  return resolved;
}

export function writeClientAutoReadPreference(enabled: boolean): void {
  const next = Boolean(enabled);
  writeStoredAutoRead(next);
  const payload = currentAndroidSyncPayload();
  syncAndroidClientPreferences({
    ...payload,
    autoReadAloud: next,
  });
}

export function writeClientDeviceLabelPreference(value: string): string | null {
  const normalized = writeStoredDeviceLabel(value);
  const payload = currentAndroidSyncPayload();
  syncAndroidClientPreferences({
    ...payload,
    deviceLabel: normalized ?? "",
  });
  return normalized;
}

export function applyAndroidClientPreferencesSnapshot(prefs: {
  theme: ThemePreference;
  language: LanguagePreference;
  locale?: ResolvedLanguage;
  autoReadAloud: boolean;
  deviceLabel: string;
}): {
  theme: ThemePreference;
  language: LanguagePreference;
  resolvedLanguage: ResolvedLanguage;
  autoReadAloud: boolean;
  deviceLabel: string | null;
} {
  writeStoredClientTheme(prefs.theme);
  writeStoredClientLanguage(prefs.language);
  writeStoredAutoRead(Boolean(prefs.autoReadAloud));
  const deviceLabel = writeStoredDeviceLabel(prefs.deviceLabel);
  const resolvedLanguage =
    prefs.language === "system" && isResolvedLanguage(prefs.locale)
      ? prefs.locale
      : resolveLanguagePreference(prefs.language);
  return {
    theme: prefs.theme,
    language: prefs.language,
    resolvedLanguage,
    autoReadAloud: Boolean(prefs.autoReadAloud),
    deviceLabel,
  };
}
