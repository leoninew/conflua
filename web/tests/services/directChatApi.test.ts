import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { apiClient } from "@/services/api";
import type { ApiClientError } from "@/services/api";
import {
  fetchDirectState,
  interruptDirectTurn,
  isDirectStreamEvent,
  sendDirectMessage,
  subscribeDirectStream,
  updateDirectSelection,
  type DirectChannelState,
  type DirectStreamEvent,
} from "@/services/directChatApi";
import {
  DEVICE_HEADER,
  enableRemoteMode,
  onRemoteRevoked,
  resetRemoteContextForTest,
  selectDesktopPeer,
} from "@/services/remoteContext";
import { desktopPeer } from "../fixtures/desktopPeer";

function makeState(overrides: Partial<DirectChannelState> = {}): DirectChannelState {
  return {
    roomId: "room-direct",
    channelId: "ch-direct",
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

function makeSseResponse(chunks: string[], status = 200): Response {
  const encoder = new TextEncoder();
  const stream = new ReadableStream<Uint8Array>({
    start(controller) {
      for (const chunk of chunks) {
        controller.enqueue(encoder.encode(chunk));
      }
      controller.close();
    },
  });
  return new Response(stream, {
    status,
    headers: { "Content-Type": "text/event-stream" },
  });
}

describe("directChatApi", () => {
  beforeEach(() => {
    resetRemoteContextForTest();
  });

  afterEach(() => {
    resetRemoteContextForTest();
    vi.restoreAllMocks();
  });

  it("fetches direct state and rejects malformed payloads with contract_mismatch", async () => {
    const expected = makeState();
    const getSpy = vi.spyOn(apiClient, "get").mockResolvedValueOnce({ data: expected });

    const actual = await fetchDirectState("ch/1");
    expect(actual).toEqual(expected);
    expect(getSpy).toHaveBeenCalledWith(
      "/api/channel/ch%2F1/direct/state",
      expect.objectContaining({ timeout: expect.any(Number) }),
    );

    getSpy.mockResolvedValueOnce({ data: { bad: true } });
    await expect(fetchDirectState("ch-1")).rejects.toMatchObject({
      code: undefined,
      kind: "contract_mismatch",
    } satisfies Partial<ApiClientError>);
  });

  it("sends strictly allow-listed fields (no images key) including optional contextRef", async () => {
    const state = makeState();
    const postSpy = vi.spyOn(apiClient, "post").mockResolvedValueOnce({
      data: {
        message: {
          id: "msg-1",
          publicationId: "pub-1",
          seq: 1,
          senderId: "human",
          senderName: "用户",
          content: "hello",
          mentionedMemberIds: [],
          recipientIds: [],
          replyToMessageId: null,
          createdAt: "2027-01-02T00:00:00Z",
          deliveries: [],
          messageKind: "chat",
        },
        noticeMessage: null,
        state,
        activeTurn: null,
      },
    });

    const rawRequest = {
      publicationId: "pub-1",
      content: "hello",
      runtime: "claude" as const,
      model: null,
      reasoningEffort: "high",
      replyToMessageId: null,
      contextRef: {
        roomId: "r-code",
        roomName: "Conflua",
        channelId: "ch-code",
        channelName: "Main",
      },
      // Simulate accidental extra property that backend rejects via deny_unknown_fields.
      images: ["should-not-be-sent"],
    };

    const res = await sendDirectMessage("ch-direct", rawRequest);
    expect(res.message.id).toBe("msg-1");
    expect(postSpy).toHaveBeenCalledOnce();
    const [url, sentBody] = postSpy.mock.calls[0]!;
    expect(url).toBe("/api/channel/ch-direct/direct/message");
    expect(sentBody).toEqual({
      publicationId: "pub-1",
      content: "hello",
      runtime: "claude",
      reasoningEffort: "high",
      contextRef: {
        roomId: "r-code",
        roomName: "Conflua",
        channelId: "ch-code",
        channelName: "Main",
      },
    });
    expect("images" in (sentBody as Record<string, unknown>)).toBe(false);
    expect("model" in (sentBody as Record<string, unknown>)).toBe(false);
    expect("replyToMessageId" in (sentBody as Record<string, unknown>)).toBe(false);
  });

  it("updates direct selection and interrupts active turns with strict contract checks", async () => {
    const patchSpy = vi.spyOn(apiClient, "patch").mockResolvedValueOnce({
      data: {
        ...makeState({ runtime: "codex", model: "gpt-5.4" }),
        noticeMessage: null,
      },
    });
    const sel = await updateDirectSelection("ch-direct", {
      runtime: "codex",
      model: "gpt-5.4",
      reasoningEffort: null,
    });
    expect(sel.runtime).toBe("codex");
    expect(patchSpy).toHaveBeenCalledWith(
      "/api/channel/ch-direct/direct/selection",
      { runtime: "codex", model: "gpt-5.4" },
      expect.any(Object),
    );

    const postSpy = vi.spyOn(apiClient, "post").mockResolvedValueOnce({
      data: { status: "interrupted", sessionId: "s-1", turnId: "t-1" },
    });
    const stopped = await interruptDirectTurn("ch-direct");
    expect(stopped).toEqual({ status: "interrupted", sessionId: "s-1", turnId: "t-1" });
    expect(postSpy).toHaveBeenCalledWith(
      "/api/channel/ch-direct/direct/interrupt",
      undefined,
      expect.any(Object),
    );

    postSpy.mockResolvedValueOnce({ data: { status: "unknown" } });
    await expect(interruptDirectTurn("ch-direct")).rejects.toMatchObject({
      kind: "contract_mismatch",
    });
  });

  it("recognizes valid direct stream wire event payloads", () => {
    expect(isDirectStreamEvent({ type: "direct_state", channelId: "c1" })).toBe(true);
    expect(isDirectStreamEvent({ type: "direct_stream_started", channelId: "c1" })).toBe(true);
    expect(isDirectStreamEvent({ type: "direct_stream_delta", channelId: "c1" })).toBe(true);
    expect(isDirectStreamEvent({ type: "direct_stream_step", channelId: "c1" })).toBe(true);
    expect(isDirectStreamEvent({ type: "direct_stream_finished", channelId: "c1" })).toBe(true);
    expect(isDirectStreamEvent({ events: [], nextEventId: 1 })).toBe(false);
    expect(isDirectStreamEvent(null)).toBe(false);
  });

  it("subscribes via fetch SSE, parses split frames & direct_state, attaches remote headers/prefix, and stops on 401 revocation", async () => {
    const events: DirectStreamEvent[] = [];
    const fetchMock = vi
      .fn<typeof fetch>()
      .mockResolvedValueOnce(
        makeSseResponse([
          ': keepalive\n\nevent: direct_state\ndata: {"channelId":"ch-1","activeTurn":null}\n\n',
          'event: direct_stream_delta\ndata: {"type":"direct_stream_delta","channelId":"ch-1","sessionId":"s1",',
          '"turnId":"t1","itemId":"i1","delta":"Hi","content":"Hi"}\n\n',
        ]),
      );

    enableRemoteMode("pc-home-01");
    const stopGate = subscribeDirectStream("ch-1", {
      fetchImpl: fetchMock,
      onEvent: (event) => events.push(event),
      reconnectDelayMs: 60_000,
    });
    await vi.waitFor(() => {
      expect(events).toHaveLength(2);
    });
    expect(fetchMock.mock.calls[0]?.[0]).toBe("/api/channel/ch-1/direct/stream");
    expect(fetchMock.mock.calls[0]?.[1]?.headers).toMatchObject({
      Accept: "text/event-stream",
      [DEVICE_HEADER]: "pc-home-01",
    });
    expect(events[0]).toEqual({ type: "direct_state", channelId: "ch-1", activeTurn: null });
    expect(events[1]).toMatchObject({
      type: "direct_stream_delta",
      turnId: "t1",
      delta: "Hi",
      content: "Hi",
    });
    stopGate();

    // Desktop peer mode rewrites URL prefix
    resetRemoteContextForTest();
    selectDesktopPeer(desktopPeer({ targetId: "peer-9" }));
    fetchMock.mockResolvedValueOnce(makeSseResponse([]));
    const stopPeer = subscribeDirectStream("ch-1", {
      fetchImpl: fetchMock,
      onEvent: () => {},
      reconnectDelayMs: 60_000,
    });
    await vi.waitFor(() => {
      expect(fetchMock).toHaveBeenCalledTimes(2);
    });
    expect(fetchMock.mock.calls[1]?.[0]).toBe(
      "/local/remote-proxy/peer-9/api/channel/ch-1/direct/stream",
    );
    stopPeer();

    // 401 grant_revoked stops and notifies remote revocation listeners
    const revokedCodes: string[] = [];
    const unsubRevoked = onRemoteRevoked((code) => revokedCodes.push(code));
    fetchMock.mockResolvedValueOnce(
      new Response(JSON.stringify({ code: "grant_revoked" }), {
        status: 401,
        headers: { "Content-Type": "application/json" },
      }),
    );
    const stopRevoked = subscribeDirectStream("ch-1", {
      fetchImpl: fetchMock,
      onEvent: () => {},
      reconnectDelayMs: 10,
    });
    await vi.waitFor(() => {
      expect(revokedCodes).toEqual(["grant_revoked"]);
    });
    stopRevoked();
    unsubRevoked();
  });
});
