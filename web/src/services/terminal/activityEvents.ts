export type TerminalStreamProtocol = "events" | "ansi";

export type ConfluaMcpCategory =
  | "message"
  | "task"
  | "member"
  | "channel"
  | "room"
  | "context"
  | "queue"
  | "capability"
  | "preferences"
  | "other";

export type ConfluaMcpSummaryFieldValue = string | number | boolean;

export type ConfluaMcpSummary = {
  tool: string;
  category: ConfluaMcpCategory;
  actionKey: string;
  fields: Record<string, ConfluaMcpSummaryFieldValue>;
};

export type ActivityStepKind = "command" | "file_change" | "mcp" | "tool" | "web_search";

export type ActivityFileAction = "add" | "update" | "delete" | "rename" | "other";

export type ActivityFileChange = {
  path: string;
  action: ActivityFileAction;
  diff?: string;
};

export type ActivityPlanStatus = "pending" | "in_progress" | "completed";

export type ActivityPlanEntry = {
  text: string;
  status: ActivityPlanStatus;
};

export type ActivityTurnStatus = "completed" | "cancelled" | "failed";

export type ActivityStepFinishedStatus = "completed" | "failed";

export type ActivityStepOutputStream = "output" | "progress";

export type TerminalActivityEventBase = {
  seq: number;
  ts: string;
};

export type TurnStartedEvent = TerminalActivityEventBase & {
  type: "turn_started";
  turnId: string;
  prompt?: string;
  hasImages?: boolean;
};

export type TurnFinishedEvent = TerminalActivityEventBase & {
  type: "turn_finished";
  turnId: string;
  status: ActivityTurnStatus;
  error?: string;
  durationMs?: number;
};

export type ReasoningDeltaEvent = TerminalActivityEventBase & {
  type: "reasoning_delta";
  turnId: string;
  itemId: string;
  delta: string;
};

export type ReasoningCompletedEvent = TerminalActivityEventBase & {
  type: "reasoning_completed";
  turnId: string;
  itemId: string;
  text?: string;
};

export type StepStartedEvent = TerminalActivityEventBase & {
  type: "step_started";
  turnId: string;
  itemId: string;
  kind: ActivityStepKind;
  title: string;
  server?: string;
  tool?: string;
  input?: unknown;
  confluaSummary?: ConfluaMcpSummary;
};

export type StepOutputDeltaEvent = TerminalActivityEventBase & {
  type: "step_output_delta";
  turnId: string;
  itemId: string;
  stream: ActivityStepOutputStream;
  delta: string;
  truncated?: boolean;
};

export type StepFinishedEvent = TerminalActivityEventBase & {
  type: "step_finished";
  turnId: string;
  itemId: string;
  kind: ActivityStepKind;
  status: ActivityStepFinishedStatus;
  title?: string;
  exitCode?: number;
  durationMs?: number;
  output?: string;
  truncated?: boolean;
  error?: string;
  files?: ActivityFileChange[];
  confluaSummary?: ConfluaMcpSummary;
};

export type PlanUpdatedEvent = TerminalActivityEventBase & {
  type: "plan_updated";
  turnId: string;
  entries: ActivityPlanEntry[];
};

export type AssistantDeltaEvent = TerminalActivityEventBase & {
  type: "assistant_delta";
  turnId: string;
  itemId: string;
  delta: string;
};

export type AssistantCompletedEvent = TerminalActivityEventBase & {
  type: "assistant_completed";
  turnId: string;
  itemId: string;
  text?: string;
};

export type ActivityErrorEvent = TerminalActivityEventBase & {
  type: "error";
  turnId?: string;
  message: string;
  willRetry?: boolean;
};

export type TerminalActivityEvent =
  | TurnStartedEvent
  | TurnFinishedEvent
  | ReasoningDeltaEvent
  | ReasoningCompletedEvent
  | StepStartedEvent
  | StepOutputDeltaEvent
  | StepFinishedEvent
  | PlanUpdatedEvent
  | AssistantDeltaEvent
  | AssistantCompletedEvent
  | ActivityErrorEvent;

