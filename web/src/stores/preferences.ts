import { defineStore } from "pinia";
import { computed, ref } from "vue";

import { isMobileClient } from "@/domains/remote/remoteNavigation";
import { normalizeUserName, validateUserName } from "@/domains/settings/userName";
import type { MessageDescriptor, ResolvedLanguage } from "@/i18n";
import { ApiClientError } from "@/services/api";
import { appCacheKey } from "@/services/cacheKeys";
import type { AndroidClientPreferencesChangedDetail } from "@/services/capacitorShell";
import {
  applyAndroidClientPreferencesSnapshot,
  detectDefaultLanguage,
  isResolvedLanguage,
  isThemePreference,
  readClientAppearance,
  readClientLanguagePreference,
  readClientThemePreference,
  resolveLanguagePreference,
  syncCurrentClientPreferencesToAndroid,
  writeClientLanguagePreference,
  writeClientThemePreference,
} from "@/services/clientPreferences";
import { syncAutoReadPreference } from "@/services/speechPlayback";
import {
  DEFAULT_AGENT_PREFERENCES,
  applyCodexProxy,
  fetchPreferences,
  updatePreferences,
} from "@/services/preferencesApi";
import type {
  AgentPreferences,
  AgentPreferencesUpdate,
  ExternalEditorPreference,
  LanguagePreference,
  Preferences,
  PreferencesUpdate,
  ThemePreference,
} from "@/services/preferencesApi";
import { activePeerId, isDesktopShell, isLocalTarget } from "@/services/remoteContext";
import { AGENT_RUNTIMES } from "@/services/runtimeRegistry";
import { syncDesktopShellLanguage } from "@/services/shell/desktopBridge";
import { browserStorage, readJSON, writeJSON } from "@/services/storage";
import { useRuntimeModelsStore } from "@/stores/runtimeModels";
import { useSessionModelsStore } from "@/stores/sessionModels";

type CachedAppearance = {
  theme?: unknown;
  resolvedLanguage?: unknown;
};

function normalizeRoutePathname(pathname: string): string {
  const baseUrl = import.meta.env.BASE_URL || "/";
  const normalizedBase = baseUrl.endsWith("/") ? baseUrl.slice(0, -1) : baseUrl;
  let relative = pathname;
  if (normalizedBase && normalizedBase !== "/" && pathname.startsWith(normalizedBase)) {
    const rest = pathname.slice(normalizedBase.length);
    relative = rest.startsWith("/") ? rest : `/${rest}`;
  } else if (pathname === "/static" || pathname.startsWith("/static/")) {
    const rest = pathname.slice("/static".length);
    relative = rest.startsWith("/") ? rest : `/${rest}`;
  }
  return relative.replace(/\/+$/, "") || "/";
}

function isClientOnlyRouteLocation(): boolean {
  if (typeof window === "undefined") {
    return false;
  }
  const relative = normalizeRoutePathname(window.location?.pathname ?? "");
  return (
    relative === "/remote" || relative.startsWith("/remote/") || relative === "/client-settings"
  );
}

function isDesktopPeerControl(): boolean {
  return Boolean(activePeerId.value) && !isMobileClient();
}

