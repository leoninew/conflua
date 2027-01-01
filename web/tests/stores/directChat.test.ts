import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type * as directChatApiModule from "@/services/directChatApi";
import type {
  DirectActiveTurnSnapshot,
  DirectChannelState,
  DirectStepSummary,
  DirectStreamEvent,
} from "@/services/directChatApi";
import type { RoomMessage } from "@/services/roomApi";

const apiMocks = vi.hoisted(() => ({
  fetchDirectState: vi.fn(),
  sendDirectMessage: vi.fn(),
  updateDirectSelection: vi.fn(),
  interruptDirectTurn: vi.fn(),
  subscribeDirectStream: vi.fn(),
}));

vi.mock("@/services/directChatApi", async (importOriginal) => {
  const actual = await importOriginal<typeof directChatApiModule>();
  return {
    ...actual,
    fetchDirectState: apiMocks.fetchDirectState,
    sendDirectMessage: apiMocks.sendDirectMessage,
    updateDirectSelection: apiMocks.updateDirectSelection,
    interruptDirectTurn: apiMocks.interruptDirectTurn,
    subscribeDirectStream: apiMocks.subscribeDirectStream,
  };
});

import { useDirectChatStore } from "@/stores/directChat";

function makeMessage(overrides: Partial<RoomMessage> = {}): RoomMessage {
  return {
    id: "msg-1",
    publicationId: "pub-1",
    seq: 1,
    senderId: "m-agent",
    senderName: "Claude",
    content: "Final reply",
    mentionedMemberIds: [],
    recipientIds: [],
    replyToMessageId: null,
    createdAt: "2027-01-02T00:00:00.000Z",
    deliveries: [],
    messageKind: "chat",
    directMeta: {
      runtime: "claude",
      model: "claude-sonnet-4-6",
      turnId: "turn-1",
      turnStatus: "completed",
    },
    ...overrides,
  };
}

function makeStep(overrides: Partial<DirectStepSummary> = {}): DirectStepSummary {
  return {
    itemId: "step-1",
    kind: "command",
    title: "Run check",
    status: "running",
    ...overrides,
  };
}

function makeState(overrides: Partial<DirectChannelState> = {}): DirectChannelState {
  return {
    roomId: "room-direct",
    channelId: "ch-1",
    runtime: "claude",
    model: "claude-sonnet-4-6",
    reasoningEffort: "high",
    memberId: "m-agent",
    sessionId: "s-1",
    presence: "available",
    activeTurn: null,
    ...overrides,
  };
}

