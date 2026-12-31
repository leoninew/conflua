import { hasTauriInternals, isTauriShell } from "@/services/shell/shellKind";

export const APP_UPDATE_STATE_EVENT_NAME = "conflua-app-update-state";
export const REMOTE_ACCESS_UPDATED_EVENT_NAME = "conflua-remote-access-updated";
export const REQUEST_DESKTOP_EXIT_EVENT_NAME = "conflua-request-desktop-exit";

const REMOTE_ACCESS_UPDATED_EVENTS: ReadonlySet<string> = new Set([
  REMOTE_ACCESS_UPDATED_EVENT_NAME,
  "remote-access-updated",
  "remote_access_updated",
]);

export type TauriUnlistenFn = () => void;

export interface TauriEventEnvelope<T = unknown> {
  event: string;
  payload: T;
}

export type TauriListenFn = (
  event: string,
  handler: (event: TauriEventEnvelope<unknown>) => void,
) => Promise<TauriUnlistenFn>;

export type TauriInvokeFn = (command: string, args?: Record<string, unknown>) => Promise<unknown>;

export interface DesktopEventBridgeOptions {
  listenImpl?: TauriListenFn;
  invokeImpl?: TauriInvokeFn;
  onEvent?: (eventName: string, detail: unknown) => void;
}

export interface DesktopEventStreamHandle {
  stop: () => void;
}

type DesktopEventWindow = Window & {
  __confluaRemoteAccessUpdated?: () => void;
  __confluaRequestDesktopExit?: (payload: { activeSessionCount: number }) => boolean;
};

function normalizeActiveSessionCount(payload: unknown): number {
  const raw =
    payload && typeof payload === "object" && !Array.isArray(payload)
      ? (payload as Record<string, unknown>).activeSessionCount
      : undefined;
  return typeof raw === "number" && Number.isFinite(raw) && raw >= 0 ? Math.trunc(raw) : 0;
}

/** Dispatches a native Tauri desktop event to registered window hooks and CustomEvent listeners. */
export function dispatchDesktopEvent(eventName: string, detail: unknown): void {
  if (typeof window === "undefined") {
    return;
  }
  if (REMOTE_ACCESS_UPDATED_EVENTS.has(eventName)) {
    const hook = (window as DesktopEventWindow).__confluaRemoteAccessUpdated;
    if (typeof hook === "function") {
      hook();
    }
  }
  if (typeof window.dispatchEvent === "function" && typeof CustomEvent === "function") {
    window.dispatchEvent(new CustomEvent(eventName, { detail }));
  }
}

async function defaultInvoke(command: string, args?: Record<string, unknown>): Promise<unknown> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke(command, args);
}

/**
 * Handles a native `conflua-request-desktop-exit` event emitted by the Tauri shell:
 * invokes `desktop_exit_ack` when the page handler accepts ownership, or falls back
 * to the native confirmation dialog via `cancel_exit({ fallbackNative: true })`.
 */
export async function handleDesktopExitRequestEvent(
  payload: unknown,
  invokeImpl: TauriInvokeFn = defaultInvoke,
): Promise<void> {
  const activeSessionCount = normalizeActiveSessionCount(payload);
  let handled = false;
  if (typeof window !== "undefined") {
    const handler = (window as DesktopEventWindow).__confluaRequestDesktopExit;
    if (typeof handler === "function") {
      try {
        handled = handler({ activeSessionCount }) === true;
      } catch {
        handled = false;
      }
    }
  }
  try {
    if (handled) {
      await invokeImpl("desktop_exit_ack");
    } else {
      await invokeImpl("cancel_exit", { fallbackNative: true });
    }
  } catch {
    // Ignore invoke errors if the shell is already shutting down.
  }
}

/**
 * Subscribes to native Tauri events (`conflua-app-update-state`, `conflua-remote-access-updated`,
 * and `conflua-request-desktop-exit`) and forwards them to existing window hooks and CustomEvents.
 */
export function startDesktopEventBridge(
  options: DesktopEventBridgeOptions = {},
): DesktopEventStreamHandle {
  const invokeImpl = options.invokeImpl ?? defaultInvoke;
  const onEvent = options.onEvent ?? dispatchDesktopEvent;

  let stopped = false;
  const unlisteners: TauriUnlistenFn[] = [];

  const registerWith = async (
    listenFn: TauriListenFn,
    eventName: string,
    handler: (event: TauriEventEnvelope<unknown>) => void,
  ): Promise<void> => {
    try {
      const unlisten = await listenFn(eventName, (event) => {
        if (!stopped) {
          handler(event);
        }
      });
      if (stopped) {
        try {
          unlisten();
        } catch {
          // Ignore cleanup errors during teardown.
        }
        return;
      }
      unlisteners.push(unlisten);
    } catch {
      // Ignore listen failures outside Tauri WebView.
    }
  };

  const subscribeAll = (listenFn: TauriListenFn): void => {
    if (stopped) {
      return;
    }
    void registerWith(listenFn, APP_UPDATE_STATE_EVENT_NAME, (event) => {
      onEvent(APP_UPDATE_STATE_EVENT_NAME, event.payload);
    });
    void registerWith(listenFn, REMOTE_ACCESS_UPDATED_EVENT_NAME, (event) => {
      onEvent(REMOTE_ACCESS_UPDATED_EVENT_NAME, event.payload);
    });
    void registerWith(listenFn, REQUEST_DESKTOP_EXIT_EVENT_NAME, (event) => {
      void handleDesktopExitRequestEvent(event.payload, invokeImpl);
    });
  };

  if (options.listenImpl) {
    subscribeAll(options.listenImpl);
  } else {
    void import("@tauri-apps/api/event")
      .then(({ listen }) => {
        subscribeAll(listen);
      })
      .catch(() => {
        // Ignore dynamic import failures outside Tauri WebView.
      });
  }

  const handleUnload = (): void => {
    stop();
  };

  const stop = (): void => {
    if (stopped) {
      return;
    }
    stopped = true;
    while (unlisteners.length > 0) {
      const unlisten = unlisteners.pop();
      try {
        unlisten?.();
      } catch {
        // Ignore unlisten errors during teardown.
      }
    }
    if (typeof window !== "undefined" && typeof window.removeEventListener === "function") {
      window.removeEventListener("beforeunload", handleUnload);
      window.removeEventListener("pagehide", handleUnload);
    }
  };

  if (typeof window !== "undefined" && typeof window.addEventListener === "function") {
    window.addEventListener("beforeunload", handleUnload);
    window.addEventListener("pagehide", handleUnload);
  }

  return { stop };
}

let activeBridgeHandle: DesktopEventStreamHandle | null = null;
let activeBridgeWindow: Window | undefined;

/** Starts the singleton Tauri native event bridge when running inside Tauri WebView. */
export function ensureDesktopEventsStarted(): void {
  if (typeof window === "undefined" || !isTauriShell() || !hasTauriInternals()) {
    return;
  }
  if (activeBridgeHandle && activeBridgeWindow === window) {
    return;
  }
  activeBridgeHandle?.stop();
  activeBridgeWindow = window;
  activeBridgeHandle = startDesktopEventBridge();
}

/** Stops the singleton native event bridge and clears state (for unit tests). */
export function resetDesktopEventsForTest(): void {
  activeBridgeHandle?.stop();
  activeBridgeHandle = null;
  activeBridgeWindow = undefined;
}
