import type { ResolvedLanguage } from "@/i18n";
import { apiClient } from "@/services/api";

export type LanguagePreference = "system" | ResolvedLanguage;
export type ThemePreference = "system" | "light" | "dark";
export type CodexPermission = "full-access" | "workspace-write" | "read-only";
export type AntigravityPermission = "full-access" | "sandbox-auto" | "accept-edits" | "plan";

export type CodexAgentPreferences = {
  path: string;
  permission: CodexPermission;
  models: string[];
  HTTPS_PROXY?: string;
};

export type AntigravityAgentPreferences = {
  path: string;
  permission: AntigravityPermission;
  models: string[];
  HTTPS_PROXY?: string;
};

export type AgentPreferences = {
  codex: CodexAgentPreferences;
  antigravity: AntigravityAgentPreferences;
};

export type AgentPreferencesUpdate = {
  codex?: Partial<CodexAgentPreferences>;
  antigravity?: Partial<AntigravityAgentPreferences>;
};

export type Preferences = {
  language: LanguagePreference;
  resolvedLanguage: ResolvedLanguage;
  theme: ThemePreference;
  agents?: AgentPreferences;
};

export type PreferencesUpdate = {
  language?: LanguagePreference;
  theme?: ThemePreference;
  agents?: AgentPreferencesUpdate;
};

export const DEFAULT_AGENT_PREFERENCES: AgentPreferences = {
  codex: { path: "codex", permission: "full-access", models: [] },
  antigravity: { path: "agy", permission: "full-access", models: [] },
};

const timeout = 5000;

export async function fetchPreferences(): Promise<Preferences> {
  const { data } = await apiClient.get<Preferences>("/api/preferences", { timeout });
  return data;
}

export async function updatePreferences(update: PreferencesUpdate): Promise<Preferences> {
  const { data } = await apiClient.patch<Preferences>("/api/preferences", update, { timeout });
  return data;
}

export async function applyCodexProxy(): Promise<void> {
  await apiClient.post(
    "/api/preferences/codex-proxy/apply",
    { confirmed: true },
    { timeout: 65000 },
  );
}
