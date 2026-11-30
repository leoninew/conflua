import { defineStore } from "pinia";
import { computed, ref } from "vue";

import type { MessageDescriptor, ResolvedLanguage } from "@/i18n";
import { ApiClientError } from "@/services/api";
import { appCacheKey } from "@/services/cacheKeys";
import { applyCodexProxy, fetchPreferences, updatePreferences } from "@/services/preferencesApi";
import type {
  AgentPreferences,
  AgentPreferencesUpdate,
  LanguagePreference,
  Preferences,
  PreferencesUpdate,
  ThemePreference,
} from "@/services/preferencesApi";
import { browserStorage, readJSON, writeJSON } from "@/services/storage";
import { useSessionModelsStore } from "@/stores/sessionModels";

type CachedAppearance = {
  theme?: unknown;
  resolvedLanguage?: unknown;
};

function isThemePreference(value: unknown): value is ThemePreference {
  return value === "system" || value === "light" || value === "dark";
}

function isResolvedLanguage(value: unknown): value is ResolvedLanguage {
  return value === "zh-CN" || value === "en";
}

function readCachedAppearance(): { theme: ThemePreference; resolvedLanguage: ResolvedLanguage } {
  try {
    const storage = browserStorage();
    if (!storage) {
      return { theme: "system", resolvedLanguage: "en" };
    }
    const cached = readJSON<CachedAppearance>(storage, appCacheKey("appearance"), {});
    return {
      theme: isThemePreference(cached.theme) ? cached.theme : "system",
      resolvedLanguage: isResolvedLanguage(cached.resolvedLanguage)
        ? cached.resolvedLanguage
        : "en",
    };
  } catch {
    return { theme: "system", resolvedLanguage: "en" };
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
    codex: { path: "codex", permission: "full-access", models: [] },
    antigravity: { path: "agy", permission: "full-access", models: [] },
  };
}

function sameStringList(left: readonly string[], right: readonly string[]): boolean {
  return left.length === right.length && left.every((value, index) => value === right[index]);
}

function agentsMatchUpdate(
  confirmed: AgentPreferences | undefined,
  update: AgentPreferencesUpdate | undefined,
): boolean {
  if (!update) {
    return true;
  }
  if (!confirmed) {
    return false;
  }
  if (update.codex) {
    if (
      (update.codex.path !== undefined && confirmed.codex.path !== update.codex.path) ||
      (update.codex.permission !== undefined &&
        confirmed.codex.permission !== update.codex.permission) ||
      (update.codex.HTTPS_PROXY !== undefined &&
        (confirmed.codex.HTTPS_PROXY ?? "") !== update.codex.HTTPS_PROXY) ||
      (update.codex.models !== undefined &&
        !sameStringList(confirmed.codex.models ?? [], update.codex.models))
    ) {
      return false;
    }
  }
  if (update.antigravity) {
    if (
      (update.antigravity.path !== undefined &&
        confirmed.antigravity.path !== update.antigravity.path) ||
      (update.antigravity.permission !== undefined &&
        confirmed.antigravity.permission !== update.antigravity.permission) ||
      (update.antigravity.HTTPS_PROXY !== undefined &&
        (confirmed.antigravity.HTTPS_PROXY ?? "") !== update.antigravity.HTTPS_PROXY) ||
      (update.antigravity.models !== undefined &&
        !sameStringList(confirmed.antigravity.models ?? [], update.antigravity.models))
    ) {
      return false;
    }
  }
  return true;
}

export const usePreferencesStore = defineStore("preferences", () => {
  const cachedAppearance = readCachedAppearance();
  const language = ref<LanguagePreference>("system");
  const resolvedLanguage = ref<ResolvedLanguage>(cachedAppearance.resolvedLanguage);
  const theme = ref<ThemePreference>(cachedAppearance.theme);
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
    language.value = preferences.language;
    resolvedLanguage.value = preferences.resolvedLanguage;
    theme.value = preferences.theme;
    writeCachedAppearance(preferences.theme, preferences.resolvedLanguage);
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

  function save(language: LanguagePreference): Promise<boolean> {
    return saveUpdate({ language });
  }

  function saveTheme(next: ThemePreference): Promise<boolean> {
    return saveUpdate({ theme: next });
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
    if (saved && (next.codex?.models !== undefined || next.antigravity?.models !== undefined)) {
      useSessionModelsStore().invalidateAll();
    }
    return saved;
  }

  async function restartCodexForProxy(): Promise<void> {
    const proxy = savedCodexProxy.value;
    await applyCodexProxy();
    codexProxyBeforeChange.value = savedCodexProxy.value === proxy ? null : proxy;
  }

  return {
    language,
    resolvedLanguage,
    theme,
    agents,
    loading,
    saving,
    error,
    codexProxyNeedsRestart,
    load,
    save,
    saveTheme,
    saveAgents,
    restartCodexForProxy,
  };
});
