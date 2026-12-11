import { defineStore } from "pinia";
import { computed, ref } from "vue";

import { isMobileClient } from "@/domains/remote/remoteNavigation";
import { normalizeUserName, validateUserName } from "@/domains/settings/userName";
import type { MessageDescriptor, ResolvedLanguage } from "@/i18n";
import { ApiClientError } from "@/services/api";
import { appCacheKey, clientCacheKey } from "@/services/cacheKeys";
import { syncAndroidAppearance } from "@/services/capacitorShell";
import {
  DEFAULT_AGENT_PREFERENCES,
  applyCodexProxy,
  fetchPreferences,
  updatePreferences,
} from "@/services/preferencesApi";
import type {
  AgentPreferences,
  AgentPreferencesUpdate,
  LanguagePreference,
  Preferences,
  PreferencesUpdate,
  ThemePreference,
} from "@/services/preferencesApi";
import { isDesktopShell, isLocalTarget } from "@/services/remoteContext";
import { AGENT_RUNTIMES } from "@/services/runtimeRegistry";
import { browserStorage, readJSON, writeJSON } from "@/services/storage";
import { useSessionModelsStore } from "@/stores/sessionModels";

type CachedAppearance = {
  theme?: unknown;
  resolvedLanguage?: unknown;
};

function isThemePreference(value: unknown): value is ThemePreference {
  return value === "system" || value === "light" || value === "dark";
}

function isLanguagePreference(value: unknown): value is LanguagePreference {
  return value === "system" || value === "zh-CN" || value === "en";
}

function isResolvedLanguage(value: unknown): value is ResolvedLanguage {
  return value === "zh-CN" || value === "en";
}

function resolveLanguagePreference(pref: LanguagePreference): ResolvedLanguage {
  if (pref === "zh-CN" || pref === "en") {
    return pref;
  }
  return detectDefaultLanguage();
}

function readClientTheme(): ThemePreference | null {
  try {
    const storage = browserStorage();
    if (!storage) {
      return null;
    }
    const stored = readJSON<unknown>(storage, clientCacheKey("theme"), null);
    return isThemePreference(stored) ? stored : null;
  } catch {
    return null;
  }
}

function writeClientTheme(theme: ThemePreference): void {
  try {
    const storage = browserStorage();
    if (!storage) {
      return;
    }
    writeJSON(storage, clientCacheKey("theme"), theme);
  } catch {
    // Ignore storage quota or private-mode errors.
  }
}

function readClientLanguage(): LanguagePreference | null {
  try {
    const storage = browserStorage();
    if (!storage) {
      return null;
    }
    const stored = readJSON<unknown>(storage, clientCacheKey("language"), null);
    return isLanguagePreference(stored) ? stored : null;
  } catch {
    return null;
  }
}

function writeClientLanguage(language: LanguagePreference): void {
  try {
    const storage = browserStorage();
    if (!storage) {
      return;
    }
    writeJSON(storage, clientCacheKey("language"), language);
  } catch {
    // Ignore storage quota or private-mode errors.
  }
}

