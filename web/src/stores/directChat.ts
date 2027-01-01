import { defineStore } from "pinia";
import { ref } from "vue";

import { describeApiError } from "@/services/api";
import {
  fetchDirectState,
  interruptDirectTurn,
  sendDirectMessage,
  subscribeDirectStream,
  updateDirectSelection,
  type DirectActiveTurnSnapshot,
  type DirectChannelState,
  type DirectStepSummary,
  type DirectStreamEvent,
  type DirectTurnStatus,
  type InterruptDirectTurnResponse,
  type SendDirectMessageRequest,
  type SendDirectMessageResponse,
  type UpdateDirectSelectionRequest,
  type UpdateDirectSelectionResponse,
} from "@/services/directChatApi";
import type { AgentRuntime, RoomMessage } from "@/services/roomApi";

const MAX_SETTLED_IDS = 64;

export type DirectTurnOutcome = {
  turnId: string;
  status: Exclude<DirectTurnStatus, "streaming">;
  runtime: AgentRuntime;
  model: string | null;
  content: string;
  steps: DirectStepSummary[];
  startedAt: string;
  finishedAt: string;
  durationMs: number | null;
  messageId: string | null;
  messageSeq: number | null;
  error: string | null;
};

export type DirectChannelEntry = {
  state: DirectChannelState | null;
  activeTurn: DirectActiveTurnSnapshot | null;
  lastOutcome: DirectTurnOutcome | null;
  loading: boolean;
  sending: boolean;
  interrupting: boolean;
  error: string | null;
  settledTurnIds: string[];
  settledMessageIds: string[];
};

function createEmptyEntry(): DirectChannelEntry {
  return {
    state: null,
    activeTurn: null,
    lastOutcome: null,
    loading: false,
    sending: false,
    interrupting: false,
    error: null,
    settledTurnIds: [],
    settledMessageIds: [],
  };
}

function recordBoundedId(list: string[], id: string | null | undefined): void {
  const trimmed = id?.trim();
  if (!trimmed) {
    return;
  }
  const existing = list.indexOf(trimmed);
  if (existing !== -1) {
    list.splice(existing, 1);
  }
  list.push(trimmed);
  if (list.length > MAX_SETTLED_IDS) {
    list.splice(0, list.length - MAX_SETTLED_IDS);
  }
}

function upsertStep(
  steps: readonly DirectStepSummary[],
  nextStep: DirectStepSummary,
): DirectStepSummary[] {
  const index = steps.findIndex((step) => step.itemId === nextStep.itemId);
  if (index === -1) {
    return [...steps, nextStep];
  }
  const updated = [...steps];
  updated[index] = nextStep;
  return updated;
}

function mergeActiveTurnSnapshots(
  local: DirectActiveTurnSnapshot,
  incoming: DirectActiveTurnSnapshot,
): DirectActiveTurnSnapshot {
  if (local.turnId !== incoming.turnId) {
    return incoming;
  }
  let mergedSteps = [...local.steps];
  for (const step of incoming.steps) {
    mergedSteps = upsertStep(mergedSteps, step);
  }
  return {
    ...local,
    ...incoming,
    content: incoming.content.length >= local.content.length ? incoming.content : local.content,
    steps: mergedSteps,
  };
}

function hasPersistedTurnMatch(
  messages: readonly RoomMessage[] | undefined,
  turnId: string,
): boolean {
  if (!messages?.length || !turnId) {
    return false;
  }
  return messages.some((message) => message.directMeta?.turnId === turnId);
}

