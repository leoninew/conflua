import { describe, expect, it, vi } from "vitest";

import {
  DARK_TERMINAL_THEME,
  LIGHT_TERMINAL_THEME,
  buildMemberTerminalUrl,
  canOpenMemberTerminal,
  connectMemberTerminal,
  createMemberTerminalClient,
  memberTerminalErrorKey,
  readDocumentResolvedTheme,
  resolveReadonlyTerminalTheme,
  type MemberTerminalSocket,
  type TerminalActivityEvent,
} from "@/services/memberTerminal";
import {
  activePeer,
  enableRemoteMode,
  onRemoteRevoked,
  resetRemoteContextForTest,
  selectDesktopPeer,
} from "@/services/remoteContext";
import { desktopPeer } from "../fixtures/desktopPeer";

class FakeSocket implements MemberTerminalSocket {
  binaryType: BinaryType = "blob";
  readyState = 0;
  onopen: ((event: Event) => void) | null = null;
  onmessage: ((event: MessageEvent) => void) | null = null;
  onerror: ((event: Event) => void) | null = null;
  onclose: ((event: CloseEvent) => void) | null = null;
  sent: string[] = [];
  closeCalls = 0;

  constructor(readonly url: string) {}

  send(data: string): void {
    this.sent.push(data);
  }

  close(): void {
    this.closeCalls += 1;
    this.readyState = 3;
  }

  emitOpen(): void {
    this.readyState = 1;
    this.onopen?.({} as Event);
  }

  emitMessage(data: unknown): void {
    this.onmessage?.({ data } as MessageEvent);
  }

  emitError(): void {
    this.onerror?.({} as Event);
  }

  emitClose(code = 1000, reason = "", wasClean = true): void {
    this.readyState = 3;
    this.onclose?.({ code, reason, wasClean } as CloseEvent);
  }
}

