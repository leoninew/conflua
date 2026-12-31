import type {
  ActivityFileChange,
  ActivityPlanEntry,
  ActivityStepKind,
  ConfluaMcpSummary,
  TerminalActivityEvent,
} from "@/services/terminal/activityEvents";
import { formatJsonDetail } from "@/services/terminal/confluaMcpSummary";

export type ActivityViewMode = "activity" | "raw";
export type ActivityFilterMode = "all" | "concise";
export type ActivityBulkExpandState = "default" | "expanded" | "collapsed";

export type ActivityTurnLifecycle = "running" | "completed" | "cancelled" | "failed";
export type ActivityItemLifecycle = "running" | "completed" | "failed";

export type ActivityReasoningItem = {
  id: string;
  kind: "reasoning";
  turnId: string;
  itemId: string;
  status: "running" | "completed";
  text: string;
  startedAt: string;
  updatedAt: string;
  completedAt?: string;
};

export type ActivityStepItem = {
  id: string;
  kind: "step";
  turnId: string;
  itemId: string;
  stepKind: ActivityStepKind;
  title: string;
  status: ActivityItemLifecycle;
  server?: string;
  tool?: string;
  input?: unknown;
  output: string;
  progressLines: string[];
  truncated: boolean;
  exitCode?: number;
  durationMs?: number;
  error?: string;
  files: ActivityFileChange[];
  confluaSummary?: ConfluaMcpSummary;
  startedAt: string;
  updatedAt: string;
  completedAt?: string;
};

export type ActivityPlanItem = {
  id: string;
  kind: "plan";
  turnId: string;
  entries: ActivityPlanEntry[];
  startedAt: string;
  updatedAt: string;
};

export type ActivityAssistantItem = {
  id: string;
  kind: "assistant";
  turnId: string;
  itemId: string;
  status: "running" | "completed";
  text: string;
  startedAt: string;
  updatedAt: string;
  completedAt?: string;
};

export type ActivityErrorItem = {
  id: string;
  kind: "error";
  turnId: string;
  message: string;
  willRetry?: boolean;
  ts: string;
};

export type ActivityItem =
  | ActivityReasoningItem
  | ActivityStepItem
  | ActivityPlanItem
  | ActivityAssistantItem
  | ActivityErrorItem;

export type ActivityTurn = {
  turnId: string;
  implicit: boolean;
  prompt?: string;
  hasImages: boolean;
  status: ActivityTurnLifecycle;
  error?: string;
  durationMs?: number;
  startedAt: string;
  updatedAt: string;
  completedAt?: string;
  items: ActivityItem[];
};

export type ActivityStreamState = {
  turns: ActivityTurn[];
  lastSeq: number;
};

export type ActivityActiveOperation = {
  id: string;
  turnId: string;
  kind: "reasoning" | ActivityStepKind;
  label: string;
  startedAt: string;
  startedAtMs: number;
  confluaSummary?: ConfluaMcpSummary;
};

export const MAX_ACTIVITY_TURNS = 80;
export const MAX_STEP_OUTPUT_CHARS = 128 * 1024;
export const MAX_STEP_PROGRESS_LINES = 200;
export const MAX_STREAM_TEXT_CHARS = 256 * 1024;

const CONFLUA_KEY_TOOLS = new Set(["message_publish", "task_create", "task_update", "task_delete"]);

const CONFLUA_READ_TOOLS = new Set([
  "message_list",
  "message_get",
  "message_publication_get",
  "member_context",
  "member_catalog",
  "member_tree",
  "task_list",
  "task_get",
]);

export function createEmptyActivityStreamState(): ActivityStreamState {
  return {
    turns: [],
    lastSeq: 0,
  };
}

function reasoningKey(turnId: string, itemId: string): string {
  return `${turnId}:reasoning:${itemId}`;
}

function stepKey(turnId: string, itemId: string): string {
  return `${turnId}:step:${itemId}`;
}

function planKey(turnId: string): string {
  return `${turnId}:plan`;
}

function assistantKey(turnId: string, itemId: string): string {
  return `${turnId}:assistant:${itemId}`;
}