function detectDefaultLanguage(): ResolvedLanguage {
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

function usesClientLocalAppearance(): boolean {
  if (isDesktopShell()) {
    return false;
  }
  return !isLocalTarget() || isMobileClient();
}

function readClientAppearance(): {
  theme: ThemePreference;
  language: LanguagePreference;
  resolvedLanguage: ResolvedLanguage;
} {
  const clientTheme = readClientTheme();
  const clientLanguage = readClientLanguage();
  const effectiveLanguage: LanguagePreference = clientLanguage ?? "system";
  return {
    theme: clientTheme ?? "system",
    language: effectiveLanguage,
    resolvedLanguage: resolveLanguagePreference(effectiveLanguage),
  };
}

function readCachedAppearance(restoreLastInstance = false): {
  theme: ThemePreference;
  language: LanguagePreference;
  resolvedLanguage: ResolvedLanguage;
} {
  if (usesClientLocalAppearance()) {
    return readClientAppearance();
  }
  const defaultLanguage = detectDefaultLanguage();
  try {
    const storage = browserStorage();
    if (!storage) {
      return { theme: "system", language: "system", resolvedLanguage: defaultLanguage };
    }
    const desktopRemotePeer = isDesktopShell() && !isLocalTarget();
    const cached = readJSON<CachedAppearance | null>(
      storage,
      desktopRemotePeer ? appCacheKey("appearance", { kind: "local" }) : appCacheKey("appearance"),
      null,
    );
    const useClientPrefs = desktopRemotePeer || (restoreLastInstance && !isDesktopShell());
    const clientTheme = useClientPrefs ? readClientTheme() : null;
    const clientLanguage = useClientPrefs ? readClientLanguage() : null;
    const resolvedLanguage = clientLanguage
      ? resolveLanguagePreference(clientLanguage)
      : isResolvedLanguage(cached?.resolvedLanguage)
        ? cached.resolvedLanguage
        : defaultLanguage;
    return {
      theme: clientTheme ?? (isThemePreference(cached?.theme) ? cached.theme : "system"),
      language: clientLanguage ?? "system",
      resolvedLanguage,
    };
  } catch {
    return { theme: "system", language: "system", resolvedLanguage: defaultLanguage };
  }
}

function writeCachedAppearance(theme: ThemePreference, resolvedLanguage: ResolvedLanguage): void {
  try {
    const storage = browserStorage();
    if (!storage) {
      return;
    }
    writeJSON(storage, appCacheKey("appearance"), { theme, resolvedLanguage });
  } catch {
    // Ignore storage quota or private-mode errors.
  }
}

function cloneDefaultAgents(): AgentPreferences {
  return {
    codex: { ...DEFAULT_AGENT_PREFERENCES.codex, models: [] },
    antigravity: { ...DEFAULT_AGENT_PREFERENCES.antigravity, models: [] },
    grok: { ...DEFAULT_AGENT_PREFERENCES.grok, models: [] },
    claude: { ...DEFAULT_AGENT_PREFERENCES.claude, models: [] },
  };
}

function sameStringList(left: readonly string[], right: readonly string[]): boolean {
  return left.length === right.length && left.every((value, index) => value === right[index]);
}

function agentsMatchUpdate(
  confirmed: Preferences["agents"],
  update: AgentPreferencesUpdate | undefined,
): boolean {
  if (!update) {
    return true;
  }
  if (!confirmed) {
    return false;
  }
  return AGENT_RUNTIMES.every(({ id }) => {
    const requested = update[id];
    if (!requested) {
      return true;
    }
    const actual = confirmed[id];
    return (
      actual !== undefined &&
      (requested.path === undefined || actual.path === requested.path) &&
      (requested.permission === undefined || actual.permission === requested.permission) &&
      (requested.HTTPS_PROXY === undefined ||
        (actual.HTTPS_PROXY ?? "") === requested.HTTPS_PROXY) &&
      (requested.models === undefined || sameStringList(actual.models ?? [], requested.models))
    );
  });
}

export const usePreferencesStore = defineStore("preferences", () => {
  const cachedAppearance = readCachedAppearance(true);
  const language = ref<LanguagePreference>(cachedAppearance.language);
  const resolvedLanguage = ref<ResolvedLanguage>(cachedAppearance.resolvedLanguage);
  const theme = ref<ThemePreference>(cachedAppearance.theme);
  const userName = ref("");
  const agents = ref<AgentPreferences>(cloneDefaultAgents());
  const loading = ref(false);
  const saving = ref(false);
  const error = ref<MessageDescriptor | null>(null);
  const codexProxyBeforeChange = ref<string | null>(null);
  const savedCodexProxy = computed(() => agents.value.codex.HTTPS_PROXY ?? "");
  const codexProxyNeedsRestart = computed(
    () =>
      codexProxyBeforeChange.value !== null &&
      codexProxyBeforeChange.value !== savedCodexProxy.value,
  );
  let generation = 0;

  function apply(preferences: Preferences): void {
    if (usesClientLocalAppearance()) {
      const local = readClientAppearance();
      language.value = local.language;
      resolvedLanguage.value = local.resolvedLanguage;
      theme.value = local.theme;
      syncAndroidAppearance(local.theme, local.resolvedLanguage);
    } else if (!isLocalTarget()) {
      const clientLanguage = readClientLanguage();
      const clientTheme = readClientTheme();
      if (clientLanguage) {
        language.value = clientLanguage;
        resolvedLanguage.value = resolveLanguagePreference(clientLanguage);
      }
      if (clientTheme) {
        theme.value = clientTheme;
      }
      syncAndroidAppearance(theme.value, resolvedLanguage.value);
    } else {
      language.value = preferences.language;
      resolvedLanguage.value = preferences.resolvedLanguage;
      theme.value = preferences.theme;
      writeCachedAppearance(preferences.theme, preferences.resolvedLanguage);
      syncAndroidAppearance(preferences.theme, preferences.resolvedLanguage);
    }
    userName.value = preferences.userName ?? "";
    if (preferences.agents) {
      agents.value = {
        codex: {
          ...preferences.agents.codex,
          models: [...(preferences.agents.codex.models ?? [])],
        },
        antigravity: {
          ...preferences.agents.antigravity,
          models: [...(preferences.agents.antigravity.models ?? [])],
        },
        grok: {
          ...DEFAULT_AGENT_PREFERENCES.grok,
          ...preferences.agents.grok,
          models: [...(preferences.agents.grok?.models ?? [])],
        },
        claude: {
          ...DEFAULT_AGENT_PREFERENCES.claude,
          ...preferences.agents.claude,
          models: [...(preferences.agents.claude?.models ?? [])],
        },
      };
    }
  }

  async function load(): Promise<boolean> {
    const version = ++generation;
    loading.value = true;
    try {
      const preferences = await fetchPreferences();
      if (version !== generation) {
        return false;
      }
      apply(preferences);
      error.value = null;
      return true;
    } catch (caught) {
      if (version === generation) {
        error.value = {
          key: "settings.loadFailed",
          requestId: caught instanceof ApiClientError ? caught.requestId : undefined,
        };
      }
      return false;
    } finally {
      if (version === generation) {
        loading.value = false;
      }
    }
  }

  async function saveUpdate(update: PreferencesUpdate): Promise<boolean> {
    if (saving.value) {
      return false;
    }
    const version = ++generation;
    loading.value = false;
    saving.value = true;
    error.value = null;
    try {
      const preferences = await updatePreferences(update);
      if (version !== generation) {
        return false;
      }
      apply(preferences);
      return true;
    } catch (caught) {
      if (version !== generation) {
        return false;
      }
      if (caught instanceof ApiClientError && ["timeout", "network_error"].includes(caught.kind)) {
        try {
          const confirmed = await fetchPreferences();
          if (version !== generation) {
            return false;
          }
          apply(confirmed);
          if (
            (update.language === undefined || confirmed.language === update.language) &&
            (update.theme === undefined || confirmed.theme === update.theme) &&
            (update.userName === undefined || confirmed.userName === update.userName) &&
            agentsMatchUpdate(confirmed.agents, update.agents)
          ) {
            return true;
          }
        } catch {
          if (version !== generation) {
            return false;
          }
          error.value = { key: "settings.saveUnknown", requestId: caught.requestId };
          return false;
        }
      }
      error.value = {
        key: "settings.saveFailed",
        requestId: caught instanceof ApiClientError ? caught.requestId : undefined,
      };
      return false;
    } finally {
      saving.value = false;
    }
  }

  function save(next: LanguagePreference, options?: { localOnly?: boolean }): Promise<boolean> {
    if (options?.localOnly || !isLocalTarget() || isMobileClient()) {
      const nextResolved = resolveLanguagePreference(next);
      language.value = next;
      resolvedLanguage.value = nextResolved;
      error.value = null;
      writeClientLanguage(next);
      syncAndroidAppearance(theme.value, nextResolved);
      return Promise.resolve(true);
    }
    return saveUpdate({ language: next });
  }

  function saveTheme(next: ThemePreference, options?: { localOnly?: boolean }): Promise<boolean> {
    if (options?.localOnly || !isLocalTarget() || isMobileClient()) {
      theme.value = next;
      error.value = null;
      writeClientTheme(next);
      syncAndroidAppearance(next, resolvedLanguage.value);
      return Promise.resolve(true);
    }
    return saveUpdate({ theme: next });
  }

  function saveUserName(value: string): Promise<boolean> {
    if (validateUserName(value)) {
      return Promise.resolve(false);
    }
    return saveUpdate({ userName: normalizeUserName(value) });
  }

  async function saveAgents(next: AgentPreferencesUpdate): Promise<boolean> {
    const previousProxy = savedCodexProxy.value;
    const saved = await saveUpdate({ agents: next });
    if (saved && next.codex?.HTTPS_PROXY !== undefined && previousProxy !== savedCodexProxy.value) {
      codexProxyBeforeChange.value ??= previousProxy;
      if (!codexProxyNeedsRestart.value) {
        codexProxyBeforeChange.value = null;
      }
    }
    if (saved && AGENT_RUNTIMES.some(({ id }) => next[id]?.models !== undefined)) {
      useSessionModelsStore().invalidateAll();
    }
    return saved;
  }

  async function restartCodexForProxy(): Promise<void> {
    const proxy = savedCodexProxy.value;
    await applyCodexProxy();
    codexProxyBeforeChange.value = savedCodexProxy.value === proxy ? null : proxy;
  }

  function syncClientAppearance(): void {
    if (!usesClientLocalAppearance()) {
      return;
    }
    const local = readClientAppearance();
    language.value = local.language;
    resolvedLanguage.value = local.resolvedLanguage;
    theme.value = local.theme;
    syncAndroidAppearance(local.theme, local.resolvedLanguage);
  }

  function reset(): void {
    generation++;
    const cached = readCachedAppearance();
    language.value = cached.language;
    resolvedLanguage.value = cached.resolvedLanguage;
    theme.value = cached.theme;
    userName.value = "";
    agents.value = cloneDefaultAgents();
    loading.value = false;
    saving.value = false;
    error.value = null;
    codexProxyBeforeChange.value = null;
  }

  return {
    language,
    resolvedLanguage,
    theme,
    userName,
    agents,
    loading,
    saving,
    error,
    codexProxyNeedsRestart,
    load,
    save,
    saveTheme,
    saveUserName,
    saveAgents,
    restartCodexForProxy,
    syncClientAppearance,
    reset,
  };
});
