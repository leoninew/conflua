import { afterEach, describe, expect, it, vi } from "vitest";
import { effectScope } from "vue";
import { resetRemoteContextForTest, selectDesktopPeer } from "@/services/remoteContext";
import { desktopPeer } from "../fixtures/desktopPeer";

import {
  DEFAULT_EXIT_FORCE_TIMEOUT_MS,
  cancelDesktopExit,
  confirmDesktopExit,
  forceDesktopExit,
  registerDesktopExitHandler,
  useDesktopExitDialog,
} from "@/services/desktopExit";

describe("DesktopExitDialog and desktopExit bridge", () => {
  afterEach(() => {
    resetRemoteContextForTest();
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("registers and cleans up window.__confluaRequestDesktopExit", () => {
    const win = {} as Window;
    vi.stubGlobal("window", win);
    const received: number[] = [];

    const cleanup = registerDesktopExitHandler((payload) => {
      received.push(payload.activeSessionCount);
      return true;
    });

    expect(win.__confluaRequestDesktopExit?.({ activeSessionCount: 3 })).toBe(true);
    expect(win.__confluaRequestDesktopExit?.({ activeSessionCount: -2 })).toBe(true);
    expect(received).toEqual([3, 0]);

    cleanup();
    expect(win.__confluaRequestDesktopExit).toBeUndefined();
  });

  it("calls pywebview snake_case exit API methods and strictly validates responses", async () => {
    const confirm_exit = vi.fn().mockResolvedValue({ status: "closing", failures: [] });
    const force_exit = vi.fn().mockResolvedValue({ status: "closing", failures: [] });
    const cancel_exit = vi.fn().mockResolvedValue({ status: "cancelled" });
    vi.stubGlobal("window", {
      pywebview: {
        api: { confirm_exit, force_exit, cancel_exit },
      },
    });

    await expect(confirmDesktopExit(true)).resolves.toEqual({ status: "closing", failures: [] });
    expect(confirm_exit).toHaveBeenCalledWith(true);

    await expect(forceDesktopExit()).resolves.toEqual({ status: "closing", failures: [] });
    expect(force_exit).toHaveBeenCalledOnce();

    await expect(cancelDesktopExit()).resolves.toBeUndefined();
    expect(cancel_exit).toHaveBeenCalledOnce();

    for (const invalid of [
      { status: "partial" },
      { status: "partial", failures: [] },
      { status: "partial", failures: [{ sessionId: "s1" }] },
      { status: "closing" },
      { status: "closing", failures: [{ sessionId: "s1" }] },
    ]) {
      confirm_exit.mockResolvedValueOnce(invalid);
      await expect(confirmDesktopExit(true)).rejects.toThrow();
    }

    for (const invalidCancel of [{ status: "error" }, null, "cancelled"]) {
      cancel_exit.mockResolvedValueOnce(invalidCancel);
      await expect(cancelDesktopExit()).rejects.toThrow();
    }

    cancel_exit.mockResolvedValueOnce(undefined);
    await expect(cancelDesktopExit()).resolves.toBeUndefined();
  });

  it("handles default unchecked closeSessions, partial failures, forceExit fallback, and cancel", async () => {
    const confirm_exit = vi.fn();
    const force_exit = vi.fn();
    const cancel_exit = vi.fn().mockResolvedValue({ status: "cancelled" });
    const win = {
      pywebview: {
        api: { confirm_exit, force_exit, cancel_exit },
      },
    } as unknown as Window;
    vi.stubGlobal("window", win);

    const scope = effectScope();
    try {
      const dialog = scope.run(() => useDesktopExitDialog())!;
      dialog.mount();

      selectDesktopPeer(desktopPeer());
      expect(win.__confluaRequestDesktopExit?.({ activeSessionCount: 2 })).toBe(true);
      expect(dialog.open.value).toBe(true);
      expect(dialog.activeSessionCount.value).toBe(2);
      expect(dialog.closeSessions.value).toBe(false);
      expect(dialog.allowForceExit.value).toBe(false);

      dialog.closeSessions.value = true;
      const failures = [
        {
          sessionId: "sess-1",
          code: "session_close_unknown",
          status: "unknown" as const,
          bindings: [],
        },
      ];
      confirm_exit.mockResolvedValueOnce({ status: "partial", failures });
      await dialog.confirmExit();

      expect(confirm_exit).toHaveBeenCalledWith(true);
      expect(dialog.confirming.value).toBe(false);
      expect(dialog.forcing.value).toBe(false);
      expect(dialog.busy.value).toBe(false);
      expect(dialog.allowForceExit.value).toBe(true);
      expect(dialog.failures.value).toEqual(failures);

      expect(win.__confluaRequestDesktopExit?.({ activeSessionCount: 5 })).toBe(true);
      expect(dialog.open.value).toBe(true);
      expect(dialog.allowForceExit.value).toBe(true);
      expect(dialog.activeSessionCount.value).toBe(2);

      force_exit.mockRejectedValueOnce(new Error("temporary bridge failure"));
      await dialog.forceExit();
      expect(force_exit).toHaveBeenCalledOnce();
      expect(dialog.forcing.value).toBe(false);
      expect(dialog.busy.value).toBe(false);
      expect(dialog.error.value).toEqual({ key: "desktopExit.exitFailed" });

      cancel_exit.mockResolvedValueOnce({ status: "unexpected" });
      dialog.cancel();
      expect(dialog.open.value).toBe(false);
      expect(cancel_exit).toHaveBeenCalledOnce();

      expect(win.__confluaRequestDesktopExit?.({ activeSessionCount: 1 })).toBe(true);
      expect(dialog.closeSessions.value).toBe(false);
      confirm_exit.mockResolvedValueOnce({ status: "partial" });
      await dialog.confirmExit();
      expect(confirm_exit).toHaveBeenLastCalledWith(false);
      expect(dialog.busy.value).toBe(false);
      expect(dialog.allowForceExit.value).toBe(true);
      expect(dialog.failures.value).toEqual([]);
      expect(dialog.error.value).toEqual({ key: "desktopExit.exitFailed" });

      dialog.unmount();
      expect(win.__confluaRequestDesktopExit).toBeUndefined();
    } finally {
      scope.stop();
    }
  });

  it("opens forceExit after timeout while confirmExit is hanging and ignores stale confirmExit results", async () => {
    vi.useFakeTimers();
    let resolveConfirm!: (value: unknown) => void;
    const confirm_exit = vi.fn().mockImplementation(
      () =>
        new Promise((resolve) => {
          resolveConfirm = resolve;
        }),
    );
    const force_exit = vi.fn().mockResolvedValue({ status: "closing", failures: [] });
    const win = {
      pywebview: {
        api: { confirm_exit, force_exit },
      },
    } as unknown as Window;
    vi.stubGlobal("window", win);

    const scope = effectScope();
    try {
      const dialog = scope.run(() => useDesktopExitDialog())!;
      dialog.mount();

      expect(win.__confluaRequestDesktopExit?.({ activeSessionCount: 3 })).toBe(true);
      const confirmPromise = dialog.confirmExit();

      expect(dialog.confirming.value).toBe(true);
      expect(dialog.forcing.value).toBe(false);
      expect(dialog.busy.value).toBe(true);
      expect(dialog.allowForceExit.value).toBe(false);

      vi.advanceTimersByTime(DEFAULT_EXIT_FORCE_TIMEOUT_MS);
      expect(dialog.confirming.value).toBe(true);
      expect(dialog.forcing.value).toBe(false);
      expect(dialog.busy.value).toBe(true);
      expect(dialog.allowForceExit.value).toBe(true);

      const forcePromise = dialog.forceExit();
      expect(dialog.forcing.value).toBe(true);
      await forcePromise;
      expect(force_exit).toHaveBeenCalledOnce();
      expect(dialog.forcing.value).toBe(true);

      resolveConfirm({
        status: "partial",
        failures: [
          {
            sessionId: "sess-stale",
            code: "session_close_rejected",
            status: "rejected",
            bindings: [],
          },
        ],
      });
      await confirmPromise;

      expect(dialog.failures.value).toEqual([]);
      expect(dialog.error.value).toBeNull();
      expect(dialog.forcing.value).toBe(true);

      dialog.unmount();
    } finally {
      scope.stop();
    }
  });
});
