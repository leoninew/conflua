import { afterEach, describe, expect, it, vi } from "vitest";

import { getAndroidShell } from "@/services/capacitorBridgeCore";
import { isDesktopShell } from "@/services/remoteContext";
import { getDesktopShellBridge, onDesktopShellReady } from "@/services/shell/desktopBridge";
import { resetDesktopEventsForTest } from "@/services/shell/desktopEvents";
import {
  getTauriDesktopToken,
  hasTauriInternals,
  isTauriShell,
  shellKind,
} from "@/services/shell/shellKind";
import { getTauriDesktopBridge } from "@/services/shell/tauriAdapter";

describe("shellKind and desktopBridge", () => {
  afterEach(() => {
    resetDesktopEventsForTest();
    vi.unstubAllGlobals();
  });

  it("classifies desktop, android, and browser states without caching", () => {
    vi.stubGlobal("window", undefined);
    expect(shellKind()).toBe("browser");
    expect(isDesktopShell()).toBe(false);
    expect(isTauriShell()).toBe(false);
    expect(hasTauriInternals()).toBe(false);
    expect(getTauriDesktopToken()).toBeUndefined();
    expect(getDesktopShellBridge()).toBeUndefined();

    const win: Record<string, unknown> = {};
    vi.stubGlobal("window", win);
    expect(shellKind()).toBe("browser");
    expect(isDesktopShell()).toBe(false);

    // Explicit desktop marker (Tauri)
    win.__confluaDesktopShell = { kind: "tauri", apiVersion: 1, token: " tok-123 " };
    expect(shellKind()).toBe("desktop");
    expect(isDesktopShell()).toBe(true);
    expect(isTauriShell()).toBe(true);
    expect(getTauriDesktopToken()).toBe("tok-123");
    expect(getDesktopShellBridge()).toBe(getTauriDesktopBridge());

    // Clearing marker returns to browser immediately (no module-level cache)
    delete win.__confluaDesktopShell;
    expect(shellKind()).toBe("browser");
    expect(isTauriShell()).toBe(false);
    expect(getTauriDesktopToken()).toBeUndefined();

    // PyWebView marker keeps PyWebView bridge selection
    const api = { confirm_exit: vi.fn() };
    win.pywebview = { api };
    expect(shellKind()).toBe("desktop");
    expect(isDesktopShell()).toBe(true);
    expect(isTauriShell()).toBe(false);
    expect(getDesktopShellBridge()).toBe(api);

    // Android only must never be classified as desktop
    delete win.pywebview;
    win.__confluaAndroidShell = { getShellInfo: () => "{}" };
    expect(shellKind()).toBe("android");
    expect(isDesktopShell()).toBe(false);
    expect(isTauriShell()).toBe(false);
    expect(getAndroidShell()).toBe(win.__confluaAndroidShell);
  });

  it("prefers desktop over android when both markers exist and disables getAndroidShell()", () => {
    const androidShell = { getShellInfo: () => "{}" };
    vi.stubGlobal("window", {
      pywebview: { api: {} },
      __confluaAndroidShell: androidShell,
    });
    expect(shellKind()).toBe("desktop");
    expect(isDesktopShell()).toBe(true);
    expect(getAndroidShell()).toBeUndefined();

    vi.stubGlobal("window", {
      __confluaDesktopShell: { kind: "tauri", apiVersion: 1, token: "abc" },
      __confluaAndroidShell: androidShell,
    });
    expect(shellKind()).toBe("desktop");
    expect(isDesktopShell()).toBe(true);
    expect(isTauriShell()).toBe(true);
    expect(getAndroidShell()).toBeUndefined();
  });

  it("fires onDesktopShellReady in a microtask for Tauri and respects unsubscribe", async () => {
    vi.stubGlobal("window", {
      __confluaDesktopShell: { kind: "tauri", apiVersion: 1 },
    });

    const immediateListener = vi.fn();
    onDesktopShellReady(immediateListener);
    expect(immediateListener).not.toHaveBeenCalled();
    await Promise.resolve();
    expect(immediateListener).toHaveBeenCalledTimes(1);

    const cancelledListener = vi.fn();
    const unsubscribe = onDesktopShellReady(cancelledListener);
    unsubscribe();
    await Promise.resolve();
    expect(cancelledListener).not.toHaveBeenCalled();
  });

  it("subscribes via onDesktopShellReady for PyWebView and stops invoking after unsubscribe", () => {
    const listeners = new Map<string, Set<() => void>>();
    const win = {
      addEventListener: vi.fn((type: string, fn: () => void) => {
        let set = listeners.get(type);
        if (!set) {
          set = new Set();
          listeners.set(type, set);
        }
        set.add(fn);
      }),
      removeEventListener: vi.fn((type: string, fn: () => void) => {
        listeners.get(type)?.delete(fn);
      }),
      dispatch(type: string) {
        for (const fn of listeners.get(type) ?? []) {
          fn();
        }
      },
    };
    vi.stubGlobal("window", win);

    const listener = vi.fn();
    const unsubscribe = onDesktopShellReady(listener);
    expect(win.addEventListener).toHaveBeenCalledWith("pywebviewready", listener);

    win.dispatch("pywebviewready");
    expect(listener).toHaveBeenCalledTimes(1);

    unsubscribe();
    expect(win.removeEventListener).toHaveBeenCalledWith("pywebviewready", listener);
    win.dispatch("pywebviewready");
    expect(listener).toHaveBeenCalledTimes(1);

    vi.stubGlobal("window", undefined);
    expect(() => onDesktopShellReady(listener)()).not.toThrow();
  });
});
