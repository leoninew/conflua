import { getTauriDesktopToken, isTauriShell } from "@/services/shell/shellKind";

export const DESKTOP_TOKEN_HEADER = "X-Conflua-Desktop-Token";
export const DESKTOP_EVENTS_PATH = "/local/desktop/events";

const REMOTE_ACCESS_UPDATED_EVENTS: ReadonlySet<string> = new Set([
  "conflua-remote-access-updated",
  "remote-access-updated",
  "remote_access_updated",
]);

const DEFAULT_RECONNECT_BASE_MS = 1000;
const DEFAULT_RECONNECT_MAX_MS = 30000;

export interface ParsedSseEvent {
  event: string;
  data: string;
  id?: string;
}

export interface DesktopEventsOptions {
  baseDelayMs?: number;
  maxDelayMs?: number;
  fetchImpl?: typeof fetch;
  getToken?: () => string | undefined;
  onEvent?: (event: ParsedSseEvent) => void;
}

/**
 * Incremental RFC-compliant text/event-stream parser supporting arbitrary chunk boundaries.
 */
export class SseParser {
  private buffer = "";
  private eventName = "";
  private dataLines: string[] = [];
  private lastEventId: string | undefined;

  push(chunk: string): ParsedSseEvent[] {
    const events: ParsedSseEvent[] = [];
    this.buffer += chunk;

    while (true) {
      const newlineIndex = this.findLineBreak(this.buffer);
      if (newlineIndex < 0) {
        break;
      }
      const line = this.buffer.slice(0, newlineIndex);
      const consumeLength =
        this.buffer[newlineIndex] === "\r" && this.buffer[newlineIndex + 1] === "\n" ? 2 : 1;
      this.buffer = this.buffer.slice(newlineIndex + consumeLength);
      const dispatched = this.processLine(line);
      if (dispatched) {
        events.push(dispatched);
      }
    }
    return events;
  }

  finish(): ParsedSseEvent[] {
    const events: ParsedSseEvent[] = [];
    if (this.buffer.length > 0) {
      const dispatched = this.processLine(this.buffer);
      this.buffer = "";
      if (dispatched) {
        events.push(dispatched);
      }
    }
    const trailing = this.flushEvent();
    if (trailing) {
      events.push(trailing);
    }
    return events;
  }

  private findLineBreak(text: string): number {
    for (let index = 0; index < text.length; index += 1) {
      const char = text[index];
      if (char === "\n") {
        return index;
      }
      if (char === "\r") {
        // Defer bare trailing CR so split CRLF sequences across chunks stay intact.
        if (index === text.length - 1) {
          return -1;
        }
        return index;
      }
    }
    return -1;
  }

  private processLine(line: string): ParsedSseEvent | null {
    if (line === "") {
      return this.flushEvent();
    }
    if (line.startsWith(":")) {
      return null;
    }
    const colonIndex = line.indexOf(":");
    const field = colonIndex >= 0 ? line.slice(0, colonIndex) : line;
    let value = colonIndex >= 0 ? line.slice(colonIndex + 1) : "";
    if (value.startsWith(" ")) {
      value = value.slice(1);
    }
    if (field === "event") {
      this.eventName = value;
    } else if (field === "data") {
      this.dataLines.push(value);
    } else if (field === "id") {
      if (!value.includes("\0")) {
        this.lastEventId = value;
      }
    }
    return null;
  }

  private flushEvent(): ParsedSseEvent | null {
    const hasPayload = this.dataLines.length > 0;
    const event = this.eventName || "message";
    const data = this.dataLines.join("\n");
    const id = this.lastEventId;
    this.eventName = "";
    this.dataLines = [];
    if (!hasPayload) {
      return null;
    }
    return id !== undefined ? { event, data, id } : { event, data };
  }
}

function parseEventData(raw: string): unknown {
  if (!raw.length) {
    return undefined;
  }
  try {
    return JSON.parse(raw) as unknown;
  } catch {
    return raw;
  }
}

function unwrapEnvelope(parsed: ParsedSseEvent): { name: string; detail: unknown } {
  const payload = parseEventData(parsed.data);
  if (
    parsed.event === "message" &&
    payload &&
    typeof payload === "object" &&
    !Array.isArray(payload)
  ) {
    const record = payload as Record<string, unknown>;
    const envelopeName =
      typeof record.event === "string"
        ? record.event
        : typeof record.type === "string"
          ? record.type
          : undefined;
    if (envelopeName && "detail" in record) {
      return { name: envelopeName, detail: record.detail };
    }
  }
  return { name: parsed.event, detail: payload };
}

/** Dispatches a parsed SSE event to window hooks matching PyWebView evaluate_js semantics. */
export function dispatchDesktopEvent(parsed: ParsedSseEvent): void {
  if (typeof window === "undefined") {
    return;
  }
  const { name, detail } = unwrapEnvelope(parsed);
  if (REMOTE_ACCESS_UPDATED_EVENTS.has(name)) {
    const hook = (window as Window & { __confluaRemoteAccessUpdated?: () => void })
      .__confluaRemoteAccessUpdated;
    if (typeof hook === "function") {
      hook();
    }
  }
  if (typeof window.dispatchEvent === "function" && typeof CustomEvent === "function") {
    window.dispatchEvent(new CustomEvent(name, { detail }));
  }
}

