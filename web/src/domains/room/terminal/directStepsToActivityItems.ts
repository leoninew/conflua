import type {
  ActivityItem,
  ActivityPlanItem,
  ActivityReasoningItem,
  ActivityStepItem,
} from "@/services/memberTerminal";
import type { DirectStepSummary } from "@/services/roomApi";

export function formatStepDuration(ms: number | null | undefined): string {
  if (ms === undefined || ms === null || !Number.isFinite(ms) || ms < 0) {
    return "";
  }
  if (ms < 1000) {
    return `${Math.round(ms)}ms`;
  }
  return `${(ms / 1000).toFixed(1)}s`;
}

export function directStepsToActivityItems(
  steps: readonly DirectStepSummary[],
  turnId?: string | null,
): ActivityItem[] {
  const resolvedTurnId = turnId?.trim() || "direct";
  const items: ActivityItem[] = [];

  for (let index = 0; index < steps.length; index += 1) {
    const step = steps[index]!;
    const id = step.itemId || `${resolvedTurnId}-step-${index}`;

    if (step.kind === "reasoning") {
      const reasoning: ActivityReasoningItem = {
        id,
        kind: "reasoning",
        turnId: resolvedTurnId,
        itemId: step.itemId || id,
        status: step.status === "running" ? "running" : "completed",
        text: step.detail ?? "",
        startedAt: "",
        updatedAt: "",
      };
      items.push(reasoning);
      continue;
    }

    if (step.kind === "plan") {
      const plan: ActivityPlanItem = {
        id,
        kind: "plan",
        turnId: resolvedTurnId,
        entries: step.planEntries ? [...step.planEntries] : [],
        startedAt: "",
        updatedAt: "",
      };
      items.push(plan);
      continue;
    }

    const stepItem: ActivityStepItem = {
      id,
      kind: "step",
      turnId: resolvedTurnId,
      itemId: step.itemId || id,
      stepKind: step.kind,
      title: step.title,
      status: step.status,
      output: step.detail ?? "",
      progressLines: [],
      truncated: false,
      files: [],
      startedAt: "",
      updatedAt: "",
    };
    if (step.error) {
      stepItem.error = step.error;
    }
    if (
      step.durationMs !== undefined &&
      step.durationMs !== null &&
      Number.isFinite(step.durationMs)
    ) {
      stepItem.durationMs = step.durationMs;
    }
    if (step.exitCode !== undefined && step.exitCode !== null) {
      stepItem.exitCode = step.exitCode;
    }
    if (step.confluaSummary) {
      stepItem.confluaSummary = step.confluaSummary;
    }
    items.push(stepItem);
  }

  return items;
}

export function defaultInlineActivityItemExpanded(item: ActivityItem): boolean {
  if (item.kind === "reasoning" || item.kind === "plan") {
    return true;
  }
  if (item.kind === "step" && (item.status === "running" || item.status === "failed")) {
    return true;
  }
  return false;
}
