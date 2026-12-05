import { computed, onScopeDispose, ref, watch, type ComputedRef, type Ref } from "vue";

import { roomResourcePath } from "@/domains/channel/channelRoutes";
import {
  appendRemoteInstanceQuery,
  getActiveInstanceId,
  getRemoteSessionGeneration,
  notifyRemoteRevoked,
  onRemoteInstanceChange,
  onRemoteRevoked,
  type RemoteRevocationTarget,
} from "@/services/remoteContext";
import type { AgentRuntime, Member } from "@/services/roomApi";
import { isAgentRuntime } from "@/services/runtimeRegistry";
import type { ResolvedTheme } from "@/theme";

export type MemberTerminalReady = {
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
  createSocket?: (url: string) => MemberTerminalSocket;
};

export type MemberTerminalClient = {
  connect: () => void;
  ping: (nonce: string) => boolean;
  close: () => void;
  readonly generation: number;
};

export type TerminalTheme = {
  background: string;
  foreground: string;
  cursor: string;
  selectionBackground: string;
  black: string;
  red: string;
  green: string;
  yellow: string;
  blue: string;
  magenta: string;
  cyan: string;
  white: string;
  brightBlack: string;
  brightRed: string;
  brightGreen: string;
  brightYellow: string;
  brightBlue: string;
  brightMagenta: string;
  brightCyan: string;
  brightWhite: string;
};

export type ReadonlyTerminalOptions = {
  disableStdin: true;
  cursorBlink: false;
  cursorInactiveStyle: "none";
  scrollback: number;
  fontSize: number;
  fontFamily: string;
  theme: TerminalTheme;
};

export type ReadonlyTerminalLike<TAddon extends FitAddonLike = FitAddonLike> = {
  options: { theme?: Partial<TerminalTheme> };
  loadAddon: (addon: TAddon) => void;
  open: (element: HTMLElement) => void;
  write: (data: string | Uint8Array, callback?: () => void) => void;
  clear: () => void;
  reset: () => void;
  dispose: () => void;
};

export type FitAddonLike = {
  fit: () => void;
};

export type ResizeObserverLike = {
  observe: (target: Element) => void;
  disconnect: () => void;
};

export type ThemeDocumentRoot = {
  dataset?: { theme?: string };
  classList?: Pick<DOMTokenList, "contains">;
};

export type MutationObserverLike = {
  observe: (target: Node, options?: MutationObserverInit) => void;
  disconnect: () => void;
};

export type ReadonlyTerminalViewportDeps<TAddon extends FitAddonLike = FitAddonLike> = {
  createTerminal: (options: ReadonlyTerminalOptions) => ReadonlyTerminalLike<TAddon>;
  createFitAddon: () => TAddon;
  createResizeObserver?: (callback: () => void) => ResizeObserverLike | undefined;
  initialTheme?: ResolvedTheme;
  fontsReady?: Promise<unknown> | null;
  resizeDebounceMs?: number;
  maxPendingBytes?: number;
};

export type ReadonlyTerminalViewport = {
  open: (element: HTMLElement) => void;
  write: (chunk: Uint8Array) => boolean;
  setTheme: (theme: ResolvedTheme) => void;
  clear: () => void;
  reset: () => void;
  fit: () => void;
  pendingBytes: () => number;
  dispose: () => void;
};

export type MemberTerminalStatus =
  "idle" | "connecting" | "waiting" | "streaming" | "error" | "disconnected";

export const HIDE_CURSOR_SEQUENCE = "\u001b[?25l";
export const MAX_TERMINAL_PENDING_BYTES = 4 * 1024 * 1024;
export const TERMINAL_RESIZE_DEBOUNCE_MS = 80;

export const LIGHT_TERMINAL_THEME: TerminalTheme = {
  background: "#f5f7fa",
  foreground: "#0f172a",
  cursor: "#0f172a",
  selectionBackground: "#dbeafe",
  black: "#0f172a",
  red: "#dc2626",
  green: "#047857",
  yellow: "#b45309",
  blue: "#2563eb",
  magenta: "#7e22ce",
  cyan: "#0e7490",
  white: "#334155",
  brightBlack: "#64748b",
  brightRed: "#b91c1c",
  brightGreen: "#059669",
  brightYellow: "#a16207",
  brightBlue: "#1d4ed8",
  brightMagenta: "#9333ea",
  brightCyan: "#0891b2",
  brightWhite: "#0f172a",
};