function errorKey(turnId: string, seq: number): string {
  return `${turnId}:error:${seq}`;
}

function parseTimestampMs(ts: string): number {
  const parsed = Date.parse(ts);
  return Number.isFinite(parsed) ? parsed : 0;
}

function mergeConfluaSummary(
  previous: ConfluaMcpSummary | undefined,
  incoming: ConfluaMcpSummary | undefined,
): ConfluaMcpSummary | undefined {
  if (!incoming) {
    return previous;
  }
  if (!previous || previous.tool !== incoming.tool) {
    return incoming;
  }
  return {
    ...previous,
    ...incoming,
    fields: {
      ...previous.fields,
      ...incoming.fields,
    },
  };
}

function trimTailText(text: string, maxChars: number): { text: string; truncated: boolean } {
  if (text.length <= maxChars) {
    return { text, truncated: false };
  }
  return { text: text.slice(text.length - maxChars), truncated: true };
}

function appendProgressLine(
  lines: readonly string[],
  nextLine: string,
): { progressLines: string[]; truncated: boolean } {
  const combined = [...lines, nextLine];
  if (combined.length <= MAX_STEP_PROGRESS_LINES) {
    return { progressLines: combined, truncated: false };
  }
  return {
    progressLines: combined.slice(combined.length - MAX_STEP_PROGRESS_LINES),
    truncated: true,
  };
}

function ensureTurnIndex(
  turns: ActivityTurn[],
  turnId: string,
  ts: string,
  implicit: boolean,
): { turns: ActivityTurn[]; index: number } {
  const existingIndex = turns.findIndex((turn) => turn.turnId === turnId);
  if (existingIndex >= 0) {
    return { turns: turns.slice(), index: existingIndex };
  }
  const nextTurn: ActivityTurn = {
    turnId,
    implicit,
    hasImages: false,
    status: "running",
    startedAt: ts,
    updatedAt: ts,
    items: [],
  };
  const appended = [...turns, nextTurn];
  const trimmed =
    appended.length > MAX_ACTIVITY_TURNS
      ? appended.slice(appended.length - MAX_ACTIVITY_TURNS)
      : appended;
  return {
    turns: trimmed,
    index: trimmed.length - 1,
  };
}

function updateTurnAt(
  turns: ActivityTurn[],
  index: number,
  updater: (turn: ActivityTurn) => ActivityTurn,
): ActivityTurn[] {
  const next = turns.slice();
  next[index] = updater(turns[index]);
  return next;
}

function fallbackStepTitle(
  itemId: string,
  confluaSummary?: ConfluaMcpSummary,
  files?: ActivityFileChange[],
): string {
  if (confluaSummary?.tool) {
    return confluaSummary.tool;
  }
  if (files && files.length > 0) {
    return files[0].path;
  }
  return itemId;
}

function mergeStepOutput(existingOutput: string, finishedOutput: string | undefined): string {
  if (finishedOutput === undefined || finishedOutput.length === 0) {
    return existingOutput;
  }
  if (existingOutput.length === 0) {
    return finishedOutput;
  }
  return finishedOutput.length >= existingOutput.length ? finishedOutput : existingOutput;
}