function usesClientLocalAppearance(): boolean {
  if (isDesktopShell() || isDesktopPeerControl()) {
    return false;
  }
  return !isLocalTarget() || isMobileClient() || isClientOnlyRouteLocation();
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
    const desktopRemotePeer = isDesktopPeerControl();
    const cached = readJSON<CachedAppearance | null>(
      storage,
      desktopRemotePeer ? appCacheKey("appearance", { kind: "local" }) : appCacheKey("appearance"),
      null,
    );
    const useClientPrefs = !desktopRemotePeer && restoreLastInstance && !isDesktopShell();
    const clientTheme = useClientPrefs ? readClientThemePreference() : null;
    const clientLanguage = useClientPrefs ? readClientLanguagePreference() : null;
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

function writeCachedAppearance(
  theme: ThemePreference,
  resolvedLanguage: ResolvedLanguage,
  local = false,
): void {
  try {
    const storage = browserStorage();
    if (!storage) {
      return;
    }
    writeJSON(storage, appCacheKey("appearance", local ? { kind: "local" } : undefined), {
      theme,
      resolvedLanguage,
    });
  } catch {
    // Ignore storage quota or private-mode errors.
  }
}

function normalizeModelReasoningEfforts(
  value: Record<string, string> | undefined,
): Record<string, string> {
  if (!value) {
    return {};
  }
  const normalized: Record<string, string> = {};
  for (const [modelId, effort] of Object.entries(value)) {
    if (effort !== "") {
      normalized[modelId] = effort;
    }
  }
  return normalized;
}

function cloneDefaultAgents(): AgentPreferences {
  return {
    codex: {
      ...DEFAULT_AGENT_PREFERENCES.codex,
      models: [],
      defaultModel: "",
      modelReasoningEfforts: {},
    },
    antigravity: {
      ...DEFAULT_AGENT_PREFERENCES.antigravity,
      models: [],
      defaultModel: "",
      modelReasoningEfforts: {},
    },
    grok: {
      ...DEFAULT_AGENT_PREFERENCES.grok,
      models: [],
      defaultModel: "",
      modelReasoningEfforts: {},
    },
    claude: {
      ...DEFAULT_AGENT_PREFERENCES.claude,
      models: [],
      defaultModel: "",
      modelReasoningEfforts: {},
    },
  };
}

function sameStringList(left: readonly string[], right: readonly string[]): boolean {
  return left.length === right.length && left.every((value, index) => value === right[index]);
}

function sameStringRecord(left: Record<string, string>, right: Record<string, string>): boolean {
  const leftEntries = Object.entries(left).filter(([, value]) => value !== "");
  const rightEntries = Object.entries(right).filter(([, value]) => value !== "");
  if (leftEntries.length !== rightEntries.length) {
    return false;
  }
  return leftEntries.every(([key, value]) => right[key] === value);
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
      (requested.models === undefined || sameStringList(actual.models ?? [], requested.models)) &&
      (requested.defaultModel === undefined ||
        (actual.defaultModel ?? "") === requested.defaultModel) &&
      (requested.modelReasoningEfforts === undefined ||
        sameStringRecord(actual.modelReasoningEfforts ?? {}, requested.modelReasoningEfforts))
    );
  });
}