describe("useDirectChatStore", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("accumulates started, delta, and in-place step updates, then clears atomically on finished", () => {
    const store = useDirectChatStore();

    store.applyStreamEvent({
      type: "direct_stream_started",
      channelId: "ch-1",
      sessionId: "s-1",
      turnId: "turn-1",
      runtime: "claude",
      model: "claude-sonnet-4-6",
      status: "streaming",
      startedAt: "2027-01-02T00:00:00.000Z",
    });
    expect(store.isStreaming("ch-1")).toBe(true);

    store.applyStreamEvent({
      type: "direct_stream_step",
      channelId: "ch-1",
      sessionId: "s-1",
      turnId: "turn-1",
      step: makeStep({ itemId: "s1", status: "running" }),
    });
    store.applyStreamEvent({
      type: "direct_stream_delta",
      channelId: "ch-1",
      sessionId: "s-1",
      turnId: "turn-1",
      itemId: "msg-i",
      delta: "Hello",
      content: "Hello",
    });
    store.applyStreamEvent({
      type: "direct_stream_step",
      channelId: "ch-1",
      sessionId: "s-1",
      turnId: "turn-1",
      step: makeStep({ itemId: "s1", status: "completed", durationMs: 120 }),
    });
    store.applyStreamEvent({
      type: "direct_stream_delta",
      channelId: "ch-1",
      sessionId: "s-1",
      turnId: "turn-1",
      itemId: "msg-i",
      delta: " world",
      content: "Hello world",
    });

    const active = store.getActiveTurn("ch-1");
    expect(active?.content).toBe("Hello world");
    expect(active?.steps).toHaveLength(1);
    expect(active?.steps[0]).toMatchObject({ itemId: "s1", status: "completed", durationMs: 120 });

    store.applyStreamEvent({
      type: "direct_stream_finished",
      channelId: "ch-1",
      sessionId: "s-1",
      turnId: "turn-1",
      runtime: "claude",
      model: "claude-sonnet-4-6",
      content: "Hello world",
      steps: active!.steps,
      status: "completed",
      startedAt: "2027-01-02T00:00:00.000Z",
      finishedAt: "2027-01-02T00:00:01.000Z",
      durationMs: 1000,
      messageId: "msg-1",
      messageSeq: 5,
      error: null,
    });

    expect(store.isStreaming("ch-1")).toBe(false);
    expect(store.getActiveTurn("ch-1")).toBeNull();
    expect(store.getLastOutcome("ch-1")).toMatchObject({
      turnId: "turn-1",
      status: "completed",
      messageId: "msg-1",
      messageSeq: 5,
    });

    // Persisted message arriving afterward stays cleanly reconciled with zero duplicate activeTurn
    store.reconcileMessages("ch-1", [makeMessage({ id: "msg-1" })]);
    expect(store.getActiveTurn("ch-1")).toBeNull();
  });

  it("prevents duplicate rendering when persisted message arrives before delayed stream events", () => {
    const store = useDirectChatStore();
    store.applyStreamEvent({
      type: "direct_stream_started",
      channelId: "ch-1",
      sessionId: "s-1",
      turnId: "turn-race",
      runtime: "codex",
      model: "gpt-5.4",
      status: "streaming",
      startedAt: "2027-01-02T00:00:00.000Z",
    });
    store.applyStreamEvent({
      type: "direct_stream_delta",
      channelId: "ch-1",
      sessionId: "s-1",
      turnId: "turn-race",
      itemId: "i1",
      delta: "Partial",
      content: "Partial",
    });
    expect(store.isStreaming("ch-1")).toBe(true);

    // Persisted message arrives BEFORE direct_stream_finished
    store.reconcileMessages("ch-1", [
      makeMessage({
        id: "msg-race",
        directMeta: { runtime: "codex", model: "gpt-5.4", turnId: "turn-race" },
      }),
    ]);
    expect(store.getActiveTurn("ch-1")).toBeNull();

    // Delayed delta/step/started/state snapshot for the same turnId must NOT resurrect it
    store.applyStreamEvent({
      type: "direct_stream_delta",
      channelId: "ch-1",
      sessionId: "s-1",
      turnId: "turn-race",
      itemId: "i1",
      delta: " late",
      content: "Partial late",
    });
    store.applyStreamEvent({
      type: "direct_stream_step",
      channelId: "ch-1",
      sessionId: "s-1",
      turnId: "turn-race",
      step: makeStep({ itemId: "late-step" }),
    });
    store.applyStreamEvent({
      type: "direct_state",
      channelId: "ch-1",
      activeTurn: {
        channelId: "ch-1",
        sessionId: "s-1",
        turnId: "turn-race",
        runtime: "codex",
        model: "gpt-5.4",
        content: "Partial stale",
        steps: [],
        status: "streaming",
        startedAt: "2027-01-02T00:00:00.000Z",
      },
    });
    expect(store.getActiveTurn("ch-1")).toBeNull();
  });

  it("handles out-of-order delta/step before started and records empty failed/cancelled outcomes", () => {
    const store = useDirectChatStore();
    store.applyStreamEvent({
      type: "direct_stream_delta",
      channelId: "ch-1",
      sessionId: "s-1",
      turnId: "turn-ooo",
      itemId: "i1",
      delta: "Early",
      content: "Early",
    });
    store.applyStreamEvent({
      type: "direct_stream_started",
      channelId: "ch-1",
      sessionId: "s-1",
      turnId: "turn-ooo",
      runtime: "grok",
      model: "grok-4",
      status: "streaming",
      startedAt: "2027-01-02T00:00:00.000Z",
    });
    expect(store.getActiveTurn("ch-1")).toMatchObject({
      turnId: "turn-ooo",
      runtime: "grok",
      model: "grok-4",
      content: "Early",
    });

    // Empty failure (no persisted messageId) keeps error & outcome for UI banner/retry
    store.applyStreamEvent({
      type: "direct_stream_finished",
      channelId: "ch-1",
      sessionId: "s-1",
      turnId: "turn-ooo",
      runtime: "grok",
      model: "grok-4",
      content: "",
      steps: [],
      status: "failed",
      startedAt: "2027-01-02T00:00:00.000Z",
      finishedAt: "2027-01-02T00:00:01.000Z",
      messageId: null,
      messageSeq: null,
      error: "CLI exited with status 1",
    });
    expect(store.getActiveTurn("ch-1")).toBeNull();
    expect(store.getLastOutcome("ch-1")).toMatchObject({
      status: "failed",
      messageId: null,
      error: "CLI exited with status 1",
    });
    expect(store.entry("ch-1")?.error).toBe("CLI exited with status 1");

    store.clearOutcome("ch-1");
    expect(store.getLastOutcome("ch-1")).toBeNull();
    expect(store.entry("ch-1")?.error).toBeNull();
  });

  it("hydrates activeTurn via loadState without truncating fresher local deltas and ignores stale calls after reset", async () => {
    const store = useDirectChatStore();
    const snapshot: DirectActiveTurnSnapshot = {
      channelId: "ch-1",
      sessionId: "s-1",
      turnId: "turn-h1",
      runtime: "claude",
      model: "claude-sonnet-4-6",
      content: "Short",
      steps: [makeStep({ itemId: "s1", status: "running" })],
      status: "streaming",
      startedAt: "2027-01-02T00:00:00.000Z",
    };
    apiMocks.fetchDirectState.mockResolvedValueOnce(makeState({ activeTurn: snapshot }));

    // Local buffer already received more text before loadState resolved
    store.applyStreamEvent({
      type: "direct_stream_delta",
      channelId: "ch-1",
      sessionId: "s-1",
      turnId: "turn-h1",
      itemId: "i1",
      delta: "Much longer text",
      content: "Much longer text",
    });

    await store.loadState("ch-1");
    expect(store.getActiveTurn("ch-1")?.content).toBe("Much longer text");
    expect(store.getActiveTurn("ch-1")?.steps).toHaveLength(1);

    // Late response resolving after reset() must not repopulate store
    let resolveLate!: (state: DirectChannelState) => void;
    apiMocks.fetchDirectState.mockReturnValueOnce(
      new Promise<DirectChannelState>((resolve) => {
        resolveLate = resolve;
      }),
    );
    const stopSpy = vi.fn();
    let capturedOnEvent: ((ev: DirectStreamEvent) => void) | undefined;
    apiMocks.subscribeDirectStream.mockImplementationOnce(
      (_channelId: string, opts: { onEvent: (ev: DirectStreamEvent) => void }) => {
        capturedOnEvent = opts.onEvent;
        return stopSpy;
      },
    );
    store.subscribe("ch-1");
    expect(capturedOnEvent).toBeTypeOf("function");

    const pendingLoad = store.loadState("ch-1");
    store.reset();
    expect(stopSpy).toHaveBeenCalledOnce();
    resolveLate(makeState({ activeTurn: snapshot }));
    expect(await pendingLoad).toBeNull();
    expect(store.entries).toEqual({});
  });

  it("coordinates sendMessage, updateSelection, and interrupt state flags", async () => {
    const store = useDirectChatStore();
    const state = makeState();
    const activeTurn: DirectActiveTurnSnapshot = {
      channelId: "ch-1",
      sessionId: "s-1",
      turnId: "turn-s1",
      runtime: "claude",
      model: "claude-sonnet-4-6",
      content: "",
      steps: [],
      status: "streaming",
      startedAt: "2027-01-02T00:00:00.000Z",
    };
    apiMocks.sendDirectMessage.mockResolvedValueOnce({
      message: makeMessage({ id: "u-1", directMeta: null }),
      noticeMessage: null,
      state,
      activeTurn,
    });

    await store.sendMessage("ch-1", { content: "hi", runtime: "claude" });
    expect(store.entry("ch-1")?.sending).toBe(false);
    expect(store.getActiveTurn("ch-1")?.turnId).toBe("turn-s1");

    apiMocks.updateDirectSelection.mockResolvedValueOnce({
      ...makeState({ runtime: "codex", model: "gpt-5.4" }),
      noticeMessage: makeMessage({ id: "n-1", messageKind: "system_notice" }),
    });
    const sel = await store.updateSelection("ch-1", { runtime: "codex", model: "gpt-5.4" });
    expect(sel.noticeMessage?.id).toBe("n-1");
    expect(store.getState("ch-1")?.runtime).toBe("codex");

    apiMocks.interruptDirectTurn.mockResolvedValueOnce({
      status: "interrupted",
      sessionId: "s-1",
      turnId: "turn-s1",
    });
    const stopRes = await store.interrupt("ch-1");
    expect(stopRes.status).toBe("interrupted");
    expect(store.entry("ch-1")?.interrupting).toBe(false);
  });

  it("ignores stale shorter cumulative deltas and deduplicates repeated delta-only frames across dual streams", () => {
    const store = useDirectChatStore();
    store.applyStreamEvent({
      type: "direct_stream_started",
      channelId: "ch-1",
      sessionId: "s-1",
      turnId: "turn-mono",
      runtime: "claude",
      model: "claude-sonnet-4-6",
      status: "streaming",
      startedAt: "2027-01-02T00:00:00.000Z",
    });

    // WS arrives first with longer snapshot, SSE follows with shorter out-of-order snapshot
    store.applyStreamEvent({
      type: "direct_stream_delta",
      channelId: "ch-1",
      sessionId: "s-1",
      turnId: "turn-mono",
      itemId: "i1",
      delta: " world",
      content: "Hello world",
    });
    store.applyStreamEvent({
      type: "direct_stream_delta",
      channelId: "ch-1",
      sessionId: "s-1",
      turnId: "turn-mono",
      itemId: "i1",
      delta: "Hello",
      content: "Hello",
    });
    expect(store.getActiveTurn("ch-1")?.content).toBe("Hello world");

    // Delta-only duplicate frame (missing cumulative content at runtime) must not double-append
    const deltaOnly = (delta: string) =>
      ({
        type: "direct_stream_delta",
        channelId: "ch-1",
        sessionId: "s-1",
        turnId: "turn-mono",
        itemId: "i2",
        delta,
        content: undefined,
      }) as unknown as DirectStreamEvent;

    store.applyStreamEvent(deltaOnly("!"));
    store.applyStreamEvent(deltaOnly("!"));
    expect(store.getActiveTurn("ch-1")?.content).toBe("Hello world!");

    store.applyStreamEvent(deltaOnly("?"));
    expect(store.getActiveTurn("ch-1")?.content).toBe("Hello world!?");
  });
});