const CONFLUA_MCP_CATEGORIES = new Set<ConfluaMcpCategory>([
  "message",
  "task",
  "member",
  "channel",
  "room",
  "context",
  "queue",
  "capability",
  "preferences",
  "other",
]);

const ACTIVITY_STEP_KINDS = new Set<ActivityStepKind>([
  "command",
  "file_change",
  "mcp",
  "tool",
  "web_search",
]);

const ACTIVITY_FILE_ACTIONS = new Set<ActivityFileAction>([
  "add",
  "update",
  "delete",
  "rename",
  "other",
]);

const ACTIVITY_PLAN_STATUSES = new Set<ActivityPlanStatus>(["pending", "in_progress", "completed"]);

const ACTIVITY_TURN_STATUSES = new Set<ActivityTurnStatus>(["completed", "cancelled", "failed"]);

const ACTIVITY_STEP_FINISHED_STATUSES = new Set<ActivityStepFinishedStatus>([
  "completed",
  "failed",
]);

const ACTIVITY_STEP_OUTPUT_STREAMS = new Set<ActivityStepOutputStream>(["output", "progress"]);

function isRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === "object" && !Array.isArray(value);
}

function optionalString(value: unknown): string | undefined {
  return typeof value === "string" ? value : undefined;
}

function optionalFiniteNumber(value: unknown): number | undefined {
  return typeof value === "number" && Number.isFinite(value) ? value : undefined;
}

function optionalBoolean(value: unknown): boolean | undefined {
  return typeof value === "boolean" ? value : undefined;
}

export function isTerminalStreamProtocol(value: unknown): value is TerminalStreamProtocol {
  return value === "events" || value === "ansi";
}

export function isActivityStepKind(value: unknown): value is ActivityStepKind {
  return typeof value === "string" && ACTIVITY_STEP_KINDS.has(value as ActivityStepKind);
}

export function parseConfluaMcpSummary(value: unknown): ConfluaMcpSummary | undefined {
  if (!isRecord(value)) {
    return undefined;
  }
  if (typeof value.tool !== "string" || !value.tool.trim()) {
    return undefined;
  }
  if (typeof value.actionKey !== "string" || !value.actionKey.trim()) {
    return undefined;
  }
  const category: ConfluaMcpCategory =
    typeof value.category === "string" &&
    CONFLUA_MCP_CATEGORIES.has(value.category as ConfluaMcpCategory)
      ? (value.category as ConfluaMcpCategory)
      : "other";
  const fields: Record<string, ConfluaMcpSummaryFieldValue> = {};
  if (isRecord(value.fields)) {
    for (const [key, fieldValue] of Object.entries(value.fields)) {
      if (
        typeof fieldValue === "string" ||
        typeof fieldValue === "boolean" ||
        (typeof fieldValue === "number" && Number.isFinite(fieldValue))
      ) {
        fields[key] = fieldValue;
      }
    }
  }
  return {
    tool: value.tool,
    category,
    actionKey: value.actionKey,
    fields,
  };
}

function parseFileChanges(value: unknown): ActivityFileChange[] | undefined {
  if (!Array.isArray(value)) {
    return undefined;
  }
  const parsed: ActivityFileChange[] = [];
  for (const entry of value) {
    if (!isRecord(entry) || typeof entry.path !== "string") {
      continue;
    }
    const action: ActivityFileAction =
      typeof entry.action === "string" &&
      ACTIVITY_FILE_ACTIONS.has(entry.action as ActivityFileAction)
        ? (entry.action as ActivityFileAction)
        : "other";
    const diff = optionalString(entry.diff);
    parsed.push({
      path: entry.path,
      action,
      ...(diff !== undefined ? { diff } : {}),
    });
  }
  return parsed;
}