export const usePreferencesStore = defineStore("preferences", () => {
  const cachedAppearance = readCachedAppearance(true);
  const language = ref<LanguagePreference>(cachedAppearance.language);
  const resolvedLanguage = ref<ResolvedLanguage>(cachedAppearance.resolvedLanguage);
  const theme = ref<ThemePreference>(cachedAppearance.theme);
  const userName = ref("");
  const externalEditor = ref<ExternalEditorPreference>("auto");
  const externalEditorCommand = ref("");
  const agents = ref<AgentPreferences>(cloneDefaultAgents());
  const loading = ref(false);
  const saving = ref(false);
  const error = ref<MessageDescriptor | null>(null);
  const clientPreferencesRevision = ref(0);
  const codexProxyBeforeChange = ref<string | null>(null);
  const savedCodexProxy = computed(() => agents.value.codex.HTTPS_PROXY ?? "");
  const codexProxyNeedsRestart = computed(
    () =>
      codexProxyBeforeChange.value !== null &&
      codexProxyBeforeChange.value !== savedCodexProxy.value,
  );
  let generation = 0;

  function apply(preferences: Preferences, localBackend = false, appearanceOnly = false): void {
    if (localBackend) {
      language.value = preferences.language;
      resolvedLanguage.value = preferences.resolvedLanguage;
      theme.value = preferences.theme;
      writeCachedAppearance(preferences.theme, preferences.resolvedLanguage, true);
      void syncDesktopShellLanguage(preferences.resolvedLanguage);
    } else if (usesClientLocalAppearance()) {
      const local = readClientAppearance();
      language.value = local.language;
      resolvedLanguage.value = local.resolvedLanguage;
      theme.value = local.theme;
      syncCurrentClientPreferencesToAndroid();
    } else if (isLocalTarget()) {
      language.value = preferences.language;
      resolvedLanguage.value = preferences.resolvedLanguage;
      theme.value = preferences.theme;
      writeCachedAppearance(preferences.theme, preferences.resolvedLanguage);
      void syncDesktopShellLanguage(preferences.resolvedLanguage);
    }
    if (appearanceOnly) {
      return;
    }
    userName.value = preferences.userName ?? "";
    externalEditor.value = preferences.externalEditor ?? "auto";
    externalEditorCommand.value = preferences.externalEditorCommand ?? "";
    if (preferences.agents) {
      agents.value = {
        codex: {
          ...preferences.agents.codex,
          models: [...(preferences.agents.codex.models ?? [])],
          defaultModel: preferences.agents.codex.defaultModel ?? "",
          modelReasoningEfforts: normalizeModelReasoningEfforts(
            preferences.agents.codex.modelReasoningEfforts,
          ),
        },
        antigravity: {
          ...preferences.agents.antigravity,
          models: [...(preferences.agents.antigravity.models ?? [])],
          defaultModel: preferences.agents.antigravity.defaultModel ?? "",
          modelReasoningEfforts: normalizeModelReasoningEfforts(
            preferences.agents.antigravity.modelReasoningEfforts,
          ),
        },
        grok: {
          ...DEFAULT_AGENT_PREFERENCES.grok,
          ...preferences.agents.grok,
          models: [...(preferences.agents.grok?.models ?? [])],
          defaultModel: preferences.agents.grok?.defaultModel ?? "",
          modelReasoningEfforts: normalizeModelReasoningEfforts(
            preferences.agents.grok?.modelReasoningEfforts,
          ),
        },
        claude: {
          ...DEFAULT_AGENT_PREFERENCES.claude,
          ...preferences.agents.claude,
          models: [...(preferences.agents.claude?.models ?? [])],
          defaultModel: preferences.agents.claude?.defaultModel ?? "",
          modelReasoningEfforts: normalizeModelReasoningEfforts(
            preferences.agents.claude?.modelReasoningEfforts,
          ),
        },
      };
    }
  }

  async function load(options?: { local?: boolean }): Promise<boolean> {
    const local = Boolean(options?.local);
    const version = ++generation;
    loading.value = true;
    try {
      const preferences = local
        ? await fetchPreferences({ local: true })
        : await fetchPreferences();
      if (version !== generation) {
        return false;
      }
      apply(preferences, local);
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

  async function saveUpdate(
    update: PreferencesUpdate,
    options?: { local?: boolean; appearanceOnly?: boolean },
  ): Promise<boolean> {
    if (saving.value) {
      return false;
    }
    const local = Boolean(options?.local);
    const appearanceOnly = Boolean(options?.appearanceOnly);
    const version = ++generation;
    loading.value = false;
    saving.value = true;
    error.value = null;
    try {
      const preferences = local
        ? await updatePreferences(update, { local: true })
        : await updatePreferences(update);
      if (version !== generation) {
        return false;
      }
      apply(preferences, local, appearanceOnly);
      return true;
    } catch (caught) {
      if (version !== generation) {
        return false;
      }
      if (caught instanceof ApiClientError && ["timeout", "network_error"].includes(caught.kind)) {
        try {
          const confirmed = local
            ? await fetchPreferences({ local: true })
            : await fetchPreferences();
          if (version !== generation) {
            return false;
          }
          apply(confirmed, local, appearanceOnly);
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

  function save(
    next: LanguagePreference,
    options?: { localOnly?: boolean; local?: boolean },
  ): Promise<boolean> {
    if (options?.local) {
      return saveUpdate({ language: next }, { local: true });
    }
    if (isDesktopPeerControl() && !options?.localOnly) {
      return saveUpdate({ language: next }, { local: true, appearanceOnly: true });
    }
    if (options?.localOnly || usesClientLocalAppearance()) {
      const nextResolved = writeClientLanguagePreference(next);
      language.value = next;
      resolvedLanguage.value = nextResolved;
      error.value = null;
      return Promise.resolve(true);
    }
    return saveUpdate({ language: next });
  }

  function saveTheme(
    next: ThemePreference,
    options?: { localOnly?: boolean; local?: boolean },
  ): Promise<boolean> {
    if (options?.local) {
      return saveUpdate({ theme: next }, { local: true });
    }
    if (isDesktopPeerControl() && !options?.localOnly) {
      return saveUpdate({ theme: next }, { local: true, appearanceOnly: true });
    }
    if (options?.localOnly || usesClientLocalAppearance()) {
      theme.value = next;
      error.value = null;
      writeClientThemePreference(next);
      return Promise.resolve(true);
    }
    return saveUpdate({ theme: next });
  }

  function saveUserName(value: string, options?: { local?: boolean }): Promise<boolean> {
    if (validateUserName(value)) {
      return Promise.resolve(false);
    }
    return saveUpdate(
      { userName: normalizeUserName(value) },
      options?.local ? { local: true } : undefined,
    );
  }

  async function saveExternalEditor(
    next: { externalEditor?: ExternalEditorPreference; externalEditorCommand?: string },
    options?: { local?: boolean },
  ): Promise<boolean> {
    return saveUpdate(next, options?.local ? { local: true } : undefined);
  }

  async function saveAgents(
    next: AgentPreferencesUpdate,
    options?: { local?: boolean },
  ): Promise<boolean> {
    const previousAgents = Object.fromEntries(
      AGENT_RUNTIMES.map(({ id }) => [
        id,
        { path: agents.value[id].path, proxy: agents.value[id].HTTPS_PROXY ?? "" },
      ]),
    ) as Record<keyof AgentPreferences, { path: string; proxy: string }>;
    const previousProxy = savedCodexProxy.value;
    const saved = await saveUpdate({ agents: next }, options?.local ? { local: true } : undefined);
    if (saved && next.codex?.HTTPS_PROXY !== undefined && previousProxy !== savedCodexProxy.value) {
      codexProxyBeforeChange.value ??= previousProxy;
      if (!codexProxyNeedsRestart.value) {
        codexProxyBeforeChange.value = null;
      }
    }
    if (saved) {
      const runtimeModels = useRuntimeModelsStore();
      for (const { id } of AGENT_RUNTIMES) {
        const pathChanged = agents.value[id].path !== previousAgents[id].path;
        const proxyChanged =
          id !== "codex" && (agents.value[id].HTTPS_PROXY ?? "") !== previousAgents[id].proxy;
        if (pathChanged || proxyChanged) {
          runtimeModels.invalidate(id, options);
        }
      }
      if (
        AGENT_RUNTIMES.some(
          ({ id }) =>
            next[id]?.models !== undefined ||
            next[id]?.defaultModel !== undefined ||
            next[id]?.modelReasoningEfforts !== undefined,
        )
      ) {
        useSessionModelsStore().invalidateAll();
      }
    }
    return saved;
  }

  async function restartCodexForProxy(options?: { local?: boolean }): Promise<void> {
    const proxy = savedCodexProxy.value;
    await (options?.local ? applyCodexProxy({ local: true }) : applyCodexProxy());
    codexProxyBeforeChange.value = savedCodexProxy.value === proxy ? null : proxy;
    useRuntimeModelsStore().invalidate("codex", options);
  }

  function syncClientAppearance(): void {
    if (!usesClientLocalAppearance()) {
      return;
    }
    const local = readClientAppearance();
    language.value = local.language;
    resolvedLanguage.value = local.resolvedLanguage;
    theme.value = local.theme;
    syncCurrentClientPreferencesToAndroid();
  }

  function applyAndroidClientPreferences(detail: AndroidClientPreferencesChangedDetail): void {
    const applied = applyAndroidClientPreferencesSnapshot(detail);
    language.value = applied.language;
    resolvedLanguage.value = applied.resolvedLanguage;
    theme.value = applied.theme;
    error.value = null;
    syncAutoReadPreference(applied.autoReadAloud);
    clientPreferencesRevision.value += 1;
  }

  function reset(): void {
    generation++;
    if (!isDesktopPeerControl()) {
      const cached = readCachedAppearance();
      language.value = cached.language;
      resolvedLanguage.value = cached.resolvedLanguage;
      theme.value = cached.theme;
    }
    userName.value = "";
    externalEditor.value = "auto";
    externalEditorCommand.value = "";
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
    externalEditor,
    externalEditorCommand,
    agents,
    loading,
    saving,
    error,
    clientPreferencesRevision,
    codexProxyNeedsRestart,
    load,
    save,
    saveTheme,
    saveUserName,
    saveExternalEditor,
    saveAgents,
    restartCodexForProxy,
    syncClientAppearance,
    applyAndroidClientPreferences,
    reset,
  };
});
