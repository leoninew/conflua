import { roomResourcePath } from "@/domains/channel/channelRoutes";
import {
  captureRemoteTarget,
  notifyRemoteRevoked,
  onRemoteInstanceChange,
  onRemoteRevoked,
  resolveTargetWsUrl,
  type RemoteRevocationTarget,
} from "@/services/remoteContext";
import type { AgentRuntime, Member } from "@/services/roomApi";
import { isAgentRuntime } from "@/services/runtimeRegistry";
import {
  isTerminalStreamProtocol,
  parseTerminalActivityEvent,
  parseTerminalActivityEvents,
  type TerminalActivityEvent,
  type TerminalStreamProtocol,
} from "@/services/terminal/activityEvents";

export type MemberTerminalReady = {
  protocol: TerminalStreamProtocol;
  runtime: AgentRuntime;
  sessionId: string;
  hasHistory: boolean;
};

export type MemberTerminalCloseInfo = {
  code: number;
  reason: string;
  wasClean: boolean;
  hadError: boolean;
};

export type MemberTerminalCallbacks = {
  onReady?: (info: MemberTerminalReady) => void;
  onSnapshot?: (events: TerminalActivityEvent[]) => void;
  onEvent?: (event: TerminalActivityEvent) => void;
  onOutput?: (bytes: Uint8Array) => void;
  onError?: (code: string, message: string) => void;
  onPong?: (nonce: string) => void;
  onClose?: (info: MemberTerminalCloseInfo) => void;
};

export type MemberTerminalSocket = {
  binaryType: BinaryType;
  readonly readyState: number;
  onopen: ((event: Event) => void) | null;
  onmessage: ((event: MessageEvent) => void) | null;
  onerror: ((event: Event) => void) | null;
  onclose: ((event: CloseEvent) => void) | null;
  send: (data: string) => void;
  close: (code?: number, reason?: string) => void;
};

export type MemberTerminalTarget = {
  roomId: string;
  channelId: string;
  memberId: string;
};

export type MemberTerminalOptions = {
  baseUrl?: string;
  format?: TerminalStreamProtocol;
  createSocket?: (url: string) => MemberTerminalSocket;
};

export type MemberTerminalClient = {
  connect: () => void;
  ping: (nonce: string) => boolean;
  close: () => void;
  readonly generation: number;
};

const WS_CONNECTING = 0;
const WS_OPEN = 1;

const KNOWN_TERMINAL_ERROR_CODES = new Set([
  "member_not_found",
  "member_terminal_unsupported",
  "terminal_limit_reached",
  "terminal_unavailable",
  "disconnected",
]);

export function canOpenMemberTerminal(
  member: Pick<Member, "kind" | "deletedAt" | "sessionId" | "presence"> | null | undefined,
): boolean {
  return Boolean(
    member &&
    member.kind === "agent" &&
    !member.deletedAt &&
    member.sessionId &&
    member.presence !== "offline",
  );
}

export function memberTerminalErrorKey(code?: string | null): string {
  if (code && KNOWN_TERMINAL_ERROR_CODES.has(code)) {
    return `terminal.errors.${code}`;
  }
  return "terminal.errors.terminal_unavailable";
}

export function buildMemberTerminalUrl(
  roomId: string,
  channelId: string,
  memberId: string,
  baseUrl?: string,
  format: TerminalStreamProtocol = "events",
): string {
  const originBase =
    baseUrl ?? (typeof window !== "undefined" ? window.location.href : "http://localhost/");
  const path = roomResourcePath(
    roomId,
    channelId,
    `/member/${encodeURIComponent(memberId)}/terminal/stream`,
  );
  const url = new URL(path, originBase);
  url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
  if (format === "events") {
    url.searchParams.set("format", "events");
  }
  return resolveTargetWsUrl(url).toString();
}

function parseControlFrame(
  raw: string,
  callbacks: MemberTerminalCallbacks,
  markError: () => void,
  remoteTarget?: RemoteRevocationTarget,
): void {
  let payload: unknown;
  try {
    payload = JSON.parse(raw);
  } catch {
    return;
  }
  if (!payload || typeof payload !== "object") {
    return;
  }
  const frame = payload as Record<string, unknown>;
  if (frame.type === "ready") {
    if (
      isAgentRuntime(frame.runtime) &&
      typeof frame.sessionId === "string" &&
      typeof frame.hasHistory === "boolean"
    ) {
      const protocol: TerminalStreamProtocol = isTerminalStreamProtocol(frame.protocol)
        ? frame.protocol
        : "ansi";
      callbacks.onReady?.({
        protocol,
        runtime: frame.runtime,
        sessionId: frame.sessionId,
        hasHistory: frame.hasHistory,
      });
    }
    return;
  }
  if (frame.type === "snapshot") {
    if (Array.isArray(frame.events)) {
      callbacks.onSnapshot?.(parseTerminalActivityEvents(frame.events));
    }
    return;
  }
  if (frame.type === "event") {
    const parsed = parseTerminalActivityEvent(frame.event);
    if (parsed) {
      callbacks.onEvent?.(parsed);
    }
    return;
  }
  if (frame.type === "error") {
    const code = typeof frame.code === "string" ? frame.code : "terminal_unavailable";
    const message = typeof frame.message === "string" ? frame.message : "";
    markError();
    callbacks.onError?.(code, message);
    if (code === "grant_revoked" || code === "grant_missing") {
      notifyRemoteRevoked(code, remoteTarget);
    }
    return;
  }
  if (frame.type === "pong" && typeof frame.nonce === "string") {
    callbacks.onPong?.(frame.nonce);
  }
}