describe("memberTerminal service", () => {
  it("closes the old peer terminal and applies 4401 only to the active connection", () => {
    const sockets: FakeSocket[] = [];
    const client = createMemberTerminalClient(
      { roomId: "room", channelId: "ch", memberId: "member" },
      {},
      {
        baseUrl: "http://127.0.0.1/",
        createSocket: (url) => {
          const socket = new FakeSocket(url);
          sockets.push(socket);
          return socket;
        },
      },
    );
    try {
      selectDesktopPeer(desktopPeer());
      client.connect();
      expect(sockets[0].url).toBe(
        "ws://127.0.0.1/local/remote-proxy/peer%20%2F2/api/channel/ch/member/member/terminal/stream?format=events",
      );
      const oldClose = sockets[0].onclose;
      selectDesktopPeer(desktopPeer({ targetId: "other" }));
      client.connect();
      expect(sockets[0].closeCalls).toBe(1);
      oldClose?.({ code: 4401 } as CloseEvent);
      expect(activePeer.value?.status).toBe("authorized");
      sockets[1].emitClose(4401);
      expect(activePeer.value?.status).toBe("revoked");
    } finally {
      client.close();
      resetRemoteContextForTest();
    }
  });

  it("builds ws and wss URLs with format=events by default and supports explicit ansi mode", () => {
    expect(
      buildMemberTerminalUrl("room-1", "ch/1", "member/a b", "http://localhost:9080/rooms/1"),
    ).toBe(
      "ws://localhost:9080/api/channel/ch%2F1/member/member%2Fa%20b/terminal/stream?format=events",
    );

    expect(
      buildMemberTerminalUrl("room-1", "ch-2", "member-2", "https://conflua.example/rooms/1"),
    ).toBe("wss://conflua.example/api/channel/ch-2/member/member-2/terminal/stream?format=events");

    expect(
      buildMemberTerminalUrl(
        "room-1",
        "ch-2",
        "member-2",
        "https://conflua.example/rooms/1",
        "ansi",
      ),
    ).toBe("wss://conflua.example/api/channel/ch-2/member/member-2/terminal/stream");
  });

  it("checks terminal eligibility for active non-offline bound agent members", () => {
    for (const presence of ["available", "busy", "unknown"] as const) {
      expect(
        canOpenMemberTerminal({
          kind: "agent",
          deletedAt: null,
          sessionId: "session-codex",
          presence,
        }),
      ).toBe(true);
    }
    expect(
      canOpenMemberTerminal({
        kind: "agent",
        deletedAt: null,
        sessionId: "session-acp",
        presence: "offline",
      }),
    ).toBe(false);
    expect(
      canOpenMemberTerminal({
        kind: "agent",
        deletedAt: null,
        sessionId: null,
        presence: "available",
      }),
    ).toBe(false);
    expect(
      canOpenMemberTerminal({
        kind: "agent",
        deletedAt: "2026-11-29T00:00:00Z",
        sessionId: "session-1",
        presence: "available",
      }),
    ).toBe(false);
    expect(
      canOpenMemberTerminal({
        kind: "human",
        deletedAt: null,
        sessionId: null,
        presence: "available",
      }),
    ).toBe(false);
    expect(canOpenMemberTerminal(undefined)).toBe(false);
  });

  it("maps known terminal error codes and falls back to terminal_unavailable", () => {
    expect(memberTerminalErrorKey("member_not_found")).toBe("terminal.errors.member_not_found");
    expect(memberTerminalErrorKey("member_terminal_unsupported")).toBe(
      "terminal.errors.member_terminal_unsupported",
    );
    expect(memberTerminalErrorKey("terminal_limit_reached")).toBe(
      "terminal.errors.terminal_limit_reached",
    );
    expect(memberTerminalErrorKey("terminal_unavailable")).toBe(
      "terminal.errors.terminal_unavailable",
    );
    expect(memberTerminalErrorKey("disconnected")).toBe("terminal.errors.disconnected");
    expect(memberTerminalErrorKey("unknown_code")).toBe("terminal.errors.terminal_unavailable");
    expect(memberTerminalErrorKey(undefined)).toBe("terminal.errors.terminal_unavailable");
  });

  it("resolves light and dark terminal palettes from theme state and document root", () => {
    expect(resolveReadonlyTerminalTheme("light")).toEqual(LIGHT_TERMINAL_THEME);
    expect(resolveReadonlyTerminalTheme("dark")).toEqual(DARK_TERMINAL_THEME);
    expect(LIGHT_TERMINAL_THEME.background).toBe("#f5f7fa");
    expect(DARK_TERMINAL_THEME.background).toBe("#0f1115");

    expect(
      readDocumentResolvedTheme({
        dataset: { theme: "dark" },
        classList: { contains: () => false },
      }),
    ).toBe("dark");
    expect(
      readDocumentResolvedTheme({
        dataset: { theme: "light" },
        classList: { contains: () => false },
      }),
    ).toBe("light");
    expect(
      readDocumentResolvedTheme({
        dataset: {},
        classList: { contains: (name) => name === "dark" },
      }),
    ).toBe("dark");
    expect(
      readDocumentResolvedTheme({
        dataset: {},
        classList: { contains: () => false },
      }),
    ).toBe("light");
    expect(readDocumentResolvedTheme(null)).toBe("light");
  });

  it("dispatches events-protocol ready, snapshot, event, pong, error and close frames", () => {
    const sockets: FakeSocket[] = [];
    const onReady = vi.fn();
    const onSnapshot = vi.fn();
    const onEvent = vi.fn();
    const onOutput = vi.fn();
    const onError = vi.fn();
    const onPong = vi.fn();
    const onClose = vi.fn();

    const client = connectMemberTerminal(
      { roomId: "room-1", channelId: "ch-1", memberId: "m-1" },
      { onReady, onSnapshot, onEvent, onOutput, onError, onPong, onClose },
      {
        baseUrl: "http://127.0.0.1:9080/",
        createSocket: (url) => {
          const socket = new FakeSocket(url);
          sockets.push(socket);
          return socket;
        },
      },
    );

    expect(sockets).toHaveLength(1);
    const socket = sockets[0];
    expect(socket.binaryType).toBe("arraybuffer");
    expect(socket.url).toBe(
      "ws://127.0.0.1:9080/api/channel/ch-1/member/m-1/terminal/stream?format=events",
    );

    expect(client.ping("before-open")).toBe(false);
    socket.emitOpen();
    expect(client.ping("n-1")).toBe(true);
    expect(socket.sent).toEqual([JSON.stringify({ type: "ping", nonce: "n-1" })]);

    socket.emitMessage(
      JSON.stringify({
        type: "ready",
        protocol: "events",
        runtime: "codex",
        sessionId: "sess-1",
        hasHistory: true,
      }),
    );
    expect(onReady).toHaveBeenCalledWith({
      protocol: "events",
      runtime: "codex",
      sessionId: "sess-1",
      hasHistory: true,
    });

    const snapshotEvents: TerminalActivityEvent[] = [
      {
        seq: 1,
        ts: "2026-12-15T12:30:00.000Z",
        type: "turn_started",
        turnId: "turn-1",
        prompt: "Run tests",
      },
    ];
    socket.emitMessage(
      JSON.stringify({
        type: "snapshot",
        events: [...snapshotEvents, { seq: "bad", type: "turn_started" }],
      }),
    );
    expect(onSnapshot).toHaveBeenCalledWith(snapshotEvents);

    const liveEvent: TerminalActivityEvent = {
      seq: 2,
      ts: "2026-12-15T12:30:01.000Z",
      type: "assistant_delta",
      turnId: "turn-1",
      itemId: "msg-1",
      delta: "All green",
    };
    socket.emitMessage(JSON.stringify({ type: "event", event: liveEvent }));
    expect(onEvent).toHaveBeenCalledWith(liveEvent);

    // Ignores malformed event/snapshot payloads and malformed JSON safely
    socket.emitMessage(JSON.stringify({ type: "event", event: { seq: 3, type: "unknown_type" } }));
    socket.emitMessage(JSON.stringify({ type: "snapshot", events: "invalid" }));
    socket.emitMessage("{not-json");
    expect(onEvent).toHaveBeenCalledTimes(1);
    expect(onSnapshot).toHaveBeenCalledTimes(1);

    socket.emitMessage(JSON.stringify({ type: "pong", nonce: "n-1" }));
    expect(onPong).toHaveBeenCalledWith("n-1");

    socket.emitMessage(
      JSON.stringify({
        type: "error",
        code: "terminal_limit_reached",
        message: "Too many connections",
      }),
    );
    expect(onError).toHaveBeenCalledWith("terminal_limit_reached", "Too many connections");

    socket.emitClose(4429, "limit", true);
    expect(onClose).toHaveBeenCalledWith({
      code: 4429,
      reason: "limit",
      wasClean: true,
      hadError: true,
    });
  });

  it("falls back to ansi protocol when legacy ready frame omits protocol and dispatches binary output", () => {
    const sockets: FakeSocket[] = [];
    const onReady = vi.fn();
    const onOutput = vi.fn();

    connectMemberTerminal(
      { roomId: "room-1", channelId: "ch-1", memberId: "m-1" },
      { onReady, onOutput },
      {
        baseUrl: "http://127.0.0.1:9080/",
        createSocket: (url) => {
          const socket = new FakeSocket(url);
          sockets.push(socket);
          return socket;
        },
      },
    );

    const socket = sockets[0];
    socket.emitMessage(
      JSON.stringify({
        type: "ready",
        runtime: "antigravity",
        sessionId: "sess-legacy",
        hasHistory: true,
      }),
    );
    expect(onReady).toHaveBeenCalledWith({
      protocol: "ansi",
      runtime: "antigravity",
      sessionId: "sess-legacy",
      hasHistory: true,
    });

    const bytes = new Uint8Array([0x1b, 0x5b, 0x33, 0x32, 0x6d, 0x6f, 0x6b]);
    socket.emitMessage(bytes.buffer);
    socket.emitMessage(new ArrayBuffer(0));
    expect(onOutput).toHaveBeenCalledTimes(1);
    expect(Array.from(onOutput.mock.calls[0][0] as Uint8Array)).toEqual(Array.from(bytes));
  });

  it("isolates stale socket callbacks across reconnects and idempotent close()", () => {
    const sockets: FakeSocket[] = [];
    const onReady = vi.fn();
    const onOutput = vi.fn();
    const onEvent = vi.fn();
    const onError = vi.fn();
    const onClose = vi.fn();

    const client = createMemberTerminalClient(
      { roomId: "room-1", channelId: "ch-1", memberId: "m-1" },
      { onReady, onOutput, onEvent, onError, onClose },
      {
        baseUrl: "http://localhost:9080/",
        createSocket: (url) => {
          const socket = new FakeSocket(url);
          sockets.push(socket);
          return socket;
        },
      },
    );

    client.connect();
    const first = sockets[0];
    const staleOnMessage = first.onmessage;
    const staleOnClose = first.onclose;
    expect(client.generation).toBe(1);

    // Reconnect increments generation and closes the previous socket
    client.connect();
    const second = sockets[1];
    expect(client.generation).toBe(2);
    expect(first.closeCalls).toBe(1);

    // Even if stale handlers fire late, they are completely ignored
    staleOnMessage?.({
      data: JSON.stringify({
        type: "ready",
        protocol: "events",
        runtime: "codex",
        sessionId: "old",
        hasHistory: false,
      }),
    } as MessageEvent);
    staleOnMessage?.({
      data: JSON.stringify({
        type: "event",
        event: {
          seq: 1,
          ts: "2026-12-15T12:30:00.000Z",
          type: "turn_started",
          turnId: "stale-turn",
        },
      }),
    } as MessageEvent);
    staleOnMessage?.({ data: new Uint8Array([65]).buffer } as MessageEvent);
    staleOnClose?.({ code: 1006, reason: "", wasClean: false } as CloseEvent);

    expect(onReady).not.toHaveBeenCalled();
    expect(onOutput).not.toHaveBeenCalled();
    expect(onEvent).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();

    // Active socket still works normally
    second.emitMessage(new Uint8Array([66, 67]).buffer);
    expect(onOutput).toHaveBeenCalledTimes(1);
    expect(Array.from(onOutput.mock.calls[0][0] as Uint8Array)).toEqual([66, 67]);

    // Closing is idempotent and suppresses late events on the active socket
    const secondOnMessage = second.onmessage;
    const secondOnClose = second.onclose;
    client.close();
    client.close();
    expect(second.closeCalls).toBe(1);

    secondOnMessage?.({ data: new Uint8Array([68]).buffer } as MessageEvent);
    secondOnClose?.({ code: 1000, reason: "", wasClean: true } as CloseEvent);
    expect(onOutput).toHaveBeenCalledTimes(1);
    expect(onClose).not.toHaveBeenCalled();
  });

  it("appends ?format=events&device= in remote mode and closes on grant revocation", () => {
    try {
      enableRemoteMode("pc-home-01");
      expect(
        buildMemberTerminalUrl("room-1", "ch-2", "member-2", "https://gate.example/rooms/1"),
      ).toBe(
        "wss://gate.example/api/channel/ch-2/member/member-2/terminal/stream?format=events&device=pc-home-01",
      );

      const sockets: FakeSocket[] = [];
      const revoked: string[] = [];
      const unsubscribe = onRemoteRevoked((code) => revoked.push(code));
      connectMemberTerminal(
        { roomId: "room-1", channelId: "ch-2", memberId: "member-2" },
        {},
        {
          baseUrl: "https://gate.example/",
          createSocket: (url) => {
            const socket = new FakeSocket(url);
            sockets.push(socket);
            return socket;
          },
        },
      );
      sockets[0].emitOpen();
      sockets[0].emitMessage(JSON.stringify({ type: "error", code: "grant_revoked", message: "" }));

      expect(revoked).toEqual(["grant_revoked"]);
      expect(sockets[0].closeCalls).toBe(1);
      unsubscribe();
    } finally {
      resetRemoteContextForTest();
    }
  });
});