function parsePlanEntries(value: unknown): ActivityPlanEntry[] | undefined {
  if (!Array.isArray(value)) {
    return undefined;
  }
  const parsed: ActivityPlanEntry[] = [];
  for (const entry of value) {
    if (!isRecord(entry) || typeof entry.text !== "string") {
      continue;
    }
    if (
      typeof entry.status !== "string" ||
      !ACTIVITY_PLAN_STATUSES.has(entry.status as ActivityPlanStatus)
    ) {
      continue;
    }
    parsed.push({
      text: entry.text,
      status: entry.status as ActivityPlanStatus,
    });
  }
  return parsed;
}

export function parseTerminalActivityEvent(value: unknown): TerminalActivityEvent | undefined {
  if (!isRecord(value)) {
    return undefined;
  }
  if (typeof value.seq !== "number" || !Number.isFinite(value.seq)) {
    return undefined;
  }
  if (typeof value.ts !== "string") {
    return undefined;
  }
  if (typeof value.type !== "string") {
    return undefined;
  }

  const base: TerminalActivityEventBase = {
    seq: value.seq,
    ts: value.ts,
  };

  switch (value.type) {
    case "turn_started": {
      if (typeof value.turnId !== "string" || !value.turnId) {
        return undefined;
      }
      const prompt = optionalString(value.prompt);
      const hasImages = optionalBoolean(value.hasImages);
      return {
        ...base,
        type: "turn_started",
        turnId: value.turnId,
        ...(prompt !== undefined ? { prompt } : {}),
        ...(hasImages !== undefined ? { hasImages } : {}),
      };
    }

    case "turn_finished": {
      if (typeof value.turnId !== "string" || !value.turnId) {
        return undefined;
      }
      if (
        typeof value.status !== "string" ||
        !ACTIVITY_TURN_STATUSES.has(value.status as ActivityTurnStatus)
      ) {
        return undefined;
      }
      const error = optionalString(value.error);
      const durationMs = optionalFiniteNumber(value.durationMs);
      return {
        ...base,
        type: "turn_finished",
        turnId: value.turnId,
        status: value.status as ActivityTurnStatus,
        ...(error !== undefined ? { error } : {}),
        ...(durationMs !== undefined ? { durationMs } : {}),
      };
    }

    case "reasoning_delta": {
      if (
        typeof value.turnId !== "string" ||
        !value.turnId ||
        typeof value.itemId !== "string" ||
        !value.itemId ||
        typeof value.delta !== "string"
      ) {
        return undefined;
      }
      return {
        ...base,
        type: "reasoning_delta",
        turnId: value.turnId,
        itemId: value.itemId,
        delta: value.delta,
      };
    }

    case "reasoning_completed": {
      if (
        typeof value.turnId !== "string" ||
        !value.turnId ||
        typeof value.itemId !== "string" ||
        !value.itemId
      ) {
        return undefined;
      }
      const text = optionalString(value.text);
      return {
        ...base,
        type: "reasoning_completed",
        turnId: value.turnId,
        itemId: value.itemId,
        ...(text !== undefined ? { text } : {}),
      };
    }

    case "step_started": {
      if (
        typeof value.turnId !== "string" ||
        !value.turnId ||
        typeof value.itemId !== "string" ||
        !value.itemId ||
        !isActivityStepKind(value.kind) ||
        typeof value.title !== "string"
      ) {
        return undefined;
      }
      const server = optionalString(value.server);
      const tool = optionalString(value.tool);
      const confluaSummary = parseConfluaMcpSummary(value.confluaSummary);
      return {
        ...base,
        type: "step_started",
        turnId: value.turnId,
        itemId: value.itemId,
        kind: value.kind,
        title: value.title,
        ...(server !== undefined ? { server } : {}),
        ...(tool !== undefined ? { tool } : {}),
        ...(value.input !== undefined && value.input !== null ? { input: value.input } : {}),
        ...(confluaSummary ? { confluaSummary } : {}),
      };
    }

    case "step_output_delta": {
      if (
        typeof value.turnId !== "string" ||
        !value.turnId ||
        typeof value.itemId !== "string" ||
        !value.itemId ||
        typeof value.stream !== "string" ||
        !ACTIVITY_STEP_OUTPUT_STREAMS.has(value.stream as ActivityStepOutputStream) ||
        typeof value.delta !== "string"
      ) {
        return undefined;
      }
      const truncated = optionalBoolean(value.truncated);
      return {
        ...base,
        type: "step_output_delta",
        turnId: value.turnId,
        itemId: value.itemId,
        stream: value.stream as ActivityStepOutputStream,
        delta: value.delta,
        ...(truncated !== undefined ? { truncated } : {}),
      };
    }

    case "step_finished": {
      if (
        typeof value.turnId !== "string" ||
        !value.turnId ||
        typeof value.itemId !== "string" ||
        !value.itemId ||
        !isActivityStepKind(value.kind) ||
        typeof value.status !== "string" ||
        !ACTIVITY_STEP_FINISHED_STATUSES.has(value.status as ActivityStepFinishedStatus)
      ) {
        return undefined;
      }
      const title = optionalString(value.title);
      const exitCode = optionalFiniteNumber(value.exitCode);
      const durationMs = optionalFiniteNumber(value.durationMs);
      const output = optionalString(value.output);
      const truncated = optionalBoolean(value.truncated);
      const error = optionalString(value.error);
      const files = parseFileChanges(value.files);
      const confluaSummary = parseConfluaMcpSummary(value.confluaSummary);
      return {
        ...base,
        type: "step_finished",
        turnId: value.turnId,
        itemId: value.itemId,
        kind: value.kind,
        status: value.status as ActivityStepFinishedStatus,
        ...(title !== undefined ? { title } : {}),
        ...(exitCode !== undefined ? { exitCode } : {}),
        ...(durationMs !== undefined ? { durationMs } : {}),
        ...(output !== undefined ? { output } : {}),
        ...(truncated !== undefined ? { truncated } : {}),
        ...(error !== undefined ? { error } : {}),
        ...(files !== undefined ? { files } : {}),
        ...(confluaSummary ? { confluaSummary } : {}),
      };
    }

    case "plan_updated": {
      if (typeof value.turnId !== "string" || !value.turnId) {
        return undefined;
      }
      const entries = parsePlanEntries(value.entries);
      if (!entries) {
        return undefined;
      }
      return {
        ...base,
        type: "plan_updated",
        turnId: value.turnId,
        entries,
      };
    }

    case "assistant_delta": {
      if (
        typeof value.turnId !== "string" ||
        !value.turnId ||
        typeof value.itemId !== "string" ||
        !value.itemId ||
        typeof value.delta !== "string"
      ) {
        return undefined;
      }
      return {
        ...base,
        type: "assistant_delta",
        turnId: value.turnId,
        itemId: value.itemId,
        delta: value.delta,
      };
    }

    case "assistant_completed": {
      if (
        typeof value.turnId !== "string" ||
        !value.turnId ||
        typeof value.itemId !== "string" ||
        !value.itemId
      ) {
        return undefined;
      }
      const text = optionalString(value.text);
      return {
        ...base,
        type: "assistant_completed",
        turnId: value.turnId,
        itemId: value.itemId,
        ...(text !== undefined ? { text } : {}),
      };
    }

    case "error": {
      if (typeof value.message !== "string") {
        return undefined;
      }
      const turnId = optionalString(value.turnId);
      const willRetry = optionalBoolean(value.willRetry);
      return {
        ...base,
        type: "error",
        ...(turnId ? { turnId } : {}),
        message: value.message,
        ...(willRetry !== undefined ? { willRetry } : {}),
      };
    }

    default:
      return undefined;
  }
}

export function parseTerminalActivityEvents(value: unknown): TerminalActivityEvent[] {
  if (!Array.isArray(value)) {
    return [];
  }
  const parsed: TerminalActivityEvent[] = [];
  for (const item of value) {
    const event = parseTerminalActivityEvent(item);
    if (event) {
      parsed.push(event);
    }
  }
  return parsed;
}
