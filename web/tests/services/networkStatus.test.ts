import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  onNetworkReconnect,
  resetNetworkStatusForTest,
  useNetworkStatus,
} from "@/services/networkStatus";

function createFakeWindow() {
  const listeners = new Map<string, Set<() => void>>();
  return {
    addEventListener(type: string, fn: () => void) {
      let set = listeners.get(type);
      if (!set) {
        set = new Set();
        listeners.set(type, set);
      }
      set.add(fn);
    },
    removeEventListener(type: string, fn: () => void) {
      listeners.get(type)?.delete(fn);
    },
    dispatch(type: string) {
      for (const fn of listeners.get(type) ?? []) {
        fn();
      }
    },
  };
}

describe("networkStatus", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    resetNetworkStatusForTest();
  });

  afterEach(() => {
    resetNetworkStatusForTest();
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("defaults to online without DOM and stays safe when no window exists", () => {
    vi.stubGlobal("window", undefined);
    vi.stubGlobal("navigator", undefined);
    resetNetworkStatusForTest();

    const { isOnline, reconnectedRecently } = useNetworkStatus();
    expect(isOnline.value).toBe(true);
    expect(reconnectedRecently.value).toBe(false);
  });

  it("reads navigator.onLine and transitions offline -> online with 2500ms reconnectedRecently banner", () => {
    const fakeWindow = createFakeWindow();
    vi.stubGlobal("window", fakeWindow);
    vi.stubGlobal("navigator", { onLine: false });
    resetNetworkStatusForTest();

    const { isOnline, reconnectedRecently } = useNetworkStatus();
    const reconnectSpy = vi.fn();
    const unsubscribe = onNetworkReconnect(reconnectSpy);

    expect(isOnline.value).toBe(false);
    expect(reconnectedRecently.value).toBe(false);

    // Online event triggers reconnect banner and subscriber notification
    fakeWindow.dispatch("online");
    expect(isOnline.value).toBe(true);
    expect(reconnectedRecently.value).toBe(true);
    expect(reconnectSpy).toHaveBeenCalledTimes(1);

    // Duplicate online event while already online does not re-trigger reconnect
    fakeWindow.dispatch("online");
    expect(reconnectSpy).toHaveBeenCalledTimes(1);

    // Auto-clears after 2500ms
    vi.advanceTimersByTime(2499);
    expect(reconnectedRecently.value).toBe(true);
    vi.advanceTimersByTime(1);
    expect(reconnectedRecently.value).toBe(false);

    // Going offline cancels active reconnectedRecently banner and unsubscribe works
    unsubscribe();
    fakeWindow.dispatch("offline");
    expect(isOnline.value).toBe(false);
    fakeWindow.dispatch("online");
    expect(reconnectedRecently.value).toBe(true);
    expect(reconnectSpy).toHaveBeenCalledTimes(1);

    fakeWindow.dispatch("offline");
    expect(isOnline.value).toBe(false);
    expect(reconnectedRecently.value).toBe(false);
  });
});
