import { describe, expect, it } from "vitest";

import {
  applyActivityEvents,
  createEmptyActivityStreamState,
  filterTurnItems,
  formatTurnsAsRawLog,
  isActivityItemExpanded,
  reduceActivityEvent,
  resolveActiveOperation,
  resolveDefaultExpanded,
  type ActivityStepItem,
  type TerminalActivityEvent,
} from "@/services/memberTerminal";

const BASE_TS = "2026-12-15T12:30:00.000Z";

describe("activityStreamModel", () => {
  it("reduces all 11 event types, merges steps/plans/streaming text, and deduplicates by seq", () => {
    const events: TerminalActivityEvent[] = [
      {
        seq: 1,
        ts: "2026-12-15T12:30:00.000Z",
        type: "turn_started",
        turnId: "t1",
      },
      // Subsequent turn_started enriches prompt/hasImages without duplicating turn
      {
        seq: 2,
        ts: "2026-12-15T12:30:00.500Z",
        type: "turn_started",
        turnId: "t1",
        prompt: "Fix unit tests",
        hasImages: true,
      },
      {
        seq: 3,
        ts: "2026-12-15T12:30:01.000Z",
        type: "reasoning_delta",
        turnId: "t1",
        itemId: "r1",
        delta: "Checking ",
      },
      {
        seq: 4,
        ts: "2026-12-15T12:30:02.000Z",
        type: "reasoning_delta",
        turnId: "t1",
        itemId: "r1",
        delta: "failing tests.",
      },
      {
        seq: 5,
        ts: "2026-12-15T12:30:03.000Z",
        type: "reasoning_completed",
        turnId: "t1",
        itemId: "r1",
        text: "Checking failing tests.",
      },
      {
        seq: 6,
        ts: "2026-12-15T12:30:04.000Z",
        type: "plan_updated",
        turnId: "t1",
        entries: [
          { text: "Inspect failure", status: "in_progress" },
          { text: "Run pytest", status: "pending" },
        ],
      },
      {
        seq: 7,
        ts: "2026-12-15T12:30:05.000Z",
        type: "step_started",
        turnId: "t1",
        itemId: "cmd-1",
        kind: "command",
        title: "pytest tests/unit",
        input: { command: "pytest tests/unit" },
      },
      {
        seq: 8,
        ts: "2026-12-15T12:30:06.000Z",
        type: "step_output_delta",
        turnId: "t1",
        itemId: "cmd-1",
        stream: "progress",
        delta: "collecting tests...",
      },
      {
        seq: 9,
        ts: "2026-12-15T12:30:07.000Z",
        type: "step_output_delta",
        turnId: "t1",
        itemId: "cmd-1",
        stream: "output",
        delta: "1 passed\n",
      },
      {
        seq: 10,
        ts: "2026-12-15T12:30:08.000Z",
        type: "step_finished",
        turnId: "t1",
        itemId: "cmd-1",
        kind: "command",
        status: "completed",
        exitCode: 0,
        durationMs: 3000,
        output: "1 passed\nin 3.0s\n",
        truncated: true,
      },
      // Plan updates in-place instead of appending a second card
      {
        seq: 11,
        ts: "2026-12-15T12:30:09.000Z",
        type: "plan_updated",
        turnId: "t1",
        entries: [
          { text: "Inspect failure", status: "completed" },
          { text: "Run pytest", status: "completed" },
        ],
      },
      {
        seq: 12,
        ts: "2026-12-15T12:30:10.000Z",
        type: "assistant_delta",
        turnId: "t1",
        itemId: "a1",
        delta: "Tests ",
      },
      {
        seq: 13,
        ts: "2026-12-15T12:30:11.000Z",
        type: "assistant_completed",
        turnId: "t1",
        itemId: "a1",
        text: "Should not overwrite or duplicate",
      },
      {
        seq: 14,
        ts: "2026-12-15T12:30:12.000Z",
        type: "error",
        turnId: "t1",
        message: "Transient rate limit",
        willRetry: true,
      },
      {
        seq: 15,
        ts: "2026-12-15T12:30:13.000Z",
        type: "turn_finished",
        turnId: "t1",
        status: "completed",
        durationMs: 13000,
      },
    ];

    let state = applyActivityEvents(createEmptyActivityStreamState(), events);
    // Duplicate seq is ignored
    state = reduceActivityEvent(state, events[11]);

    expect(state.lastSeq).toBe(15);
    expect(state.turns).toHaveLength(1);
    const turn = state.turns[0];
    expect(turn.prompt).toBe("Fix unit tests");
    expect(turn.hasImages).toBe(true);
    expect(turn.status).toBe("completed");
    expect(turn.durationMs).toBe(13000);
    expect(turn.items).toHaveLength(5);

    const [reasoning, plan, step, assistant, errorItem] = turn.items;
    expect(reasoning).toMatchObject({
      kind: "reasoning",
      status: "completed",
      text: "Checking failing tests.",
    });
    expect(plan).toMatchObject({
      kind: "plan",
      entries: [
        { text: "Inspect failure", status: "completed" },
        { text: "Run pytest", status: "completed" },
      ],
    });
    expect(step).toMatchObject({
      kind: "step",
      stepKind: "command",
      title: "pytest tests/unit",
      status: "completed",
      exitCode: 0,
      durationMs: 3000,
      progressLines: ["collecting tests..."],
      output: "1 passed\nin 3.0s\n",
      truncated: true,
    });
    expect(assistant).toMatchObject({
      kind: "assistant",
      status: "completed",
      text: "Tests ",
    });
    expect(errorItem).toMatchObject({
      kind: "error",
      message: "Transient rate limit",
      willRetry: true,
    });
  });

  it("handles orphan completed events, implicit turns, and closes lingering running items on turn_finished", () => {
    const events: TerminalActivityEvent[] = [
      {
        seq: 1,
        ts: BASE_TS,
        type: "step_finished",
        turnId: "t-orphan",
        itemId: "edit-1",
        kind: "file_change",
        status: "failed",
        error: "Conflict",
        files: [{ path: "src/app.ts", action: "update", diff: "@@ -1 +1 @@\n-old\n+new" }],
      },
      {
        seq: 2,
        ts: "2026-12-15T12:30:01.000Z",
        type: "assistant_completed",
        turnId: "t-orphan",
        itemId: "a-backfill",
        text: "Backfilled markdown answer",
      },
      {
        seq: 3,
        ts: "2026-12-15T12:30:02.000Z",
        type: "reasoning_delta",
        turnId: "t-orphan",
        itemId: "r-open",
        delta: "Still thinking...",
      },
      {
        seq: 4,
        ts: "2026-12-15T12:30:03.000Z",
        type: "turn_finished",
        turnId: "t-orphan",
        status: "cancelled",
      },
      {
        seq: 5,
        ts: "2026-12-15T12:30:04.000Z",
        type: "error",
        message: "Session disconnected",
      },
    ];

    const state = applyActivityEvents(createEmptyActivityStreamState(), events);
    expect(state.turns).toHaveLength(2);
    const [implicitTurn, systemErrorTurn] = state.turns;
    expect(implicitTurn.implicit).toBe(true);
    expect(implicitTurn.status).toBe("cancelled");
    expect(implicitTurn.items[0]).toMatchObject({
      kind: "step",
      title: "src/app.ts",
      status: "failed",
      error: "Conflict",
    });
    expect(implicitTurn.items[1]).toMatchObject({
      kind: "assistant",
      status: "completed",
      text: "Backfilled markdown answer",
    });
    expect(implicitTurn.items[2]).toMatchObject({
      kind: "reasoning",
      status: "completed",
      text: "Still thinking...",
    });
    expect(systemErrorTurn.status).toBe("failed");
    expect(systemErrorTurn.items[0]).toMatchObject({
      kind: "error",
      message: "Session disconnected",
    });
  });

  it("enforces crisp overview default expansion, auto-collapse on reasoning completion, manual overrides and bulk state", () => {
    let state = applyActivityEvents(createEmptyActivityStreamState(), [
      {
        seq: 1,
        ts: BASE_TS,
        type: "reasoning_delta",
        turnId: "t1",
        itemId: "r1",
        delta: "Thinking...",
      },
      {
        seq: 2,
        ts: BASE_TS,
        type: "step_started",
        turnId: "t1",
        itemId: "s-run",
        kind: "command",
        title: "pnpm test",
      },
      {
        seq: 3,
        ts: BASE_TS,
        type: "step_finished",
        turnId: "t1",
        itemId: "s-ok",
        kind: "tool",
        status: "completed",
      },
      {
        seq: 4,
        ts: BASE_TS,
        type: "step_finished",
        turnId: "t1",
        itemId: "s-fail",
        kind: "command",
        status: "failed",
        exitCode: 1,
      },
      {
        seq: 5,
        ts: BASE_TS,
        type: "plan_updated",
        turnId: "t1",
        entries: [{ text: "Step A", status: "pending" }],
      },
      {
        seq: 6,
        ts: BASE_TS,
        type: "assistant_completed",
        turnId: "t1",
        itemId: "a1",
        text: "Done.",
      },
      {
        seq: 7,
        ts: BASE_TS,
        type: "error",
        turnId: "t1",
        message: "Boom",
      },
    ]);

    const [reasoningRunning, stepRunning, stepOk, stepFail, plan, assistant, errorItem] =
      state.turns[0].items;
    expect(resolveDefaultExpanded(reasoningRunning)).toBe(true);
    expect(resolveDefaultExpanded(stepRunning)).toBe(false);
    expect(resolveDefaultExpanded(stepOk)).toBe(false);
    expect(resolveDefaultExpanded(stepFail)).toBe(true);
    expect(resolveDefaultExpanded(plan)).toBe(true);
    expect(resolveDefaultExpanded(assistant)).toBe(true);
    expect(resolveDefaultExpanded(errorItem)).toBe(true);

    // Completing reasoning auto-collapses when no manual override exists
    state = reduceActivityEvent(state, {
      seq: 8,
      ts: "2026-12-15T12:30:05.000Z",
      type: "reasoning_completed",
      turnId: "t1",
      itemId: "r1",
    });
    const reasoningDone = state.turns[0].items[0];
    const overrides = new Map<string, boolean>();
    expect(isActivityItemExpanded(reasoningDone, overrides, "default")).toBe(false);

    // Manual override takes priority over default and bulk states
    overrides.set(reasoningDone.id, true);
    expect(isActivityItemExpanded(reasoningDone, overrides, "collapsed")).toBe(true);

    // Bulk expanded expands completed steps; bulk collapsed collapses collapsible items while keeping assistant & error visible
    const emptyOverrides = new Map<string, boolean>();
    expect(isActivityItemExpanded(stepOk, emptyOverrides, "expanded")).toBe(true);
    expect(isActivityItemExpanded(stepFail, emptyOverrides, "collapsed")).toBe(false);
    expect(isActivityItemExpanded(plan, emptyOverrides, "collapsed")).toBe(false);
    expect(isActivityItemExpanded(assistant, emptyOverrides, "collapsed")).toBe(true);
    expect(isActivityItemExpanded(errorItem, emptyOverrides, "collapsed")).toBe(true);
  });

  it("derives the latest active operation and filters concise items cleanly", () => {
    const state = applyActivityEvents(createEmptyActivityStreamState(), [
      {
        seq: 1,
        ts: "2026-12-15T12:30:00.000Z",
        type: "turn_started",
        turnId: "t1",
      },
      {
        seq: 2,
        ts: "2026-12-15T12:30:01.000Z",
        type: "reasoning_completed",
        turnId: "t1",
        itemId: "r-done",
        text: "Finished thought",
      },
      {
        seq: 3,
        ts: "2026-12-15T12:30:02.000Z",
        type: "step_finished",
        turnId: "t1",
        itemId: "s-read",
        kind: "mcp",
        status: "completed",
        confluaSummary: {
          tool: "member_context",
          category: "context",
          actionKey: "member_context",
          fields: { count: 12 },
        },
      },
      {
        seq: 4,
        ts: "2026-12-15T12:30:03.000Z",
        type: "step_finished",
        turnId: "t1",
        itemId: "s-publish",
        kind: "mcp",
        status: "completed",
        confluaSummary: {
          tool: "message_publish",
          category: "message",
          actionKey: "message_publish",
          fields: { seq: 5, preview: "Done" },
        },
      },
      {
        seq: 5,
        ts: "2026-12-15T12:30:04.000Z",
        type: "step_finished",
        turnId: "t1",
        itemId: "s-tool",
        kind: "tool",
        status: "completed",
      },
      {
        seq: 6,
        ts: "2026-12-15T12:30:05.000Z",
        type: "step_started",
        turnId: "t1",
        itemId: "s-running",
        kind: "command",
        title: "pnpm build",
      },
    ]);

    const active = resolveActiveOperation(state.turns);
    expect(active).toMatchObject({
      id: "t1:step:s-running",
      turnId: "t1",
      kind: "command",
      label: "pnpm build",
      startedAtMs: Date.parse("2026-12-15T12:30:05.000Z"),
    });

    const turn = state.turns[0];
    expect(filterTurnItems(turn, "all")).toHaveLength(5);
    const concise = filterTurnItems(turn, "concise");
    expect(concise.map((item) => (item as ActivityStepItem).itemId)).toEqual([
      "s-publish",
      "s-running",
    ]);

    // Completing the turn clears the active operation
    const finished = reduceActivityEvent(state, {
      seq: 7,
      ts: "2026-12-15T12:30:10.000Z",
      type: "turn_finished",
      turnId: "t1",
      status: "completed",
    });
    expect(resolveActiveOperation(finished.turns)).toBeNull();
  });

  it("formats turns into deterministic raw text logs without requiring reconnect", () => {
    expect(formatTurnsAsRawLog([])).toBe("");

    const state = applyActivityEvents(createEmptyActivityStreamState(), [
      {
        seq: 1,
        ts: "2026-12-15T12:30:00.000Z",
        type: "turn_started",
        turnId: "t1",
        prompt: "Update readme",
      },
      {
        seq: 2,
        ts: "2026-12-15T12:30:01.000Z",
        type: "step_started",
        turnId: "t1",
        itemId: "s1",
        kind: "file_change",
        title: "README.md",
        input: { path: "README.md" },
      },
      {
        seq: 3,
        ts: "2026-12-15T12:30:02.000Z",
        type: "step_finished",
        turnId: "t1",
        itemId: "s1",
        kind: "file_change",
        status: "completed",
        durationMs: 420,
        files: [{ path: "README.md", action: "update", diff: "-old\n+new" }],
      },
      {
        seq: 4,
        ts: "2026-12-15T12:30:03.000Z",
        type: "assistant_completed",
        turnId: "t1",
        itemId: "a1",
        text: "Updated README.md.",
      },
      {
        seq: 5,
        ts: "2026-12-15T12:30:04.000Z",
        type: "turn_finished",
        turnId: "t1",
        status: "completed",
        durationMs: 4000,
      },
    ]);

    const raw = formatTurnsAsRawLog(state.turns);
    expect(raw).toContain("=== [2026-12-15T12:30:00.000Z] TURN t1 (completed, 4.0s) ===");
    expect(raw).toContain("[prompt] Update readme");
    expect(raw).toContain("[step:file_change:completed] README.md (duration=420ms)");
    expect(raw).toContain('    "path": "README.md"');
    expect(raw).toContain("  file [update] README.md");
    expect(raw).toContain("    +new");
    expect(raw).toContain("[assistant:completed]\nUpdated README.md.");
  });
});