export const DARK_TERMINAL_THEME: TerminalTheme = {
  background: "#0f1115",
  foreground: "#e6edf3",
  cursor: "#e6edf3",
  selectionBackground: "#1e3a5f",
  black: "#171b21",
  red: "#f87171",
  green: "#34d399",
  yellow: "#fbbf24",
  blue: "#60a5fa",
  magenta: "#c084fc",
  cyan: "#22d3ee",
  white: "#e6edf3",
  brightBlack: "#8b949e",
  brightRed: "#fca5a5",
  brightGreen: "#6ee7b7",
  brightYellow: "#fde047",
  brightBlue: "#93c5fd",
  brightMagenta: "#d8b4fe",
  brightCyan: "#67e8f9",
  brightWhite: "#f8fafc",
};

export const READONLY_TERMINAL_THEME: TerminalTheme = DARK_TERMINAL_THEME;

export function resolveReadonlyTerminalTheme(theme: ResolvedTheme): TerminalTheme {
  return theme === "dark" ? DARK_TERMINAL_THEME : LIGHT_TERMINAL_THEME;
}

export function readDocumentResolvedTheme(
  root: ThemeDocumentRoot | null | undefined = typeof document !== "undefined"
    ? document.documentElement
    : undefined,
): ResolvedTheme {
  if (!root) {
    return "light";
  }
  if (root.dataset?.theme === "dark") {
    return "dark";
  }
  if (root.dataset?.theme === "light") {
    return "light";
  }
  return root.classList?.contains("dark") ? "dark" : "light";
}

