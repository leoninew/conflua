import { afterEach, describe, expect, it, vi } from "vitest";

const { listenMock, invokeMock } = vi.hoisted(() => ({
  listenMock: vi.fn(),
  invokeMock: vi.fn(),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: listenMock,
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
}));

import {
  APP_UPDATE_STATE_EVENT_NAME,
  REMOTE_ACCESS_UPDATED_EVENT_NAME,
  REQUEST_DESKTOP_EXIT_EVENT_NAME,
  dispatchDesktopEvent,
  ensureDesktopEventsStarted,
  handleDesktopExitRequestEvent,
  resetDesktopEventsForTest,
  startDesktopEventBridge,
  type TauriEventEnvelope,
} from "@/services/shell/desktopEvents";

function createEventWindow(extras: Record<string, unknown> = {}) {
  const listeners = new Map<string, Set<(event: Event) => void>>();
  return {
    __confluaRemoteAccessUpdated: undefined as (() => void) | undefined,
    __confluaRequestDesktopExit: undefined as
      ((payload: { activeSessionCount: number }) => boolean) | undefined,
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
    ...extras,
  };
}

describe("desktopEvents native Tauri event bridge", () => {
  afterEach(() => {
    listenMock.mockReset();
    invokeMock.mockReset();
    resetDesktopEventsForTest();
    vi.unstubAllGlobals();
  });

  it("dispatches CustomEvent and remote-access hook for desktop events", () => {
    const win = createEventWindow();
    const remoteHook = vi.fn();
    win.__confluaRemoteAccessUpdated = remoteHook;
    vi.stubGlobal("window", win);

    const received: Array<{ type: string; detail: unknown }> = [];
    win.addEventListener(APP_UPDATE_STATE_EVENT_NAME, (event) => {
      received.push({ type: event.type, detail: (event as CustomEvent).detail });
    });

    dispatchDesktopEvent(APP_UPDATE_STATE_EVENT_NAME, {
      platform: "desktop",
      status: "downloading",
      progress: 42,
    });
    expect(received).toEqual([
      {
        type: APP_UPDATE_STATE_EVENT_NAME,
        detail: { platform: "desktop", status: "downloading", progress: 42 },
      },
    ]);

    dispatchDesktopEvent(REMOTE_ACCESS_UPDATED_EVENT_NAME, {});
    expect(remoteHook).toHaveBeenCalledTimes(1);
  });

  it("subscribes to Tauri native events and forwards update, remote-access, and exit requests", async () => {
    const win = createEventWindow();
    const remoteHook = vi.fn();
    win.__confluaRemoteAccessUpdated = remoteHook;
    win.__confluaRequestDesktopExit = vi.fn(() => true);
    vi.stubGlobal("window", win);

    const handlers = new Map<string, (event: TauriEventEnvelope<unknown>) => void>();
    const unlisteners: Array<ReturnType<typeof vi.fn>> = [];
    const customListen = vi.fn(
      async (eventName: string, handler: (event: TauriEventEnvelope<unknown>) => void) => {
        handlers.set(eventName, handler);
        const unlisten = vi.fn();
        unlisteners.push(unlisten);
        return unlisten;
      },
    );
    const customInvoke = vi.fn(async () => undefined);

    const receivedUpdates: unknown[] = [];
    win.addEventListener(APP_UPDATE_STATE_EVENT_NAME, (event) => {
      receivedUpdates.push((event as CustomEvent).detail);
    });

    const handle = startDesktopEventBridge({
      listenImpl: customListen,
      invokeImpl: customInvoke,
    });

    await vi.waitFor(() => expect(customListen).toHaveBeenCalledTimes(3));
    expect(handlers.has(APP_UPDATE_STATE_EVENT_NAME)).toBe(true);
    expect(handlers.has(REMOTE_ACCESS_UPDATED_EVENT_NAME)).toBe(true);
    expect(handlers.has(REQUEST_DESKTOP_EXIT_EVENT_NAME)).toBe(true);

    // 1. Update event forwarded to window CustomEvent
    handlers.get(APP_UPDATE_STATE_EVENT_NAME)?.({
      event: APP_UPDATE_STATE_EVENT_NAME,
      payload: { platform: "desktop", status: "checking" },
    });
    expect(receivedUpdates).toEqual([{ platform: "desktop", status: "checking" }]);

    // 2. Remote-access event triggers hook
    handlers.get(REMOTE_ACCESS_UPDATED_EVENT_NAME)?.({
      event: REMOTE_ACCESS_UPDATED_EVENT_NAME,
      payload: {},
    });
    expect(remoteHook).toHaveBeenCalledTimes(1);

    // 3. Exit request accepted by page -> invokes desktop_exit_ack
    handlers.get(REQUEST_DESKTOP_EXIT_EVENT_NAME)?.({
      event: REQUEST_DESKTOP_EXIT_EVENT_NAME,
      payload: { activeSessionCount: 3.9 },
    });
    await vi.waitFor(() => expect(customInvoke).toHaveBeenCalledWith("desktop_exit_ack"));
    expect(win.__confluaRequestDesktopExit).toHaveBeenCalledWith({ activeSessionCount: 3 });

    // 4. Stopping calls every unlisten and drops subsequent events
    handle.stop();
    expect(unlisteners).toHaveLength(3);
    for (const unlisten of unlisteners) {
      expect(unlisten).toHaveBeenCalledTimes(1);
    }

    handlers.get(REMOTE_ACCESS_UPDATED_EVENT_NAME)?.({
      event: REMOTE_ACCESS_UPDATED_EVENT_NAME,
      payload: {},
    });
    expect(remoteHook).toHaveBeenCalledTimes(1);
  });

  it("falls back to cancel_exit({ fallbackNative: true }) when exit handler is missing, returns false, or throws", async () => {
    const win = createEventWindow();
    vi.stubGlobal("window", win);
    const customInvoke = vi.fn(async () => undefined);

    // Missing handler
    await handleDesktopExitRequestEvent({ activeSessionCount: 2 }, customInvoke);
    expect(customInvoke).toHaveBeenLastCalledWith("cancel_exit", { fallbackNative: true });

    // Handler returns false
    win.__confluaRequestDesktopExit = () => false;
    await handleDesktopExitRequestEvent({ activeSessionCount: 1 }, customInvoke);
    expect(customInvoke).toHaveBeenLastCalledWith("cancel_exit", { fallbackNative: true });

    // Handler throws
    win.__confluaRequestDesktopExit = () => {
      throw new Error("boom");
    };
    await handleDesktopExitRequestEvent({ activeSessionCount: 0 }, customInvoke);
    expect(customInvoke).toHaveBeenLastCalledWith("cancel_exit", { fallbackNative: true });
    expect(customInvoke).toHaveBeenCalledTimes(3);
  });

  it("cleans up late-resolving listen handles if stopped before subscription completes", async () => {
    const win = createEventWindow();
    vi.stubGlobal("window", win);

    const lateUnlisten = vi.fn();
    let resolveListen!: (fn: () => void) => void;
    const pendingListen = vi.fn(
      () =>
        new Promise<() => void>((resolve) => {
          resolveListen = resolve;
        }),
    );

    const handle = startDesktopEventBridge({
      listenImpl: pendingListen,
      invokeImpl: vi.fn(async () => undefined),
    });
    handle.stop();
    resolveListen(lateUnlisten);
    await Promise.resolve();
    await Promise.resolve();
    expect(lateUnlisten).toHaveBeenCalled();
  });

  it("is a complete no-op in browser and Android shells without Tauri internals", async () => {
    // Browser
    vi.stubGlobal("window", createEventWindow());
    ensureDesktopEventsStarted();
    expect(listenMock).not.toHaveBeenCalled();

    // Android
    vi.stubGlobal("window", createEventWindow({ __confluaAndroidShell: {} }));
    ensureDesktopEventsStarted();
    expect(listenMock).not.toHaveBeenCalled();

    // Tauri marker without __TAURI_INTERNALS__
    vi.stubGlobal(
      "window",
      createEventWindow({ __confluaDesktopShell: { kind: "tauri", apiVersion: 2 } }),
    );
    ensureDesktopEventsStarted();
    expect(listenMock).not.toHaveBeenCalled();

    // Tauri marker WITH __TAURI_INTERNALS__ starts listening once
    listenMock.mockResolvedValue(vi.fn());
    vi.stubGlobal(
      "window",
      createEventWindow({
        __confluaDesktopShell: { kind: "tauri", apiVersion: 2 },
        __TAURI_INTERNALS__: {},
      }),
    );
    ensureDesktopEventsStarted();
    ensureDesktopEventsStarted();
    await vi.waitFor(() => expect(listenMock).toHaveBeenCalledTimes(3));
  });
});