export function reduceActivityEvent(
  state: ActivityStreamState,
  event: TerminalActivityEvent,
): ActivityStreamState {
  if (event.seq <= state.lastSeq) {
    return state;
  }

  switch (event.type) {
    case "turn_started": {
      const { turns, index } = ensureTurnIndex(state.turns, event.turnId, event.ts, false);
      const nextTurns = updateTurnAt(turns, index, (turn) => ({
        ...turn,
        implicit: false,
        prompt: !turn.prompt && event.prompt !== undefined ? event.prompt : turn.prompt,
        hasImages: turn.hasImages || Boolean(event.hasImages),
        updatedAt: event.ts,
      }));
      return { turns: nextTurns, lastSeq: event.seq };
    }

    case "turn_finished": {
      const { turns, index } = ensureTurnIndex(state.turns, event.turnId, event.ts, true);
      const nextTurns = updateTurnAt(turns, index, (turn) => {
        const closedItems = turn.items.map((item): ActivityItem => {
          if (item.kind === "reasoning" && item.status === "running") {
            return {
              ...item,
              status: "completed",
              updatedAt: event.ts,
              completedAt: event.ts,
            };
          }
          if (item.kind === "assistant" && item.status === "running") {
            return {
              ...item,
              status: "completed",
              updatedAt: event.ts,
              completedAt: event.ts,
            };
          }
          if (item.kind === "step" && item.status === "running") {
            return {
              ...item,
              status: event.status === "completed" ? "completed" : "failed",
              updatedAt: event.ts,
              completedAt: event.ts,
            };
          }
          return item;
        });

        return {
          ...turn,
          status: event.status,
          error: event.error ?? turn.error,
          durationMs: event.durationMs ?? turn.durationMs,
          updatedAt: event.ts,
          completedAt: event.ts,
          items: closedItems,
        };
      });
      return { turns: nextTurns, lastSeq: event.seq };
    }

    case "reasoning_delta": {
      const { turns, index } = ensureTurnIndex(state.turns, event.turnId, event.ts, true);
      const id = reasoningKey(event.turnId, event.itemId);
      const nextTurns = updateTurnAt(turns, index, (turn) => {
        const itemIndex = turn.items.findIndex(
          (item) => item.kind === "reasoning" && item.id === id,
        );
        const nextItems = turn.items.slice();
        if (itemIndex >= 0) {
          const existing = nextItems[itemIndex] as ActivityReasoningItem;
          nextItems[itemIndex] = {
            ...existing,
            text: trimTailText(existing.text + event.delta, MAX_STREAM_TEXT_CHARS).text,
            updatedAt: event.ts,
          };
        } else {
          nextItems.push({
            id,
            kind: "reasoning",
            turnId: event.turnId,
            itemId: event.itemId,
            status: "running",
            text: trimTailText(event.delta, MAX_STREAM_TEXT_CHARS).text,
            startedAt: event.ts,
            updatedAt: event.ts,
          });
        }
        return { ...turn, updatedAt: event.ts, items: nextItems };
      });
      return { turns: nextTurns, lastSeq: event.seq };
    }

    case "reasoning_completed": {
      const { turns, index } = ensureTurnIndex(state.turns, event.turnId, event.ts, true);
      const id = reasoningKey(event.turnId, event.itemId);
      const nextTurns = updateTurnAt(turns, index, (turn) => {
        const itemIndex = turn.items.findIndex(
          (item) => item.kind === "reasoning" && item.id === id,
        );
        const nextItems = turn.items.slice();
        if (itemIndex >= 0) {
          const existing = nextItems[itemIndex] as ActivityReasoningItem;
          nextItems[itemIndex] = {
            ...existing,
            status: "completed",
            text: existing.text.length > 0 ? existing.text : (event.text ?? ""),
            updatedAt: event.ts,
            completedAt: event.ts,
          };
        } else if (event.text && event.text.length > 0) {
          nextItems.push({
            id,
            kind: "reasoning",
            turnId: event.turnId,
            itemId: event.itemId,
            status: "completed",
            text: event.text,
            startedAt: event.ts,
            updatedAt: event.ts,
            completedAt: event.ts,
          });
        }
        return { ...turn, updatedAt: event.ts, items: nextItems };
      });
      return { turns: nextTurns, lastSeq: event.seq };
    }

    case "step_started": {
      const { turns, index } = ensureTurnIndex(state.turns, event.turnId, event.ts, true);
      const id = stepKey(event.turnId, event.itemId);
      const nextTurns = updateTurnAt(turns, index, (turn) => {
        const itemIndex = turn.items.findIndex((item) => item.kind === "step" && item.id === id);
        const nextItems = turn.items.slice();
        if (itemIndex >= 0) {
          const existing = nextItems[itemIndex] as ActivityStepItem;
          nextItems[itemIndex] = {
            ...existing,
            stepKind: event.kind,
            title: event.title || existing.title,
            server: event.server ?? existing.server,
            tool: event.tool ?? existing.tool,
            input: event.input !== undefined ? event.input : existing.input,
            confluaSummary: mergeConfluaSummary(existing.confluaSummary, event.confluaSummary),
            updatedAt: event.ts,
          };
        } else {
          nextItems.push({
            id,
            kind: "step",
            turnId: event.turnId,
            itemId: event.itemId,
            stepKind: event.kind,
            title: event.title,
            status: "running",
            server: event.server,
            tool: event.tool,
            input: event.input,
            output: "",
            progressLines: [],
            truncated: false,
            files: [],
            confluaSummary: event.confluaSummary,
            startedAt: event.ts,
            updatedAt: event.ts,
          });
        }
        return { ...turn, updatedAt: event.ts, items: nextItems };
      });
      return { turns: nextTurns, lastSeq: event.seq };
    }

    case "step_output_delta": {
      const { turns, index } = ensureTurnIndex(state.turns, event.turnId, event.ts, true);
      const id = stepKey(event.turnId, event.itemId);
      const nextTurns = updateTurnAt(turns, index, (turn) => {
        const itemIndex = turn.items.findIndex((item) => item.kind === "step" && item.id === id);
        const nextItems = turn.items.slice();
        const existing: ActivityStepItem =
          itemIndex >= 0
            ? (nextItems[itemIndex] as ActivityStepItem)
            : {
                id,
                kind: "step",
                turnId: event.turnId,
                itemId: event.itemId,
                stepKind: "tool",
                title: event.itemId,
                status: "running",
                output: "",
                progressLines: [],
                truncated: false,
                files: [],
                startedAt: event.ts,
                updatedAt: event.ts,
              };

        let updated: ActivityStepItem;
        if (event.stream === "progress") {
          const trimmedLine = event.delta.trim();
          const progressUpdate = trimmedLine
            ? appendProgressLine(existing.progressLines, trimmedLine)
            : { progressLines: existing.progressLines, truncated: false };
          updated = {
            ...existing,
            progressLines: progressUpdate.progressLines,
            truncated: existing.truncated || Boolean(event.truncated) || progressUpdate.truncated,
            updatedAt: event.ts,
          };
        } else {
          const outputUpdate = trimTailText(existing.output + event.delta, MAX_STEP_OUTPUT_CHARS);
          updated = {
            ...existing,
            output: outputUpdate.text,
            truncated: existing.truncated || Boolean(event.truncated) || outputUpdate.truncated,
            updatedAt: event.ts,
          };
        }

        if (itemIndex >= 0) {
          nextItems[itemIndex] = updated;
        } else {
          nextItems.push(updated);
        }
        return { ...turn, updatedAt: event.ts, items: nextItems };
      });
      return { turns: nextTurns, lastSeq: event.seq };
    }

    case "step_finished": {
      const { turns, index } = ensureTurnIndex(state.turns, event.turnId, event.ts, true);
      const id = stepKey(event.turnId, event.itemId);
      const nextTurns = updateTurnAt(turns, index, (turn) => {
        const itemIndex = turn.items.findIndex((item) => item.kind === "step" && item.id === id);
        const nextItems = turn.items.slice();
        const existing: ActivityStepItem | undefined =
          itemIndex >= 0 ? (nextItems[itemIndex] as ActivityStepItem) : undefined;

        const mergedOutput = trimTailText(
          mergeStepOutput(existing?.output ?? "", event.output),
          MAX_STEP_OUTPUT_CHARS,
        );
        const merged: ActivityStepItem = {
          id,
          kind: "step",
          turnId: event.turnId,
          itemId: event.itemId,
          stepKind: event.kind,
          title:
            existing?.title ||
            event.title ||
            fallbackStepTitle(event.itemId, event.confluaSummary, event.files),
          status: event.status,
          server: existing?.server,
          tool: existing?.tool ?? event.confluaSummary?.tool,
          input: existing?.input,
          output: mergedOutput.text,
          progressLines: existing?.progressLines ?? [],
          truncated:
            Boolean(existing?.truncated) || Boolean(event.truncated) || mergedOutput.truncated,
          exitCode: event.exitCode ?? existing?.exitCode,
          durationMs: event.durationMs ?? existing?.durationMs,
          error: event.error ?? existing?.error,
          files: event.files && event.files.length > 0 ? event.files : (existing?.files ?? []),
          confluaSummary: mergeConfluaSummary(existing?.confluaSummary, event.confluaSummary),
          startedAt: existing?.startedAt ?? event.ts,
          updatedAt: event.ts,
          completedAt: event.ts,
        };

        if (itemIndex >= 0) {
          nextItems[itemIndex] = merged;
        } else {
          nextItems.push(merged);
        }
        return { ...turn, updatedAt: event.ts, items: nextItems };
      });
      return { turns: nextTurns, lastSeq: event.seq };
    }

    case "plan_updated": {
      const { turns, index } = ensureTurnIndex(state.turns, event.turnId, event.ts, true);
      const id = planKey(event.turnId);
      const nextTurns = updateTurnAt(turns, index, (turn) => {
        const itemIndex = turn.items.findIndex((item) => item.kind === "plan");
        const nextItems = turn.items.slice();
        if (itemIndex >= 0) {
          const existing = nextItems[itemIndex] as ActivityPlanItem;
          nextItems[itemIndex] = {
            ...existing,
            entries: event.entries.map((entry) => ({ ...entry })),
            updatedAt: event.ts,
          };
        } else {
          nextItems.push({
            id,
            kind: "plan",
            turnId: event.turnId,
            entries: event.entries.map((entry) => ({ ...entry })),
            startedAt: event.ts,
            updatedAt: event.ts,
          });
        }
        return { ...turn, updatedAt: event.ts, items: nextItems };
      });
      return { turns: nextTurns, lastSeq: event.seq };
    }

    case "assistant_delta": {
      const { turns, index } = ensureTurnIndex(state.turns, event.turnId, event.ts, true);
      const id = assistantKey(event.turnId, event.itemId);
      const nextTurns = updateTurnAt(turns, index, (turn) => {
        const itemIndex = turn.items.findIndex(
          (item) => item.kind === "assistant" && item.id === id,
        );
        const nextItems = turn.items.slice();
        if (itemIndex >= 0) {
          const existing = nextItems[itemIndex] as ActivityAssistantItem;
          nextItems[itemIndex] = {
            ...existing,
            text: trimTailText(existing.text + event.delta, MAX_STREAM_TEXT_CHARS).text,
            updatedAt: event.ts,
          };
        } else {
          nextItems.push({
            id,
            kind: "assistant",
            turnId: event.turnId,
            itemId: event.itemId,
            status: "running",
            text: trimTailText(event.delta, MAX_STREAM_TEXT_CHARS).text,
            startedAt: event.ts,
            updatedAt: event.ts,
          });
        }
        return { ...turn, updatedAt: event.ts, items: nextItems };
      });
      return { turns: nextTurns, lastSeq: event.seq };
    }

    case "assistant_completed": {
      const { turns, index } = ensureTurnIndex(state.turns, event.turnId, event.ts, true);
      const id = assistantKey(event.turnId, event.itemId);
      const nextTurns = updateTurnAt(turns, index, (turn) => {
        const itemIndex = turn.items.findIndex(
          (item) => item.kind === "assistant" && item.id === id,
        );
        const nextItems = turn.items.slice();
        if (itemIndex >= 0) {
          const existing = nextItems[itemIndex] as ActivityAssistantItem;
          nextItems[itemIndex] = {
            ...existing,
            status: "completed",
            text: existing.text.length > 0 ? existing.text : (event.text ?? ""),
            updatedAt: event.ts,
            completedAt: event.ts,
          };
        } else if (event.text && event.text.length > 0) {
          nextItems.push({
            id,
            kind: "assistant",
            turnId: event.turnId,
            itemId: event.itemId,
            status: "completed",
            text: event.text,
            startedAt: event.ts,
            updatedAt: event.ts,
            completedAt: event.ts,
          });
        }
        return { ...turn, updatedAt: event.ts, items: nextItems };
      });
      return { turns: nextTurns, lastSeq: event.seq };
    }

    case "error": {
      let targetTurnId = event.turnId;
      let createAsFailed = false;
      if (!targetTurnId) {
        const lastTurn = state.turns.at(-1);
        if (lastTurn && lastTurn.status === "running") {
          targetTurnId = lastTurn.turnId;
        } else {
          targetTurnId = `__system__:${event.seq}`;
          createAsFailed = !event.willRetry;
        }
      }
      const { turns, index } = ensureTurnIndex(state.turns, targetTurnId, event.ts, true);
      const errorItem: ActivityErrorItem = {
        id: errorKey(targetTurnId, event.seq),
        kind: "error",
        turnId: targetTurnId,
        message: event.message,
        ...(event.willRetry !== undefined ? { willRetry: event.willRetry } : {}),
        ts: event.ts,
      };
      const nextTurns = updateTurnAt(turns, index, (turn) => ({
        ...turn,
        status: createAsFailed ? "failed" : turn.status,
        updatedAt: event.ts,
        items: [...turn.items, errorItem],
      }));
      return { turns: nextTurns, lastSeq: event.seq };
    }
  }
}

