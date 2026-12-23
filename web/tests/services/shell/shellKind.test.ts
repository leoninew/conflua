import { afterEach, describe, expect, it, vi } from "vitest";

import { getAndroidShell } from "@/services/capacitorBridgeCore";
import { isDesktopShell } from "@/services/remoteContext";
import { getDesktopShellBridge, onDesktopShellReady } from "@/services/shell/desktopBridge";
import { shellKind } from "@/services/shell/shellKind";

describe("shellKind and desktopBridge", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("classifies desktop, android, and browser states without caching", () => {
    vi.stubGlobal("window", undefined);
    expect(shellKind()).toBe("browser");
    expect(isDesktopShell()).toBe(false);
    expect(getDesktopShellBridge()).toBeUndefined();

    const win: Record<string, unknown> = {};
    vi.stubGlobal("window", win);
    expect(shellKind()).toBe("browser");
    expect(isDesktopShell()).toBe(false);

    // Explicit desktop marker (reserved for Tauri)
    win.__confluaDesktopShell = { kind: "tauri", apiVersion: 1 };
    expect(shellKind()).toBe("desktop");
    expect(isDesktopShell()).toBe(true);

    // Clearing marker returns to browser immediately (no module-level cache)
    delete win.__confluaDesktopShell;
    expect(shellKind()).toBe("browser");

    // PyWebView marker
    const api = { confirm_exit: vi.fn() };
    win.pywebview = { api };
    expect(shellKind()).toBe("desktop");
    expect(isDesktopShell()).toBe(true);
    expect(getDesktopShellBridge()).toBe(api);

    // Android only must never be classified as desktop
    delete win.pywebview;
    win.__confluaAndroidShell = { getShellInfo: () => "{}" };
    expect(shellKind()).toBe("android");
    expect(isDesktopShell()).toBe(false);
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
      __confluaDesktopShell: { kind: "tauri", apiVersion: 1 },
      __confluaAndroidShell: androidShell,
    });
    expect(shellKind()).toBe("desktop");
    expect(isDesktopShell()).toBe(true);
    expect(getAndroidShell()).toBeUndefined();
  });

  it("subscribes via onDesktopShellReady and stops invoking listener after unsubscribe", () => {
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