export interface DesktopEventStreamHandle {
  stop: () => void;
}

/**
 * Connects to GET /local/desktop/events via fetch + ReadableStream with header token auth (plan C04).
 * Reconnects with exponential backoff on disconnect or transient failure until stopped.
 */
export function startDesktopEventStream(
  options: DesktopEventsOptions = {},
): DesktopEventStreamHandle {
  const baseDelayMs = options.baseDelayMs ?? DEFAULT_RECONNECT_BASE_MS;
  const maxDelayMs = options.maxDelayMs ?? DEFAULT_RECONNECT_MAX_MS;
  const fetchImpl = options.fetchImpl ?? (typeof fetch === "function" ? fetch : undefined);
  const getToken = options.getToken ?? getTauriDesktopToken;
  const onEvent = options.onEvent ?? dispatchDesktopEvent;

  let stopped = false;
  let attempt = 0;
  let activeController: AbortController | null = null;
  let reconnectTimer: ReturnType<typeof setTimeout> | null = null;

  const scheduleReconnect = (): void => {
    if (stopped || reconnectTimer !== null) {
      return;
    }
    const delay = Math.min(maxDelayMs, baseDelayMs * 2 ** attempt);
    attempt += 1;
    reconnectTimer = setTimeout(() => {
      reconnectTimer = null;
      void connect();
    }, delay);
  };

  const connect = async (): Promise<void> => {
    if (stopped || !fetchImpl) {
      return;
    }
    const token = getToken();
    if (!token) {
      return;
    }
    const controller = new AbortController();
    activeController = controller;
    try {
      const response = await fetchImpl(DESKTOP_EVENTS_PATH, {
        method: "GET",
        credentials: "same-origin",
        headers: {
          Accept: "text/event-stream",
          [DESKTOP_TOKEN_HEADER]: token,
        },
        signal: controller.signal,
      });
      if (stopped) {
        return;
      }
      if (response.status === 401 || response.status === 403) {
        stopped = true;
        return;
      }
      if (!response.ok || !response.body || typeof response.body.getReader !== "function") {
        scheduleReconnect();
        return;
      }

      attempt = 0;
      const reader = response.body.getReader();
      const decoder = new TextDecoder();
      const parser = new SseParser();

      try {
        while (!stopped) {
          const { done, value } = await reader.read();
          if (done) {
            break;
          }
          if (value && value.byteLength > 0) {
            const text = decoder.decode(value, { stream: true });
            for (const event of parser.push(text)) {
              onEvent(event);
            }
          }
        }
        const remainder = decoder.decode();
        if (remainder) {
          for (const event of parser.push(remainder)) {
            onEvent(event);
          }
        }
        for (const event of parser.finish()) {
          onEvent(event);
        }
      } finally {
        try {
          reader.releaseLock();
        } catch {
          // Reader may already be released on abort.
        }
      }

      if (!stopped) {
        scheduleReconnect();
      }
    } catch {
      if (!stopped) {
        scheduleReconnect();
      }
    } finally {
      if (activeController === controller) {
        activeController = null;
      }
    }
  };

  const handleUnload = (): void => {
    stop();
  };

  const stop = (): void => {
    if (stopped) {
      return;
    }
    stopped = true;
    if (reconnectTimer !== null) {
      clearTimeout(reconnectTimer);
      reconnectTimer = null;
    }
    activeController?.abort();
    activeController = null;
    if (typeof window !== "undefined" && typeof window.removeEventListener === "function") {
      window.removeEventListener("beforeunload", handleUnload);
      window.removeEventListener("pagehide", handleUnload);
    }
  };

  if (typeof window !== "undefined" && typeof window.addEventListener === "function") {
    window.addEventListener("beforeunload", handleUnload);
    window.addEventListener("pagehide", handleUnload);
  }

  void connect();
  return { stop };
}

let activeStreamHandle: DesktopEventStreamHandle | null = null;
let activeStreamWindow: Window | undefined;

/** Starts the singleton Tauri SSE event bridge when running in Tauri with a token. */
export function ensureDesktopEventsStarted(): void {
  if (typeof window === "undefined" || !isTauriShell() || typeof fetch !== "function") {
    return;
  }
  if (!getTauriDesktopToken()) {
    return;
  }
  if (activeStreamHandle && activeStreamWindow === window) {
    return;
  }
  activeStreamHandle?.stop();
  activeStreamWindow = window;
  activeStreamHandle = startDesktopEventStream();
}

/** Stops the singleton SSE event bridge and clears state (for unit tests). */
export function resetDesktopEventsForTest(): void {
  activeStreamHandle?.stop();
  activeStreamHandle = null;
  activeStreamWindow = undefined;
}
