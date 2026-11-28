import { defineStore } from "pinia";
import { ref } from "vue";

import type { MessageDescriptor, ResolvedLanguage } from "@/i18n";
import { ApiClientError } from "@/services/api";
import { fetchPreferences, updatePreferences } from "@/services/preferencesApi";
import type {
  AgentPreferences,
  AgentPreferencesUpdate,
  LanguagePreference,
  Preferences,
  PreferencesUpdate,
  ThemePreference,
} from "@/services/preferencesApi";

function cloneDefaultAgents(): AgentPreferences {
  return {
    codex: { path: "codex", permission: "full-access" },
    antigravity: { path: "agy", permission: "full-access" },
  };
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
        confirmed.codex.permission !== update.codex.permission)
    ) {
      return false;
    }
  }
  if (update.antigravity) {
    if (
      (update.antigravity.path !== undefined &&
        confirmed.antigravity.path !== update.antigravity.path) ||
      (update.antigravity.permission !== undefined &&
        confirmed.antigravity.permission !== update.antigravity.permission)
    ) {
      return false;
    }
  }
  return true;
}

export const usePreferencesStore = defineStore("preferences", () => {
  const language = ref<LanguagePreference>("system");
  const resolvedLanguage = ref<ResolvedLanguage>("en");
  const theme = ref<ThemePreference>("system");
  const agents = ref<AgentPreferences>(cloneDefaultAgents());
  const loading = ref(false);
  const saving = ref(false);
  const error = ref<MessageDescriptor | null>(null);
  let generation = 0;

  function apply(preferences: Preferences): void {
    language.value = preferences.language;
    resolvedLanguage.value = preferences.resolvedLanguage;
    theme.value = preferences.theme;
    if (preferences.agents) {
      agents.value = {
        codex: { ...preferences.agents.codex },
        antigravity: { ...preferences.agents.antigravity },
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

  function saveAgents(next: AgentPreferencesUpdate): Promise<boolean> {
    return saveUpdate({ agents: next });
  }

  return {
    language,
    resolvedLanguage,
    theme,
    agents,
    loading,
    saving,
    error,
    load,
    save,
    saveTheme,
    saveAgents,
  };
});