export function createReadonlyTerminalOptions(
  theme: ResolvedTheme = readDocumentResolvedTheme(),
): ReadonlyTerminalOptions {
  return {
    disableStdin: true,
    cursorBlink: false,
    cursorInactiveStyle: "none",
    scrollback: 5000,
    fontSize: 13,
    fontFamily: "Cascadia Mono, Cascadia Code, Consolas, Liberation Mono, monospace",
    theme: { ...resolveReadonlyTerminalTheme(theme) },
  };
}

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
  appendRemoteInstanceQuery(url);
  return url.toString();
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
      callbacks.onReady?.({
        runtime: frame.runtime,
        sessionId: frame.sessionId,
        hasHistory: frame.hasHistory,
      });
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

    const remoteTarget: RemoteRevocationTarget = {
      instanceId: getActiveInstanceId(),
      generation: getRemoteSessionGeneration(),
    };
    const url = buildMemberTerminalUrl(
      target.roomId,
      target.channelId,
      target.memberId,
      options.baseUrl,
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

export function createReadonlyTerminalViewport<TAddon extends FitAddonLike = FitAddonLike>(
  deps: ReadonlyTerminalViewportDeps<TAddon>,
): ReadonlyTerminalViewport {
  const terminal = deps.createTerminal(
    createReadonlyTerminalOptions(deps.initialTheme ?? readDocumentResolvedTheme()),
  );
  const fitAddon = deps.createFitAddon();
  const resizeDebounceMs = deps.resizeDebounceMs ?? TERMINAL_RESIZE_DEBOUNCE_MS;
  const maxPendingBytes = deps.maxPendingBytes ?? MAX_TERMINAL_PENDING_BYTES;

  terminal.loadAddon(fitAddon);

  const writeQueue: Uint8Array[] = [];
  let pending = 0;
  let writing = false;
  let pendingReset = false;
  let disposed = false;
  let opened = false;
  let observer: ResizeObserverLike | undefined;
  let resizeTimer: ReturnType<typeof setTimeout> | undefined;

  function hideCursor(): void {
    if (!disposed) {
      terminal.write(HIDE_CURSOR_SEQUENCE);
    }
  }

  function applyPendingReset(): void {
    if (disposed || !pendingReset || writing) {
      return;
    }
    pendingReset = false;
    terminal.reset();
    hideCursor();
  }

  function drainWrites(): void {
    if (disposed || writing || pendingReset) {
      return;
    }
    const next = writeQueue.shift();
    if (!next) {
      return;
    }
    writing = true;
    terminal.write(next, () => {
      writing = false;
      pending = Math.max(0, pending - next.byteLength);
      if (disposed) {
        return;
      }
      if (pendingReset) {
        applyPendingReset();
      } else if (writeQueue.length === 0) {
        hideCursor();
      }
      drainWrites();
    });
  }

  function fit(): void {
    if (disposed || !opened) {
      return;
    }
    try {
      fitAddon.fit();
    } catch {
      // Ignore fit errors when host geometry is not yet measurable.
    }
  }

  function scheduleFit(): void {
    if (disposed || !opened) {
      return;
    }
    if (resizeTimer !== undefined) {
      clearTimeout(resizeTimer);
    }
    resizeTimer = setTimeout(() => {
      resizeTimer = undefined;
      fit();
    }, resizeDebounceMs);
  }

  return {
    open(element: HTMLElement) {
      if (disposed || opened) {
        return;
      }
      opened = true;
      terminal.open(element);
      hideCursor();
      fit();

      const createObserver =
        deps.createResizeObserver ??
        ((callback: () => void) =>
          typeof ResizeObserver !== "undefined" ? new ResizeObserver(callback) : undefined);
      observer = createObserver(() => {
        scheduleFit();
      });
      observer?.observe(element);

      const fontsReady =
        deps.fontsReady !== undefined
          ? deps.fontsReady
          : typeof document !== "undefined"
            ? document.fonts?.ready
            : undefined;
      if (fontsReady) {
        void fontsReady
          .then(() => {
            if (!disposed) {
              fit();
            }
          })
          .catch(() => {
            // Ignore font readiness rejections.
          });
      }
    },
    write(chunk: Uint8Array): boolean {
      if (disposed || chunk.byteLength === 0) {
        return false;
      }
      if (pending + chunk.byteLength > maxPendingBytes) {
        return false;
      }
      const copy = new Uint8Array(chunk);
      writeQueue.push(copy);
      pending += copy.byteLength;
      drainWrites();
      return true;
    },
    setTheme(theme: ResolvedTheme) {
      if (disposed) {
        return;
      }
      terminal.options.theme = { ...resolveReadonlyTerminalTheme(theme) };
    },
    clear() {
      if (disposed) {
        return;
      }
      terminal.clear();
      hideCursor();
    },
    reset() {
      if (disposed) {
        return;
      }
      writeQueue.length = 0;
      pending = 0;
      pendingReset = true;
      applyPendingReset();
      drainWrites();
    },
    fit,
    pendingBytes() {
      return pending;
    },
    dispose() {
      if (disposed) {
        return;
      }
      disposed = true;
      writeQueue.length = 0;
      pending = 0;
      pendingReset = false;
      if (resizeTimer !== undefined) {
        clearTimeout(resizeTimer);
        resizeTimer = undefined;
      }
      observer?.disconnect();
      observer = undefined;
      terminal.dispose();
    },
  };
}

export type MemberTerminalDrawerSource = {
  open: () => boolean;
  roomId: () => string;
  channelId: () => string;
  member: () => Member | undefined;
  runtime: () => AgentRuntime | undefined;
  hostElement: Ref<HTMLElement | null>;
};

export type MemberTerminalDrawerDeps = {
  createViewport: (initialTheme: ResolvedTheme) => ReadonlyTerminalViewport;
  connect?: (
    target: MemberTerminalTarget,
    callbacks: MemberTerminalCallbacks,
  ) => MemberTerminalClient;
  themeRoot?: ThemeDocumentRoot | null;
  createMutationObserver?: (callback: () => void) => MutationObserverLike | undefined;
};

export type MemberTerminalDrawerController = {
  status: Ref<MemberTerminalStatus>;
  errorCode: Ref<string | null>;
  errorMessage: Ref<string>;
  errorKey: ComputedRef<string>;
  hasOutput: Ref<boolean>;
  resolvedRuntime: ComputedRef<AgentRuntime | undefined>;
  isFullscreen: Ref<boolean>;
  clear: () => void;
  reconnect: () => void;
  toggleFullscreen: () => void;
  fit: () => void;
  dispose: () => void;
};

export function useMemberTerminalDrawer(
  source: MemberTerminalDrawerSource,
  deps: MemberTerminalDrawerDeps,
): MemberTerminalDrawerController {
  const status = ref<MemberTerminalStatus>("idle");
  const errorCode = ref<string | null>(null);
  const errorMessage = ref("");
  const hasOutput = ref(false);
  const readyRuntime = ref<AgentRuntime>();
  const isFullscreen = ref(false);

  const errorKey = computed(() =>
    status.value === "disconnected"
      ? "terminal.errors.disconnected"
      : memberTerminalErrorKey(errorCode.value),
  );
  const resolvedRuntime = computed(() => readyRuntime.value ?? source.runtime());

  let viewport: ReadonlyTerminalViewport | undefined;
  let client: MemberTerminalClient | undefined;
  let themeObserver: MutationObserverLike | undefined;
  let appliedTheme: ResolvedTheme | undefined;
  let streamEpoch = 0;

  function resolveThemeRoot(): ThemeDocumentRoot | null | undefined {
    if (deps.themeRoot !== undefined) {
      return deps.themeRoot;
    }
    return typeof document !== "undefined" ? document.documentElement : undefined;
  }

  function disconnectThemeObserver(): void {
    themeObserver?.disconnect();
    themeObserver = undefined;
    appliedTheme = undefined;
  }

  function syncTheme(): void {
    if (!viewport) {
      return;
    }
    const nextTheme = readDocumentResolvedTheme(resolveThemeRoot());
    if (nextTheme === appliedTheme) {
      return;
    }
    appliedTheme = nextTheme;
    viewport.setTheme(nextTheme);
  }

  function observeThemeChanges(): void {
    disconnectThemeObserver();
    const root = resolveThemeRoot();
    if (!root) {
      return;
    }
    appliedTheme = readDocumentResolvedTheme(root);
    const createObserver =
      deps.createMutationObserver ??
      ((callback: () => void) =>
        typeof MutationObserver !== "undefined" ? new MutationObserver(callback) : undefined);
    themeObserver = createObserver(() => {
      syncTheme();
    });
    themeObserver?.observe(root as unknown as Node, {
      attributes: true,
      attributeFilter: ["data-theme", "class"],
    });
  }

  function closeClient(): void {
    streamEpoch += 1;
    client?.close();
    client = undefined;
  }

  function disposeViewport(): void {
    disconnectThemeObserver();
    viewport?.dispose();
    viewport = undefined;
  }

  function teardownAll(): void {
    closeClient();
    disposeViewport();
    status.value = "idle";
    errorCode.value = null;
    errorMessage.value = "";
    hasOutput.value = false;
    readyRuntime.value = undefined;
    isFullscreen.value = false;
  }

  function ensureViewport(): ReadonlyTerminalViewport | undefined {
    const element = source.hostElement.value;
    if (!element) {
      return undefined;
    }
    if (!viewport) {
      const initialTheme = readDocumentResolvedTheme(resolveThemeRoot());
      viewport = deps.createViewport(initialTheme);
      viewport.open(element);
      observeThemeChanges();
    }
    return viewport;
  }

  function startConnection(resetViewport: boolean): void {
    closeClient();

    const member = source.member();
    const roomId = source.roomId();
    const channelId = source.channelId();
    if (!source.open() || !roomId || !channelId || !member) {
      status.value = "idle";
      return;
    }
    if (!canOpenMemberTerminal(member)) {
      status.value = "error";
      errorCode.value = "member_terminal_unsupported";
      errorMessage.value = "";
      hasOutput.value = false;
      readyRuntime.value = undefined;
      return;
    }

    const activeViewport = ensureViewport();
    if (resetViewport) {
      activeViewport?.reset();
    }

    status.value = "connecting";
    errorCode.value = null;
    errorMessage.value = "";
    hasOutput.value = false;
    readyRuntime.value = undefined;

    const currentEpoch = streamEpoch;
    const connectFn = deps.connect ?? connectMemberTerminal;
    client = connectFn(
      { roomId, channelId, memberId: member.id },
      {
        onReady(info) {
          if (currentEpoch !== streamEpoch) {
            return;
          }
          readyRuntime.value = info.runtime;
          if (!hasOutput.value) {
            status.value = "waiting";
          }
        },
        onOutput(bytes) {
          if (currentEpoch !== streamEpoch) {
            return;
          }
          if (bytes.byteLength > 0) {
            hasOutput.value = true;
            status.value = "streaming";
            ensureViewport()?.write(bytes);
          }
        },
        onError(code, message) {
          if (currentEpoch !== streamEpoch) {
            return;
          }
          status.value = "error";
          errorCode.value = code;
          errorMessage.value = message;
        },
        onClose(info) {
          if (currentEpoch !== streamEpoch) {
            return;
          }
          client = undefined;
          if (status.value !== "error" && !info.hadError) {
            status.value = "disconnected";
            errorCode.value = "disconnected";
          }
        },
      },
    );
  }

  watch(
    () =>
      [
        source.open(),
        source.roomId(),
        source.channelId(),
        source.member()?.id ?? "",
        source.member()?.sessionId ?? "",
        source.hostElement.value,
      ] as const,
    ([open, roomId, channelId, memberId, sessionId, host], previous) => {
      if (!open) {
        teardownAll();
        return;
      }
      if (!host) {
        return;
      }
      const prevOpen = previous?.[0] ?? false;
      const prevTargetKey = previous
        ? `${previous[1]}:${previous[2]}:${previous[3]}:${previous[4]}`
        : "";
      const nextTargetKey = `${roomId}:${channelId}:${memberId}:${sessionId}`;
      const hostChanged = previous?.[5] !== host;

      if (hostChanged && viewport) {
        disposeViewport();
      }
      if (!prevOpen || hostChanged || prevTargetKey !== nextTargetKey) {
        startConnection(prevOpen && prevTargetKey !== nextTargetKey);
      }
    },
    { immediate: true },
  );

  onScopeDispose(teardownAll);

  return {
    status,
    errorCode,
    errorMessage,
    errorKey,
    hasOutput,
    resolvedRuntime,
    isFullscreen,
    clear() {
      viewport?.clear();
    },
    reconnect() {
      if (!source.open()) {
        return;
      }
      startConnection(true);
    },
    toggleFullscreen() {
      isFullscreen.value = !isFullscreen.value;
    },
    fit() {
      viewport?.fit();
    },
    dispose: teardownAll,
  };
}