export function applyActivityEvents(
  state: ActivityStreamState,
  events: readonly TerminalActivityEvent[],
): ActivityStreamState {
  let current = state;
  for (const event of events) {
    current = reduceActivityEvent(current, event);
  }
  return current;
}

export function isActivityItemCollapsible(item: ActivityItem): boolean {
  return item.kind === "reasoning" || item.kind === "step" || item.kind === "plan";
}

export function resolveDefaultExpanded(item: ActivityItem): boolean {
  switch (item.kind) {
    case "reasoning":
      return item.status === "running";
    case "step":
      return item.status === "failed";
    case "plan":
    case "assistant":
    case "error":
      return true;
  }
}

export function isActivityItemExpanded(
  item: ActivityItem,
  manualOverrides: ReadonlyMap<string, boolean>,
  bulkState: ActivityBulkExpandState = "default",
): boolean {
  const manual = manualOverrides.get(item.id);
  if (manual !== undefined) {
    return manual;
  }
  if (!isActivityItemCollapsible(item)) {
    return true;
  }
  if (bulkState === "expanded") {
    return true;
  }
  if (bulkState === "collapsed") {
    return false;
  }
  return resolveDefaultExpanded(item);
}

export function resolveActiveOperation(
  turns: readonly ActivityTurn[],
): ActivityActiveOperation | null {
  for (let turnIndex = turns.length - 1; turnIndex >= 0; turnIndex -= 1) {
    const turn = turns[turnIndex];
    if (turn.status !== "running") {
      continue;
    }
    for (let itemIndex = turn.items.length - 1; itemIndex >= 0; itemIndex -= 1) {
      const item = turn.items[itemIndex];
      if (item.kind === "step" && item.status === "running") {
        return {
          id: item.id,
          turnId: turn.turnId,
          kind: item.stepKind,
          label: item.title,
          startedAt: item.startedAt,
          startedAtMs: parseTimestampMs(item.startedAt),
          ...(item.confluaSummary ? { confluaSummary: item.confluaSummary } : {}),
        };
      }
      if (item.kind === "reasoning" && item.status === "running") {
        return {
          id: item.id,
          turnId: turn.turnId,
          kind: "reasoning",
          label: "",
          startedAt: item.startedAt,
          startedAtMs: parseTimestampMs(item.startedAt),
        };
      }
    }
  }
  return null;
}

