import { afterEach, describe, expect, it, vi } from "vitest";
import { effectScope } from "vue";

import {
  confirmDesktopExit,
  minimizeDesktopToTray,
  useDesktopExitDialog,
} from "@/services/desktopExit";

describe("desktopExit tray and remember-choice extensions", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("keeps single-arg confirm_exit by default and passes rememberExit only when true", async () => {
    const confirm_exit = vi.fn().mockResolvedValue({ status: "closing", failures: [] });
    vi.stubGlobal("window", {
      pywebview: {
        api: { confirm_exit },
      },
    });

    await confirmDesktopExit(false);
    expect(confirm_exit).toHaveBeenLastCalledWith(false);
    expect(confirm_exit.mock.calls[0]).toHaveLength(1);

    await confirmDesktopExit(true, false);
    expect(confirm_exit).toHaveBeenLastCalledWith(true);
    expect(confirm_exit.mock.calls[1]).toHaveLength(1);

    await confirmDesktopExit(false, true);
    expect(confirm_exit).toHaveBeenLastCalledWith(false, true);
    expect(confirm_exit.mock.calls[2]).toHaveLength(2);
  });

  it("calls minimize_to_tray and validates responses safely", async () => {
    vi.stubGlobal("window", {});
    await expect(minimizeDesktopToTray()).resolves.toBe(false);

    const minimize_to_tray = vi.fn().mockResolvedValue({ status: "minimized" });
    vi.stubGlobal("window", {
      pywebview: {
        api: { minimize_to_tray },
      },
    });

    await expect(minimizeDesktopToTray(true)).resolves.toBe(true);
    expect(minimize_to_tray).toHaveBeenLastCalledWith(true);

    minimize_to_tray.mockResolvedValueOnce({ status: "unsupported" });
    await expect(minimizeDesktopToTray(false)).resolves.toBe(false);
    expect(minimize_to_tray).toHaveBeenLastCalledWith(false);

    minimize_to_tray.mockResolvedValueOnce({ status: "invalid" });
    await expect(minimizeDesktopToTray()).rejects.toThrow();
  });

  it("manages canMinimizeToTray, rememberChoice, minimizing, and minimizeToTray in useDesktopExitDialog", async () => {
    const confirm_exit = vi.fn().mockResolvedValue({ status: "closing", failures: [] });
    const minimize_to_tray = vi.fn().mockResolvedValue({ status: "minimized" });
    const win = {
      pywebview: {
        api: { confirm_exit, minimize_to_tray },
      },
    } as unknown as Window;
    vi.stubGlobal("window", win);

    const scope = effectScope();
    try {
      const dialog = scope.run(() => useDesktopExitDialog())!;
      dialog.mount();

      expect(
        win.__confluaRequestDesktopExit?.({
          activeSessionCount: 0,
          canMinimizeToTray: true,
        }),
      ).toBe(true);
      expect(dialog.open.value).toBe(true);
      expect(dialog.canMinimizeToTray.value).toBe(true);
      expect(dialog.rememberChoice.value).toBe(false);

      dialog.rememberChoice.value = true;
      await dialog.minimizeToTray();
      expect(minimize_to_tray).toHaveBeenCalledWith(true);
      expect(dialog.open.value).toBe(false);
      expect(dialog.canMinimizeToTray.value).toBe(false);
      expect(dialog.rememberChoice.value).toBe(false);
      expect(dialog.minimizing.value).toBe(false);
      expect(dialog.busy.value).toBe(false);

      // Cancel resets open, canMinimizeToTray, and rememberChoice
      expect(
        win.__confluaRequestDesktopExit?.({
          activeSessionCount: 1,
          canMinimizeToTray: true,
        }),
      ).toBe(true);
      dialog.rememberChoice.value = true;
      dialog.cancel();
      expect(dialog.open.value).toBe(false);
      expect(dialog.canMinimizeToTray.value).toBe(false);
      expect(dialog.rememberChoice.value).toBe(false);

      // Failed minimize keeps dialog open and sets error, then confirmExit with rememberChoice passes true
      expect(
        win.__confluaRequestDesktopExit?.({
          activeSessionCount: 1,
          canMinimizeToTray: true,
        }),
      ).toBe(true);
      minimize_to_tray.mockResolvedValueOnce({ status: "unsupported" });
      await dialog.minimizeToTray();
      expect(dialog.open.value).toBe(true);
      expect(dialog.error.value).toEqual({ key: "desktopExit.exitFailed" });

      dialog.rememberChoice.value = true;
      await dialog.confirmExit();
      expect(confirm_exit).toHaveBeenLastCalledWith(false, true);
      dialog.unmount();
    } finally {
      scope.stop();
    }
  });
});