export const useDirectChatStore = defineStore("directChat", () => {
  const entries = ref<Record<string, DirectChannelEntry>>({});
  const streamStops = new Map<string, () => void>();
  const lastDeltaOnlyKeyByTurn = new Map<string, string>();
  let generation = 0;

  function ensureEntry(channelId: string): DirectChannelEntry {
    let current = entries.value[channelId];
    if (!current) {
      current = createEmptyEntry();
      entries.value[channelId] = current;
    }
    return current;
  }

  function entry(channelId: string | undefined): DirectChannelEntry | undefined {
    return channelId ? entries.value[channelId] : undefined;
  }

  function getState(channelId: string | undefined): DirectChannelState | null {
    return channelId ? (entries.value[channelId]?.state ?? null) : null;
  }

  function getActiveTurn(channelId: string | undefined): DirectActiveTurnSnapshot | null {
    return channelId ? (entries.value[channelId]?.activeTurn ?? null) : null;
  }

  function getLastOutcome(channelId: string | undefined): DirectTurnOutcome | null {
    return channelId ? (entries.value[channelId]?.lastOutcome ?? null) : null;
  }

  function isStreaming(channelId: string | undefined): boolean {
    const active = getActiveTurn(channelId);
    return Boolean(active && active.status === "streaming");
  }

  function isTurnSettled(channelEntry: DirectChannelEntry, turnId: string | undefined): boolean {
    return Boolean(turnId && channelEntry.settledTurnIds.includes(turnId));
  }

  function applyHydratedActiveTurn(
    channelEntry: DirectChannelEntry,
    incoming: DirectActiveTurnSnapshot | null,
    knownMessages?: readonly RoomMessage[],
  ): void {
    if (!incoming) {
      channelEntry.activeTurn = null;
      return;
    }
    if (
      isTurnSettled(channelEntry, incoming.turnId) ||
      hasPersistedTurnMatch(knownMessages, incoming.turnId)
    ) {
      recordBoundedId(channelEntry.settledTurnIds, incoming.turnId);
      if (channelEntry.activeTurn?.turnId === incoming.turnId) {
        channelEntry.activeTurn = null;
      }
      return;
    }
    channelEntry.activeTurn = channelEntry.activeTurn
      ? mergeActiveTurnSnapshots(channelEntry.activeTurn, incoming)
      : { ...incoming, steps: [...incoming.steps] };
  }

  function applyStreamEvent(
    event: DirectStreamEvent,
    knownMessages?: readonly RoomMessage[],
  ): void {
    const channelId = event.channelId;
    if (!channelId) {
      return;
    }
    const channelEntry = ensureEntry(channelId);

    switch (event.type) {
      case "direct_state": {
        applyHydratedActiveTurn(channelEntry, event.activeTurn, knownMessages);
        return;
      }
      case "direct_stream_started": {
        if (
          isTurnSettled(channelEntry, event.turnId) ||
          hasPersistedTurnMatch(knownMessages, event.turnId)
        ) {
          recordBoundedId(channelEntry.settledTurnIds, event.turnId);
          return;
        }
        const existing =
          channelEntry.activeTurn && channelEntry.activeTurn.turnId === event.turnId
            ? channelEntry.activeTurn
            : undefined;
        channelEntry.error = null;
        channelEntry.lastOutcome = null;
        channelEntry.activeTurn = {
          channelId,
          sessionId: event.sessionId,
          turnId: event.turnId,
          runtime: event.runtime,
          model: event.model ?? null,
          content: existing?.content ?? "",
          steps: existing ? [...existing.steps] : [],
          status: event.status,
          startedAt: event.startedAt,
          error: null,
        };
        return;
      }
      case "direct_stream_delta": {
        if (
          isTurnSettled(channelEntry, event.turnId) ||
          hasPersistedTurnMatch(knownMessages, event.turnId)
        ) {
          recordBoundedId(channelEntry.settledTurnIds, event.turnId);
          return;
        }
        const existing =
          channelEntry.activeTurn && channelEntry.activeTurn.turnId === event.turnId
            ? channelEntry.activeTurn
            : undefined;
        let nextContent: string;
        if (typeof event.content === "string") {
          if (existing && event.content.length < existing.content.length) {
            return;
          }
          lastDeltaOnlyKeyByTurn.delete(event.turnId);
          nextContent = event.content;
        } else {
          const deltaKey = `${event.itemId ?? ""}\0${event.delta ?? ""}`;
          if (existing && lastDeltaOnlyKeyByTurn.get(event.turnId) === deltaKey) {
            return;
          }
          lastDeltaOnlyKeyByTurn.set(event.turnId, deltaKey);
          nextContent = `${existing?.content ?? ""}${event.delta ?? ""}`;
        }
        channelEntry.activeTurn = existing
          ? { ...existing, content: nextContent, status: "streaming" }
          : {
              channelId,
              sessionId: event.sessionId,
              turnId: event.turnId,
              runtime: channelEntry.state?.runtime ?? "codex",
              model: channelEntry.state?.model ?? null,
              content: nextContent,
              steps: [],
              status: "streaming",
              startedAt: new Date().toISOString(),
              error: null,
            };
        return;
      }
      case "direct_stream_step": {
        if (
          isTurnSettled(channelEntry, event.turnId) ||
          hasPersistedTurnMatch(knownMessages, event.turnId)
        ) {
          recordBoundedId(channelEntry.settledTurnIds, event.turnId);
          return;
        }
        const existing =
          channelEntry.activeTurn && channelEntry.activeTurn.turnId === event.turnId
            ? channelEntry.activeTurn
            : undefined;
        channelEntry.activeTurn = existing
          ? {
              ...existing,
              steps: upsertStep(existing.steps, event.step),
              status: "streaming",
            }
          : {
              channelId,
              sessionId: event.sessionId,
              turnId: event.turnId,
              runtime: channelEntry.state?.runtime ?? "codex",
              model: channelEntry.state?.model ?? null,
              content: "",
              steps: [event.step],
              status: "streaming",
              startedAt: new Date().toISOString(),
              error: null,
            };
        return;
      }
      case "direct_stream_finished": {
        const finalStatus: Exclude<DirectTurnStatus, "streaming"> =
          event.status === "completed" || event.status === "cancelled" || event.status === "failed"
            ? event.status
            : "completed";
        recordBoundedId(channelEntry.settledTurnIds, event.turnId);
        recordBoundedId(channelEntry.settledMessageIds, event.messageId);
        lastDeltaOnlyKeyByTurn.delete(event.turnId);
        if (!channelEntry.activeTurn || channelEntry.activeTurn.turnId === event.turnId) {
          channelEntry.activeTurn = null;
        }
        channelEntry.lastOutcome = {
          turnId: event.turnId,
          status: finalStatus,
          runtime: event.runtime,
          model: event.model ?? null,
          content: event.content,
          steps: [...event.steps],
          startedAt: event.startedAt,
          finishedAt: event.finishedAt,
          durationMs: event.durationMs ?? null,
          messageId: event.messageId ?? null,
          messageSeq: event.messageSeq ?? null,
          error: event.error ?? null,
        };
        if (finalStatus === "failed" && !event.messageId) {
          channelEntry.error = event.error ?? null;
        } else if (finalStatus === "completed" || event.messageId) {
          channelEntry.error = null;
        }
        return;
      }
    }
  }

  /**
   * Atomically reconciles persisted messages against active streaming state so a reply
   * committed to storage never renders alongside its in-flight streaming placeholder.
   */
  function reconcileMessages(channelId: string, messages: readonly RoomMessage[]): void {
    const channelEntry = entries.value[channelId];
    if (!channelEntry || !messages.length) {
      return;
    }
    for (const message of messages) {
      const turnId = message.directMeta?.turnId?.trim();
      if (turnId) {
        recordBoundedId(channelEntry.settledTurnIds, turnId);
        recordBoundedId(channelEntry.settledMessageIds, message.id);
        if (channelEntry.activeTurn?.turnId === turnId) {
          channelEntry.activeTurn = null;
        }
      } else if (channelEntry.settledMessageIds.includes(message.id)) {
        if (channelEntry.lastOutcome?.messageId === message.id && channelEntry.activeTurn) {
          if (channelEntry.activeTurn.turnId === channelEntry.lastOutcome.turnId) {
            channelEntry.activeTurn = null;
          }
        }
      }
    }
  }

  async function loadState(
    channelId: string,
    options?: { signal?: AbortSignal; knownMessages?: readonly RoomMessage[] },
  ): Promise<DirectChannelState | null> {
    const version = generation;
    const channelEntry = ensureEntry(channelId);
    channelEntry.loading = true;
    try {
      const state = await fetchDirectState(channelId, options?.signal);
      if (version !== generation) {
        return null;
      }
      channelEntry.state = state;
      applyHydratedActiveTurn(channelEntry, state.activeTurn, options?.knownMessages);
      return state;
    } catch (caught) {
      if (version === generation) {
        channelEntry.error = describeApiError(caught, "errors.channelLoad").key;
      }
      throw caught;
    } finally {
      if (version === generation) {
        channelEntry.loading = false;
      }
    }
  }

  async function sendMessage(
    channelId: string,
    request: SendDirectMessageRequest,
    knownMessages?: readonly RoomMessage[],
  ): Promise<SendDirectMessageResponse> {
    const version = generation;
    const channelEntry = ensureEntry(channelId);
    channelEntry.sending = true;
    channelEntry.error = null;
    channelEntry.lastOutcome = null;
    try {
      const response = await sendDirectMessage(channelId, request);
      if (version !== generation) {
        return response;
      }
      channelEntry.state = response.state;
      applyHydratedActiveTurn(channelEntry, response.activeTurn, knownMessages);
      return response;
    } catch (caught) {
      if (version === generation) {
        channelEntry.error = describeApiError(caught, "errors.publish").key;
      }
      throw caught;
    } finally {
      if (version === generation) {
        channelEntry.sending = false;
      }
    }
  }

  async function updateSelection(
    channelId: string,
    request: UpdateDirectSelectionRequest,
  ): Promise<UpdateDirectSelectionResponse> {
    const version = generation;
    const channelEntry = ensureEntry(channelId);
    channelEntry.error = null;
    try {
      const response = await updateDirectSelection(channelId, request);
      if (version !== generation) {
        return response;
      }
      const { noticeMessage: _notice, ...state } = response;
      void _notice;
      channelEntry.state = state;
      return response;
    } catch (caught) {
      if (version === generation) {
        channelEntry.error = describeApiError(caught, "errors.save").key;
      }
      throw caught;
    }
  }

  async function interrupt(channelId: string): Promise<InterruptDirectTurnResponse> {
    const version = generation;
    const channelEntry = ensureEntry(channelId);
    channelEntry.interrupting = true;
    try {
      return await interruptDirectTurn(channelId);
    } finally {
      if (version === generation) {
        channelEntry.interrupting = false;
      }
    }
  }

  function subscribe(
    channelId: string,
    options?: { getKnownMessages?: () => readonly RoomMessage[] | undefined },
  ): () => void {
    unsubscribe(channelId);
    const stop = subscribeDirectStream(channelId, {
      onEvent: (event) => {
        applyStreamEvent(event, options?.getKnownMessages?.());
      },
    });
    streamStops.set(channelId, stop);
    return () => {
      if (streamStops.get(channelId) === stop) {
        streamStops.delete(channelId);
        stop();
      }
    };
  }

  function unsubscribe(channelId: string): void {
    const stop = streamStops.get(channelId);
    if (stop) {
      streamStops.delete(channelId);
      stop();
    }
  }

  function clearOutcome(channelId: string): void {
    const channelEntry = entries.value[channelId];
    if (!channelEntry) {
      return;
    }
    channelEntry.lastOutcome = null;
    channelEntry.error = null;
  }

  function clearChannel(channelId: string): void {
    const channelEntry = entries.value[channelId];
    if (channelEntry?.activeTurn?.turnId) {
      lastDeltaOnlyKeyByTurn.delete(channelEntry.activeTurn.turnId);
    }
    if (channelEntry?.lastOutcome?.turnId) {
      lastDeltaOnlyKeyByTurn.delete(channelEntry.lastOutcome.turnId);
    }
    unsubscribe(channelId);
    delete entries.value[channelId];
  }

  function reset(): void {
    generation += 1;
    for (const stop of streamStops.values()) {
      stop();
    }
    streamStops.clear();
    lastDeltaOnlyKeyByTurn.clear();
    entries.value = {};
  }

  return {
    entries,
    entry,
    getState,
    getActiveTurn,
    getLastOutcome,
    isStreaming,
    applyStreamEvent,
    reconcileMessages,
    loadState,
    sendMessage,
    updateSelection,
    interrupt,
    subscribe,
    unsubscribe,
    clearOutcome,
    clearChannel,
    reset,
  };
});