export function isKeyConfluaStep(summary: ConfluaMcpSummary | undefined): boolean {
  if (!summary) {
    return false;
  }
  if (CONFLUA_KEY_TOOLS.has(summary.tool)) {
    return true;
  }
  if (CONFLUA_READ_TOOLS.has(summary.tool)) {
    return false;
  }
  return summary.category === "message" || summary.category === "task";
}

export function filterTurnItems(turn: ActivityTurn, mode: ActivityFilterMode): ActivityItem[] {
  if (mode === "all") {
    return turn.items;
  }
  return turn.items.filter((item) => {
    switch (item.kind) {
      case "assistant":
      case "plan":
      case "error":
        return true;
      case "reasoning":
        return item.status === "running";
      case "step":
        return (
          item.status === "running" ||
          item.status === "failed" ||
          isKeyConfluaStep(item.confluaSummary)
        );
    }
  });
}

function formatDurationMs(durationMs: number): string {
  if (durationMs < 1000) {
    return `${Math.round(durationMs)}ms`;
  }
  return `${(durationMs / 1000).toFixed(1)}s`;
}

function indentBlock(text: string, prefix: string): string {
  return text
    .split("\n")
    .map((line) => `${prefix}${line}`)
    .join("\n");
}

function formatStepRawLines(item: ActivityStepItem): string[] {
  const lines: string[] = [];
  const metaParts: string[] = [];
  if (item.server) {
    metaParts.push(`server=${item.server}`);
  }
  if (item.tool) {
    metaParts.push(`tool=${item.tool}`);
  }
  if (item.exitCode !== undefined) {
    metaParts.push(`exit=${item.exitCode}`);
  }
  if (item.durationMs !== undefined) {
    metaParts.push(`duration=${formatDurationMs(item.durationMs)}`);
  }
  const metaSuffix = metaParts.length > 0 ? ` (${metaParts.join(", ")})` : "";
  lines.push(
    `[${item.startedAt}] [step:${item.stepKind}:${item.status}] ${item.title}${metaSuffix}`,
  );

  if (item.input !== undefined) {
    const formattedInput = formatJsonDetail(item.input);
    if (formattedInput) {
      lines.push("  input:");
      lines.push(indentBlock(formattedInput, "    "));
    }
  }
  if (item.progressLines.length > 0) {
    lines.push("  progress:");
    for (const progressLine of item.progressLines) {
      lines.push(`    ${progressLine}`);
    }
  }
  if (item.output.length > 0) {
    lines.push(`  output${item.truncated ? " (truncated)" : ""}:`);
    lines.push(indentBlock(item.output, "    "));
  }
  for (const file of item.files) {
    lines.push(`  file [${file.action}] ${file.path}`);
    if (file.diff) {
      lines.push(indentBlock(file.diff, "    "));
    }
  }
  if (item.error) {
    lines.push(`  error: ${item.error}`);
  }
  return lines;
}