export function createMemberTerminalClient(
  target: MemberTerminalTarget,
  callbacks: MemberTerminalCallbacks,
  options: MemberTerminalOptions = {},
): MemberTerminalClient {
  let connectionGeneration = 0;
  let activeSocket: MemberTerminalSocket | undefined;
  let unsubscribeRevoked: (() => void) | undefined;
  let unsubscribeInstanceChange: (() => void) | undefined;

  function clearRevokedListener(): void {
    unsubscribeRevoked?.();
    unsubscribeRevoked = undefined;
    unsubscribeInstanceChange?.();
    unsubscribeInstanceChange = undefined;
  }

  function detachAndCloseSocket(socket: MemberTerminalSocket | undefined): void {
    if (!socket) {
      return;
    }
    socket.onopen = null;
    socket.onmessage = null;
    socket.onerror = null;
    socket.onclose = null;
    if (socket.readyState === WS_CONNECTING || socket.readyState === WS_OPEN) {
      try {
        socket.close();
      } catch {
        // Ignore close errors from already-closing sockets.
      }
    }
  }

  function connect(): void {
    const currentGeneration = ++connectionGeneration;
    clearRevokedListener();
    detachAndCloseSocket(activeSocket);
    activeSocket = undefined;

    const remoteTarget = captureRemoteTarget();
    const url = buildMemberTerminalUrl(
      target.roomId,
      target.channelId,
      target.memberId,
      options.baseUrl,
      options.format ?? "events",
    );
    const socket = options.createSocket
      ? options.createSocket(url)
      : (new WebSocket(url) as unknown as MemberTerminalSocket);
    socket.binaryType = "arraybuffer";
    activeSocket = socket;
    unsubscribeRevoked = onRemoteRevoked(() => {
      close();
    });
    unsubscribeInstanceChange = onRemoteInstanceChange(() => {
      close();
    });

    let hadError = false;
    const isCurrent = () => currentGeneration === connectionGeneration && activeSocket === socket;

    socket.onmessage = (event: MessageEvent) => {
      if (!isCurrent()) {
        return;
      }
      const data: unknown = event.data;
      if (data instanceof ArrayBuffer) {
        if (data.byteLength > 0) {
          callbacks.onOutput?.(new Uint8Array(data));
        }
        return;
      }
      if (ArrayBuffer.isView(data)) {
        if (data.byteLength > 0) {
          callbacks.onOutput?.(new Uint8Array(data.buffer, data.byteOffset, data.byteLength));
        }
        return;
      }
      if (typeof Blob !== "undefined" && data instanceof Blob) {
        void data.arrayBuffer().then((buffer) => {
          if (isCurrent() && buffer.byteLength > 0) {
            callbacks.onOutput?.(new Uint8Array(buffer));
          }
        });
        return;
      }
      if (typeof data === "string") {
        parseControlFrame(
          data,
          callbacks,
          () => {
            hadError = true;
          },
          remoteTarget,
        );
      }
    };

    socket.onerror = () => {
      if (!isCurrent()) {
        return;
      }
      if (socket.readyState === WS_CONNECTING || socket.readyState === WS_OPEN) {
        try {
          socket.close();
        } catch {
          // Ignore close errors.
        }
      }
    };

    socket.onclose = (event: CloseEvent) => {
      if (!isCurrent()) {
        return;
      }
      clearRevokedListener();
      activeSocket = undefined;
      callbacks.onClose?.({
        code: typeof event?.code === "number" ? event.code : 1006,
        reason: typeof event?.reason === "string" ? event.reason : "",
        wasClean: Boolean(event?.wasClean),
        hadError,
      });
      if (
        event?.code === 4401 ||
        event?.reason === "grant_revoked" ||
        event?.reason === "grant_missing"
      ) {
        notifyRemoteRevoked(
          event.reason === "grant_missing" ? "grant_missing" : "grant_revoked",
          remoteTarget,
        );
      }
    };
  }

  function ping(nonce: string): boolean {
    if (!activeSocket || activeSocket.readyState !== WS_OPEN) {
      return false;
    }
    try {
      activeSocket.send(JSON.stringify({ type: "ping", nonce }));
      return true;
    } catch {
      return false;
    }
  }

  function close(): void {
    connectionGeneration += 1;
    clearRevokedListener();
    const previous = activeSocket;
    activeSocket = undefined;
    detachAndCloseSocket(previous);
  }

  return {
    connect,
    ping,
    close,
    get generation() {
      return connectionGeneration;
    },
  };
}

export function connectMemberTerminal(
  target: MemberTerminalTarget,
  callbacks: MemberTerminalCallbacks,
  options: MemberTerminalOptions = {},
): MemberTerminalClient {
  const client = createMemberTerminalClient(target, callbacks, options);
  client.connect();
  return client;
}
