import { afterEach, describe, expect, it, vi } from "vitest";

import {
  DESKTOP_EVENTS_PATH,
  DESKTOP_TOKEN_HEADER,
  SseParser,
  dispatchDesktopEvent,
  startDesktopEventStream,
} from "@/services/shell/desktopEvents";

function createReadableStreamFromChunks(chunks: string[]): ReadableStream<Uint8Array> {
  const encoder = new TextEncoder();
  return new ReadableStream<Uint8Array>({
    start(controller) {
      for (const chunk of chunks) {
        controller.enqueue(encoder.encode(chunk));
      }
      controller.close();
    },
  });
}

function createEventWindow() {
  const listeners = new Map<string, Set<(event: Event) => void>>();
  return {
    __confluaRemoteAccessUpdated: undefined as (() => void) | undefined,
    addEventListener(type: string, listener: (event: Event) => void) {
      let set = listeners.get(type);
      if (!set) {
        set = new Set();
        listeners.set(type, set);
      }
      set.add(listener);
    },
    removeEventListener(type: string, listener: (event: Event) => void) {
      listeners.get(type)?.delete(listener);
    },
    dispatchEvent(event: Event) {
      for (const listener of listeners.get(event.type) ?? []) {
        listener(event);
      }
      return true;
    },
  };
}

describe("desktopEvents SSE bridge", () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("parses chunked SSE streams including CRLF splits, comments, ids, and multiline data", () => {
    const parser = new SseParser();
    const collected = [
      ...parser.push(": connected\n\n"),
      ...parser.push(": ping\n\n"),
      ...parser.push(": heartbeat\r\n"),
      ...parser.push("event: conflua-app-update-state\r"),
      ...parser.push('\nid: 7\ndata: {"status":\n'),
      ...parser.push('data: "available"}\n\n'),
      ...parser.push("event: custom\ndata: trailing"),
    ];
    collected.push(...parser.finish());

    expect(collected).toEqual([
      {
        event: "conflua-app-update-state",
        id: "7",
        data: '{"status":\n"available"}',
      },
      {
        event: "custom",
        id: "7",
        data: "trailing",
      },
    ]);
  });

  it("dispatches CustomEvent and remote-access hook for SSE events and message envelopes", () => {
    const win = createEventWindow();
    const remoteHook = vi.fn();
    win.__confluaRemoteAccessUpdated = remoteHook;
    vi.stubGlobal("window", win);

    const received: Array<{ type: string; detail: unknown }> = [];
    win.addEventListener("conflua-app-update-state", (event) => {
      received.push({ type: event.type, detail: (event as CustomEvent).detail });
    });

    dispatchDesktopEvent({
      event: "conflua-app-update-state",
      data: JSON.stringify({ platform: "desktop", status: "downloading", progress: 42 }),
    });
    expect(received).toEqual([
      {
        type: "conflua-app-update-state",
        detail: { platform: "desktop", status: "downloading", progress: 42 },
      },
    ]);

    dispatchDesktopEvent({
      event: "conflua-remote-access-updated",
      data: "{}",
    });
    expect(remoteHook).toHaveBeenCalledTimes(1);

    dispatchDesktopEvent({
      event: "message",
      data: JSON.stringify({ event: "conflua-remote-access-updated", detail: { ok: true } }),
    });
    expect(remoteHook).toHaveBeenCalledTimes(2);
  });

  it("streams SSE with X-Conflua-Desktop-Token header only and reconnects with exponential backoff", async () => {
    vi.useFakeTimers();
    const win = createEventWindow();
    vi.stubGlobal("window", win);

    const onEvent = vi.fn();
    const fetchMock = vi
      .fn<typeof fetch>()
      .mockResolvedValueOnce(
        new Response(
          createReadableStreamFromChunks([
            'event: conflua-app-update-state\ndata: {"status":"checking"}\n\n',
          ]),
          { status: 200, headers: { "Content-Type": "text/event-stream" } },
        ),
      )
      .mockRejectedValueOnce(new Error("temporary disconnect"))
      .mockResolvedValueOnce(
        new Response(null, {
          status: 503,
        }),
      )
      .mockResolvedValueOnce(
        new Response(
          new ReadableStream<Uint8Array>({
            start(controller) {
              controller.enqueue(
                new TextEncoder().encode("event: conflua-remote-access-updated\ndata: {}\n\n"),
              );
              // Keep open until aborted by handle.stop()
            },
          }),
          { status: 200, headers: { "Content-Type": "text/event-stream" } },
        ),
      );

    const handle = startDesktopEventStream({
      baseDelayMs: 100,
      maxDelayMs: 400,
      fetchImpl: fetchMock,
      getToken: () => "sse-secret",
      onEvent,
    });

    // Initial connection
    await vi.waitFor(() => expect(onEvent).toHaveBeenCalledTimes(1));
    const [firstUrl, firstInit] = fetchMock.mock.calls[0];
    expect(String(firstUrl)).toBe(DESKTOP_EVENTS_PATH);
    expect(String(firstUrl)).not.toContain("sse-secret");
    expect((firstInit?.headers as Record<string, string>)[DESKTOP_TOKEN_HEADER]).toBe("sse-secret");
    expect((firstInit?.headers as Record<string, string>).Accept).toBe("text/event-stream");

    // Reconnect #1 after stream EOF (100ms) -> network error
    await vi.advanceTimersByTimeAsync(100);
    expect(fetchMock).toHaveBeenCalledTimes(2);

    // Reconnect #2 after backoff (200ms) -> 503
    await vi.advanceTimersByTimeAsync(200);
    expect(fetchMock).toHaveBeenCalledTimes(3);

    // Reconnect #3 after capped backoff (400ms) -> success
    await vi.advanceTimersByTimeAsync(400);
    await vi.waitFor(() => expect(onEvent).toHaveBeenCalledTimes(2));
    expect(onEvent).toHaveBeenLastCalledWith({
      event: "conflua-remote-access-updated",
      data: "{}",
    });

    // Stopping cancels further reconnects
    handle.stop();
    await vi.advanceTimersByTimeAsync(5000);
    expect(fetchMock).toHaveBeenCalledTimes(4);
  });

  it("stops retrying on 401/403 authentication errors", async () => {
    vi.useFakeTimers();
    const win = createEventWindow();
    vi.stubGlobal("window", win);

    const fetchMock = vi.fn<typeof fetch>().mockResolvedValue(new Response(null, { status: 401 }));
    startDesktopEventStream({
      baseDelayMs: 50,
      maxDelayMs: 200,
      fetchImpl: fetchMock,
      getToken: () => "bad-token",
    });

    await vi.waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(1));
    await vi.advanceTimersByTimeAsync(1000);
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });
});
