import type { AppIconName } from "@/components/AppIcon.vue";
import {
  resolveEffectiveDefaultModel,
  resolveEffectiveReasoningEffort,
} from "@/domains/settings/agentModels";
import type { DirectStepKind, DirectStepStatus } from "@/services/directChatApi";
import type { AgentPreferences } from "@/services/preferencesApi";
import type { AgentRuntime, DirectMessageMeta, SessionModelOption } from "@/services/roomApi";
import { AGENT_RUNTIMES, RUNTIME_REGISTRY, isAgentRuntime } from "@/services/runtimeRegistry";
import { filterAllowedSessionModels } from "@/stores/runtimeModels";

export type DirectModelSelection = {
  runtime: AgentRuntime;
  model: string;
  reasoningEffort: string;
};

export type DirectRuntimeAvailability = "idle" | "loading" | "available" | "unavailable";

export function runtimeDisplayName(
  runtime: string | null | undefined,
  t: (key: string) => string,
): string {
  if (isAgentRuntime(runtime)) {
    return t(RUNTIME_REGISTRY[runtime].labelKey);
  }
  return runtime?.trim() || t("direct.agent");
}

export function runtimeIconName(runtime: string | null | undefined): AppIconName {
  return isAgentRuntime(runtime) ? RUNTIME_REGISTRY[runtime].icon : "bot";
}

export function resolveAvailableRuntimeModels(
  allModels: readonly SessionModelOption[],
  agentPrefs: Pick<AgentPreferences[AgentRuntime], "models"> | undefined,
): SessionModelOption[] {
  return filterAllowedSessionModels(allModels, agentPrefs?.models ?? []);
}

export function resolveDefaultSelectionForRuntime(
  runtime: AgentRuntime,
  allModels: readonly SessionModelOption[],
  agentPrefs: AgentPreferences[AgentRuntime] | undefined,
): DirectModelSelection {
  const selectableOptions = resolveAvailableRuntimeModels(allModels, agentPrefs);
  const selectableIds = selectableOptions.map((option) => option.model);
  const model = resolveEffectiveDefaultModel(selectableIds, agentPrefs?.defaultModel);
  const matchedOption = selectableOptions.find((option) => option.model === model);
  const configuredEffort = model ? agentPrefs?.modelReasoningEfforts?.[model] : undefined;
  const reasoningEffort = matchedOption
    ? resolveEffectiveReasoningEffort(
        matchedOption.supportedReasoningEfforts,
        matchedOption.defaultReasoningEffort,
        configuredEffort,
      )
    : "";
  return { runtime, model, reasoningEffort };
}

export function resolvePreferredRuntime(
  availability: Partial<Record<AgentRuntime, DirectRuntimeAvailability>>,
): AgentRuntime | undefined {
  for (const descriptor of AGENT_RUNTIMES) {
    if (availability[descriptor.id] === "available") {
      return descriptor.id;
    }
  }
  return undefined;
}

/**
 * Formats a `system_notice` timeline strip strictly from `directMeta` and `content`.
 * Intentionally does NOT inspect `senderName` because pre-switch notices persisted by
 * `PATCH /direct/selection` may temporarily reference the previous member ID for FK integrity.
 */
export function formatDirectSwitchNotice(
  meta: DirectMessageMeta | null | undefined,
  fallbackContent: string,
  t: (key: string, params?: Record<string, string>) => string,
): string {
  if (meta?.noticeKind === "agent_switched" && meta.runtime) {
    const runtimeLabel = runtimeDisplayName(meta.runtime, t);
    const model = meta.model?.trim();
    return model
      ? t("direct.switchedWithModel", { runtime: runtimeLabel, model })
      : t("direct.switchedWithoutModel", { runtime: runtimeLabel });
  }
  return fallbackContent;
}

export function stepIconName(kind: DirectStepKind): AppIconName {
  switch (kind) {
    case "reasoning":
      return "brain";
    case "command":
      return "terminal";
    case "file_change":
      return "file-diff";
    case "mcp":
      return "plug";
    case "web_search":
      return "globe";
    case "plan":
      return "list-checks";
    case "tool":
    default:
      return "wrench";
  }
}

export function stepStatusTone(status: DirectStepStatus): "muted" | "success" | "danger" {
  switch (status) {
    case "completed":
      return "success";
    case "failed":
      return "danger";
    case "running":
    default:
      return "muted";
  }
}
