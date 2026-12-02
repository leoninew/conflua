import type { AgentPreferences } from "@/services/preferencesApi";
import type { AgentRuntime } from "@/services/roomApi";

export type RuntimePermissionOption<Runtime extends AgentRuntime = AgentRuntime> = {
  value: AgentPreferences[Runtime]["permission"];
  labelKey: string;
};

export type RuntimeDescriptor<Runtime extends AgentRuntime = AgentRuntime> = {
  id: Runtime;
  icon: Runtime;
  labelKey: string;
  settingsSectionKey: string;
  permissions: readonly RuntimePermissionOption<Runtime>[];
};

export const RUNTIME_REGISTRY = {
  codex: {
    id: "codex",
    icon: "codex",
    labelKey: "setup.runtimeCodex",
    settingsSectionKey: "settings.codexSection",
    permissions: [
      { value: "full-access", labelKey: "settings.permissions.codex.fullAccess" },
      { value: "workspace-write", labelKey: "settings.permissions.codex.workspaceWrite" },
      { value: "read-only", labelKey: "settings.permissions.codex.readOnly" },
    ],
  },
  antigravity: {
    id: "antigravity",
    icon: "antigravity",
    labelKey: "setup.runtimeAntigravity",
    settingsSectionKey: "settings.antigravitySection",
    permissions: [
      { value: "full-access", labelKey: "settings.permissions.antigravity.fullAccess" },
      { value: "sandbox-auto", labelKey: "settings.permissions.antigravity.sandboxAuto" },
      { value: "accept-edits", labelKey: "settings.permissions.antigravity.acceptEdits" },
      { value: "plan", labelKey: "settings.permissions.antigravity.plan" },
    ],
  },
  grok: {
    id: "grok",
    icon: "grok",
    labelKey: "setup.runtimeGrok",
    settingsSectionKey: "settings.grokSection",
    permissions: [
      { value: "full-access", labelKey: "settings.permissions.grok.fullAccess" },
      { value: "default", labelKey: "settings.permissions.grok.default" },
    ],
  },
  claude: {
    id: "claude",
    icon: "claude",
    labelKey: "setup.runtimeClaude",
    settingsSectionKey: "settings.claudeSection",
    permissions: [
      { value: "full-access", labelKey: "settings.permissions.claude.fullAccess" },
      { value: "accept-edits", labelKey: "settings.permissions.claude.acceptEdits" },
      { value: "default", labelKey: "settings.permissions.claude.default" },
    ],
  },
} as const satisfies { [Runtime in AgentRuntime]: RuntimeDescriptor<Runtime> };

export const AGENT_RUNTIMES: readonly RuntimeDescriptor[] = Object.values(RUNTIME_REGISTRY);

export function isAgentRuntime(value: unknown): value is AgentRuntime {
  return typeof value === "string" && Object.hasOwn(RUNTIME_REGISTRY, value);
}