const formattedTurnRawCache = new WeakMap<ActivityTurn, string>();

function formatTurnAsRawLog(turn: ActivityTurn): string {
  const cached = formattedTurnRawCache.get(turn);
  if (cached !== undefined) {
    return cached;
  }
  const lines: string[] = [];
  const durationPart =
    turn.durationMs !== undefined ? `, ${formatDurationMs(turn.durationMs)}` : "";
  lines.push(`=== [${turn.startedAt}] TURN ${turn.turnId} (${turn.status}${durationPart}) ===`);
  if (turn.prompt) {
    lines.push(`[prompt] ${turn.prompt}`);
  }
  if (turn.hasImages) {
    lines.push("[attachments] images");
  }
  for (const item of turn.items) {
    switch (item.kind) {
      case "reasoning":
        lines.push(`[${item.startedAt}] [reasoning:${item.status}]`);
        if (item.text) {
          lines.push(item.text);
        }
        break;
      case "step":
        lines.push(...formatStepRawLines(item));
        break;
      case "plan":
        lines.push(`[${item.updatedAt}] [plan]`);
        for (const entry of item.entries) {
          const marker =
            entry.status === "completed" ? "x" : entry.status === "in_progress" ? "~" : " ";
          lines.push(`  [${marker}] ${entry.text}`);
        }
        break;
      case "assistant":
        lines.push(`[${item.startedAt}] [assistant:${item.status}]`);
        if (item.text) {
          lines.push(item.text);
        }
        break;
      case "error":
        lines.push(`[${item.ts}] [error${item.willRetry ? ":retry" : ""}] ${item.message}`);
        break;
    }
  }
  if (turn.error) {
    lines.push(`[${turn.completedAt ?? turn.updatedAt}] [turn_error] ${turn.error}`);
  }
  const formatted = lines.join("\n");
  formattedTurnRawCache.set(turn, formatted);
  return formatted;
}

export function formatTurnsAsRawLog(turns: readonly ActivityTurn[]): string {
  if (turns.length === 0) {
    return "";
  }
  return turns.map((turn) => formatTurnAsRawLog(turn)).join("\n\n");
}
