import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  canOpenLocalDesktopWorkspace,
  fetchDesktopShellState,
  initDesktopShellUnreadBridge,
  openWorkspaceInExplorer,
  openWorkspaceInTerminal,
  resetDesktopShellUxForTest,
  saveDesktopCloseBehavior,
  syncDesktopUnreadState,
} from "@/services/desktopShellUx";
import { publishUnreadSummary, resetMessageAlertsForTest } from "@/services/messageAlerts";
import { resetRemoteContextForTest, selectDesktopPeer } from "@/services/remoteContext";
import { desktopPeer } from "../fixtures/desktopPeer";

describe("desktopShellUx", () => {
  beforeEach(() => {
    resetRemoteContextForTest();
    resetMessageAlertsForTest();
    resetDesktopShellUxForTest();
  });

  afterEach(() => {
    resetRemoteContextForTest();
    resetMessageAlertsForTest();
    resetDesktopShellUxForTest();
    vi.unstubAllGlobals();
  });

  it("gates canOpenLocalDesktopWorkspace to local PC desktop shell only", () => {
    // Plain browser (no pywebview)
    vi.stubGlobal("window", {});
    resetDesktopShellUxForTest();
    expect(canOpenLocalDesktopWorkspace.value).toBe(false);

    // Desktop shell, local target
    const listeners = new Map<string, Set<() => void>>();
    const win: {
      pywebview?: { api?: Record<string, unknown> };
      addEventListener: (type: string, fn: () => void) => void;
      removeEventListener: (type: string, fn: () => void) => void;
    } = {
      addEventListener(type, fn) {
        let set = listeners.get(type);
        if (!set) {
          set = new Set();
          listeners.set(type, set);
        }
        set.add(fn);
      },
      removeEventListener(type, fn) {
        listeners.get(type)?.delete(fn);
      },
    };
    vi.stubGlobal("window", win);
    resetDesktopShellUxForTest();
    expect(canOpenLocalDesktopWorkspace.value).toBe(false);

    // Inject pywebview and dispatch pywebviewready -> becomes true reactively
    win.pywebview = { api: {} };
    for (const fn of listeners.get("pywebviewready") ?? []) {
      fn();
    }
    expect(canOpenLocalDesktopWorkspace.value).toBe(true);

    // Controlling a remote PC peer disables local workspace opening immediately
    selectDesktopPeer(desktopPeer({ targetId: "peer-1" }));
    expect(canOpenLocalDesktopWorkspace.value).toBe(false);

    selectDesktopPeer(undefined);
    expect(canOpenLocalDesktopWorkspace.value).toBe(true);
  });

  it("fetches and saves desktop shell state safely and validates bridge responses", async () => {
    vi.stubGlobal("window", {});
    resetDesktopShellUxForTest();
    await expect(fetchDesktopShellState()).resolves.toBeNull();
    await expect(saveDesktopCloseBehavior("ask")).resolves.toBeNull();

    const desktop_shell_get_state = vi.fn().mockResolvedValue({
      trayAvailable: true,
      closeBehavior: "ask",
      platform: "win32",
    });
    const desktop_shell_set_close_behavior = vi.fn().mockResolvedValue({
      trayAvailable: true,
      closeBehavior: "minimize_to_tray",
      platform: "win32",
    });
    vi.stubGlobal("window", {
      pywebview: {
        api: {
          desktop_shell_get_state,
          desktop_shell_set_close_behavior,
        },
      },
    });
    resetDesktopShellUxForTest();

    await expect(fetchDesktopShellState()).resolves.toEqual({
      trayAvailable: true,
      closeBehavior: "ask",
      platform: "win32",
    });
    await expect(saveDesktopCloseBehavior("minimize_to_tray")).resolves.toEqual({
      trayAvailable: true,
      closeBehavior: "minimize_to_tray",
      platform: "win32",
    });
    expect(desktop_shell_set_close_behavior).toHaveBeenCalledWith("minimize_to_tray");

    desktop_shell_get_state.mockResolvedValueOnce({
      trayAvailable: "yes",
      closeBehavior: "invalid",
      platform: 123,
    });
    await expect(fetchDesktopShellState()).rejects.toThrow();
  });

  it("guards local explorer/terminal open calls and strictly validates responses", async () => {
    const open_workspace_in_explorer = vi.fn().mockResolvedValue({ status: "ok" });
    const open_workspace_in_terminal = vi.fn().mockResolvedValue({
      status: "missing_path",
      code: "workspace_path_not_found",
    });
    vi.stubGlobal("window", {
      pywebview: {
        api: {
          open_workspace_in_explorer,
          open_workspace_in_terminal,
        },
      },
    });
    resetDesktopShellUxForTest();

    await expect(openWorkspaceInExplorer("room-1", "ch-1")).resolves.toEqual({ status: "ok" });
    expect(open_workspace_in_explorer).toHaveBeenCalledWith("room-1", "ch-1");

    await expect(openWorkspaceInTerminal("room-1")).resolves.toEqual({
      status: "missing_path",
      code: "workspace_path_not_found",
    });
    expect(open_workspace_in_terminal).toHaveBeenCalledWith("room-1", null);

    open_workspace_in_terminal.mockResolvedValueOnce({ status: "error", code: "launch_failed" });
    await expect(openWorkspaceInTerminal("room-1", "ch-1")).resolves.toEqual({
      status: "error",
      code: "launch_failed",
    });

    open_workspace_in_explorer.mockResolvedValueOnce({
      status: "not_found",
      code: "room_not_found",
    });
    await expect(openWorkspaceInExplorer("room-missing")).resolves.toEqual({
      status: "not_found",
      code: "room_not_found",
    });

    // Remote peer active -> refuses bridge call and returns unsupported
    selectDesktopPeer(desktopPeer({ targetId: "peer-1" }));
    await expect(openWorkspaceInExplorer("room-1")).resolves.toEqual({ status: "unsupported" });
    await expect(openWorkspaceInTerminal("room-1")).resolves.toEqual({ status: "unsupported" });
    expect(open_workspace_in_explorer).toHaveBeenCalledTimes(2);
    expect(open_workspace_in_terminal).toHaveBeenCalledTimes(2);

    selectDesktopPeer(undefined);
    open_workspace_in_explorer.mockResolvedValueOnce({ status: "unexpected" });
    await expect(openWorkspaceInExplorer("room-1")).rejects.toThrow();
  });

  it("bridges unread summaries to tray with deduplication and clean error handling", async () => {
    const desktop_shell_set_unread_state = vi.fn().mockResolvedValue({ status: "ok" });
    vi.stubGlobal("window", {
      pywebview: {
        api: { desktop_shell_set_unread_state },
      },
    });
    resetDesktopShellUxForTest();

    const stopBridge = initDesktopShellUnreadBridge();

    publishUnreadSummary({ hasUnread: true, unreadRoomCount: 1, unreadChannelCount: 2 });
    await Promise.resolve();
    expect(desktop_shell_set_unread_state).toHaveBeenCalledTimes(1);
    expect(desktop_shell_set_unread_state).toHaveBeenLastCalledWith(true, 2);

    // Duplicate state does not trigger redundant bridge call
    publishUnreadSummary({ hasUnread: true, unreadRoomCount: 2, unreadChannelCount: 2 });
    await Promise.resolve();
    expect(desktop_shell_set_unread_state).toHaveBeenCalledTimes(1);

    // Changed state pushes update
    publishUnreadSummary({ hasUnread: false, unreadRoomCount: 0, unreadChannelCount: 0 });
    await Promise.resolve();
    expect(desktop_shell_set_unread_state).toHaveBeenCalledTimes(2);
    expect(desktop_shell_set_unread_state).toHaveBeenLastCalledWith(false, 0);

    // Direct helper swallows errors gracefully
    desktop_shell_set_unread_state.mockRejectedValueOnce(new Error("bridge error"));
    await expect(syncDesktopUnreadState(true, 1)).resolves.toBe(false);

    stopBridge();
    publishUnreadSummary({ hasUnread: true, unreadRoomCount: 1, unreadChannelCount: 1 });
    await Promise.resolve();
    expect(desktop_shell_set_unread_state).toHaveBeenCalledTimes(3); // includes direct sync call above
  });
});
