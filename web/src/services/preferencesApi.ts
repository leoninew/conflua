import type { ResolvedLanguage } from "@/i18n";
import { HTTP_TIMEOUT_MS, apiClient } from "@/services/api";

export type LanguagePreference = "system" | ResolvedLanguage;
export type ThemePreference = "system" | "light" | "dark";
export type ExternalEditorPreference = "auto" | "vscode" | "cursor" | "windsurf" | "custom";
export type CodexPermission = "full-access" | "workspace-write" | "read-only";
export type AntigravityPermission = "full-access" | "sandbox-auto" | "accept-edits" | "plan";
export type GrokPermission = "default" | "full-access";
export type ClaudePermission = "full-access" | "accept-edits" | "default";

export type CodexAgentPreferences = {
  path: string;
  permission: CodexPermission;
  models: string[];
  defaultModel?: string;
  modelReasoningEfforts?: Record<string, string>;
  HTTPS_PROXY?: string;
};

export type AntigravityAgentPreferences = {
  path: string;
  permission: AntigravityPermission;
  models: string[];
  defaultModel?: string;
  modelReasoningEfforts?: Record<string, string>;
  HTTPS_PROXY?: string;
};

export type AgentPreferences = {
  codex: CodexAgentPreferences;
  antigravity: AntigravityAgentPreferences;
  grok: {
    path: string;
    permission: GrokPermission;
    models: string[];
    defaultModel?: string;
    modelReasoningEfforts?: Record<string, string>;
    HTTPS_PROXY?: string;
  };
  claude: {
    path: string;
    permission: ClaudePermission;
    models: string[];
    defaultModel?: string;
    modelReasoningEfforts?: Record<string, string>;
    HTTPS_PROXY?: string;
  };
};

export type AgentPreferencesUpdate = {
  [Runtime in keyof AgentPreferences]?: Partial<AgentPreferences[Runtime]>;
};

export type Preferences = {
  userName?: string;
  language: LanguagePreference;
  resolvedLanguage: ResolvedLanguage;
  theme: ThemePreference;
  externalEditor?: ExternalEditorPreference;
  externalEditorCommand?: string;
  agents?: Omit<AgentPreferences, "grok" | "claude"> &
    Partial<Pick<AgentPreferences, "grok" | "claude">>;
};

export type PreferencesUpdate = {
  userName?: string;
  language?: LanguagePreference;
  theme?: ThemePreference;
  externalEditor?: ExternalEditorPreference;
  externalEditorCommand?: string;
  agents?: AgentPreferencesUpdate;
};

export const DEFAULT_AGENT_PREFERENCES: AgentPreferences = {
  codex: {
    path: "codex",
    permission: "full-access",
    models: [],
    defaultModel: "",
    modelReasoningEfforts: {},
  },
  antigravity: {
    path: "agy",
    permission: "full-access",
    models: [],
    defaultModel: "",
    modelReasoningEfforts: {},
  },
  grok: {
    path: "grok",
    permission: "full-access",
    models: [],
    defaultModel: "",
    modelReasoningEfforts: {},
  },
  claude: {
    path: "claude",
    permission: "full-access",
    models: [],
    defaultModel: "",
    modelReasoningEfforts: {},
  },
};

export async function fetchPreferences(options?: { local?: boolean }): Promise<Preferences> {
  const { data } = await apiClient.get<Preferences>(
    "/api/preferences",
    options?.local ? { local: true } : undefined,
  );
  return data;
}

export async function updatePreferences(
  update: PreferencesUpdate,
  options?: { local?: boolean },
): Promise<Preferences> {
  const { data } = await apiClient.patch<Preferences>(
    "/api/preferences",
    update,
    options?.local ? { local: true } : undefined,
  );
  return data;
}

export async function applyCodexProxy(options?: { local?: boolean }): Promise<void> {
  await apiClient.post(
    "/api/preferences/codex-proxy/apply",
    { confirmed: true },
    { timeout: HTTP_TIMEOUT_MS.runtime, ...(options?.local ? { local: true } : {}) },
  );
}
