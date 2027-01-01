import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock, listenMock, openDialogMock, updatePreferencesMock, updaterCheckMock } =
  vi.hoisted(() => ({
    invokeMock: vi.fn(),
    listenMock: vi.fn(),
    openDialogMock: vi.fn(),
    updatePreferencesMock: vi.fn(),
    updaterCheckMock: vi.fn(),
  }));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: listenMock,
}));

vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: openDialogMock,
}));

vi.mock("@tauri-apps/plugin-updater", () => ({
  check: updaterCheckMock,
}));

vi.mock("@/services/preferencesApi", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    updatePreferences: updatePreferencesMock,
  };
});

import {
  cancelDesktopExit,
  confirmDesktopExit,
  forceDesktopExit,
  registerDesktopExitHandler,
} from "@/services/desktopExit";
import { getDesktopShellBridge, syncDesktopShellLanguage } from "@/services/shell/desktopBridge";
import { resetDesktopEventsForTest } from "@/services/shell/desktopEvents";
import {
  getTauriDesktopBridge,
  getTauriShellInfo,
  resetTauriAdapterForTest,
} from "@/services/shell/tauriAdapter";
import { usePreferencesStore } from "@/stores/preferences";

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function stubTauriWindow(options?: {
  withInternals?: boolean;
  platform?: string;
  updaterMode?: "tauri" | "bridge";
}) {
  const win: Record<string, unknown> = {
    __confluaDesktopShell: {
      kind: "tauri",
      apiVersion: 2,
      ...(options?.updaterMode !== undefined ? { updaterMode: options.updaterMode } : {}),
    },
    ...(options?.withInternals === false ? {} : { __TAURI_INTERNALS__: {} }),
  };
  vi.stubGlobal("window", win);
  if (options?.platform) {
    vi.stubGlobal("navigator", { platform: options.platform, userAgent: options.platform });
  }
  return win;
}

describe("tauriAdapter", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    listenMock.mockReset();
    listenMock.mockResolvedValue(vi.fn());
    openDialogMock.mockReset();
    updatePreferencesMock.mockReset();
    updaterCheckMock.mockReset();
    resetTauriAdapterForTest();
    resetDesktopEventsForTest();
  });

  afterEach(() => {
    resetTauriAdapterForTest();
    resetDesktopEventsForTest();
    vi.unstubAllGlobals();
  });

  it("never invokes Tauri commands or dialogs when __TAURI_INTERNALS__ is missing", async () => {
    const fetchMock = vi.fn().mockResolvedValue(jsonResponse({ path: "D:/repo" }));
    vi.stubGlobal("fetch", fetchMock);

    // Browser remote context
    vi.stubGlobal("window", {});
    expect(await syncDesktopShellLanguage("en")).toBe(false);
    expect(await getTauriShellInfo()).toBeNull();
    expect(invokeMock).not.toHaveBeenCalled();

    // Android shell context
    vi.stubGlobal("window", { __confluaAndroidShell: { getShellInfo: () => "{}" } });
    expect(await syncDesktopShellLanguage("zh-CN")).toBe(false);
    expect(await getTauriShellInfo()).toBeNull();
    expect(invokeMock).not.toHaveBeenCalled();

    // Tauri marker without __TAURI_INTERNALS__
    stubTauriWindow({ withInternals: false });
    const bridge = getTauriDesktopBridge();
    await expect(bridge.desktop_shell_get_state?.()).rejects.toThrow(/Tauri shell runtime/i);
    await expect(bridge.force_exit?.()).rejects.toThrow(/Tauri shell runtime/i);
    await expect(bridge.cancel_exit?.()).rejects.toThrow(/Tauri shell runtime/i);
    await expect(bridge.pick_directory?.("D:/repo")).rejects.toThrow(/Tauri shell runtime/i);
    await expect(bridge.open_workspace_in_explorer?.("room-1")).rejects.toThrow(
      /Tauri shell runtime/i,
    );
    await expect(
      bridge.open_workspace_in_terminal?.("room-1", null, {
        rootId: "main",
        relativePath: "src/main.rs",
      }),
    ).rejects.toThrow(/Tauri shell runtime/i);
    expect(await syncDesktopShellLanguage("en")).toBe(false);
    expect(invokeMock).not.toHaveBeenCalled();
    expect(openDialogMock).not.toHaveBeenCalled();
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it("routes all desktop control-plane calls over Tauri IPC and keeps remote-access over /local/remote-access/*", async () => {
    stubTauriWindow();
    const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      if (url === "/local/remote-access/state?refresh=true") {
        return jsonResponse({ refreshed: true });
      }
      if (url === "/local/remote-access/gateways/gw%201" && init?.method === "PATCH") {
        return jsonResponse({ updated: true });
      }
      throw new Error(`Unexpected fetch URL: ${url}`);
    });
    vi.stubGlobal("fetch", fetchMock);

    invokeMock.mockImplementation(async (command: string) => {
      if (command === "desktop_shell_get_state") {
        return {
          trayAvailable: true,
          closeBehavior: "minimize_to_tray",
          platform: "win32",
          language: "zh-CN",
          backgroundColor: "#101216",
          messages: { exitTitle: "退出 Conflua" },
        };
      }
      if (command === "desktop_shell_set_close_behavior") {
        return { trayAvailable: true, closeBehavior: "exit", platform: "win32" };
      }
      if (command === "desktop_shell_dismiss_portable_migration") {
        return { dismissed: true, removed: false };
      }
      if (command === "desktop_update_check") {
        return { status: "idle" };
      }
      if (command === "desktop_update_open_download") {
        return { ok: true };
      }
      if (command === "desktop_open_workspace_explorer") {
        return { status: "ok" };
      }
      if (command === "desktop_open_workspace_terminal") {
        return { status: "missing_path", code: "workspace_path_not_found" };
      }
      if (command === "desktop_open_workspace_editor") {
        return { status: "ok" };
      }
      return undefined;
    });

    const bridge = getDesktopShellBridge()!;
    await expect(bridge.desktop_shell_get_state?.()).resolves.toEqual({
      trayAvailable: true,
      closeBehavior: "minimize_to_tray",
      platform: "win32",
    });
    expect(invokeMock).toHaveBeenCalledWith("desktop_shell_get_state", undefined);

    await expect(bridge.desktop_shell_set_close_behavior?.("exit")).resolves.toEqual({
      trayAvailable: true,
      closeBehavior: "exit",
      platform: "win32",
    });
    expect(invokeMock).toHaveBeenCalledWith("desktop_shell_set_close_behavior", {
      behavior: "exit",
    });

    await expect(bridge.desktop_shell_dismiss_portable_migration?.()).resolves.toEqual({
      dismissed: true,
      removed: false,
    });
    expect(invokeMock).toHaveBeenCalledWith("desktop_shell_dismiss_portable_migration", undefined);

    await expect(bridge.desktop_shell_set_unread_state?.(true, 3.8)).resolves.toEqual({
      status: "ok",
    });
    expect(invokeMock).toHaveBeenCalledWith("shell_set_unread", { hasUnread: true, count: 3 });

    await expect(bridge.app_update_check?.(true)).resolves.toEqual({ status: "idle" });
    expect(invokeMock).toHaveBeenCalledWith("desktop_update_check", { manual: true });

    await expect(bridge.app_update_open_download?.()).resolves.toEqual({ ok: true });
    expect(invokeMock).toHaveBeenCalledWith("desktop_update_open_download", undefined);

    await expect(bridge.open_workspace_in_explorer?.("room-1", "ch-1")).resolves.toEqual({
      status: "ok",
    });
    expect(invokeMock).toHaveBeenCalledWith("desktop_open_workspace_explorer", {
      roomId: "room-1",
      channelId: "ch-1",
    });

    await expect(bridge.open_workspace_in_terminal?.("room-1")).resolves.toEqual({
      status: "missing_path",
      code: "workspace_path_not_found",
    });
    expect(invokeMock).toHaveBeenCalledWith("desktop_open_workspace_terminal", {
      roomId: "room-1",
      channelId: null,
    });

    await expect(
      bridge.open_workspace_in_explorer?.("room-1", "ch-1", {
        rootId: "worktree:0123456789ab",
        relativePath: "src/main.rs",
      }),
    ).resolves.toEqual({ status: "ok" });
    expect(invokeMock).toHaveBeenCalledWith("desktop_open_workspace_explorer", {
      roomId: "room-1",
      channelId: "ch-1",
      rootId: "worktree:0123456789ab",
      relativePath: "src/main.rs",
    });

    await expect(
      bridge.open_workspace_in_terminal?.("room-1", null, {
        relativePath: "src/main.rs",
      }),
    ).resolves.toEqual({
      status: "missing_path",
      code: "workspace_path_not_found",
    });
    expect(invokeMock).toHaveBeenCalledWith("desktop_open_workspace_terminal", {
      roomId: "room-1",
      channelId: null,
      rootId: null,
      relativePath: "src/main.rs",
    });

    await expect(
      bridge.open_workspace_in_editor?.({
        roomId: "room-1",
        channelId: "ch-1",
        relativePath: "src/main.rs",
        line: 12,
        column: 3,
      }),
    ).resolves.toEqual({ status: "ok" });
    expect(invokeMock).toHaveBeenCalledWith("desktop_open_workspace_editor", {
      roomId: "room-1",
      channelId: "ch-1",
      rootId: null,
      relativePath: "src/main.rs",
      line: 12,
      column: 3,
    });

    await expect(bridge.remote_access_refresh_state?.()).resolves.toEqual({ refreshed: true });
    await expect(
      bridge.remote_access_update_gateway?.({ gatewayId: "gw 1", enabled: false }),
    ).resolves.toEqual({ updated: true });

    // Zero /local/desktop/* HTTP requests; only /local/remote-access/* uses fetch without desktop token headers
    expect(fetchMock).toHaveBeenCalledTimes(2);
    for (const [url, init] of fetchMock.mock.calls) {
      expect(String(url).startsWith("/local/remote-access/")).toBe(true);
      const headers = (init?.headers ?? {}) as Record<string, string>;
      expect(headers["X-Conflua-Desktop-Token"]).toBeUndefined();
      expect(init?.credentials).toBe("same-origin");
    }

    // IPC errors propagate cleanly to callers
    invokeMock.mockRejectedValueOnce(new Error("Invalid desktop close behavior"));
    await expect(bridge.desktop_shell_set_close_behavior?.("bogus")).rejects.toThrow(
      "Invalid desktop close behavior",
    );
  });

  it("handles confirm_exit partial failures, notify-offline, force_exit, cancel_exit, and window.__confluaRequestDesktopExit over Tauri IPC", async () => {
    stubTauriWindow();
    const fetchMock = vi.fn();
    vi.stubGlobal("fetch", fetchMock);

    const failures = [{ sessionId: "s1", code: "close_failed", status: "unknown", bindings: [] }];
    let closeSessionsCalls = 0;
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "desktop_exit_close_sessions") {
        closeSessionsCalls += 1;
        return closeSessionsCalls === 1
          ? { status: "partial", failures }
          : { status: "closing", failures: [] };
      }
      if (command === "desktop_exit_notify_offline") {
        return { status: "ok" };
      }
      return undefined;
    });

    // 1. closeSessions=true with partial failures returns partial and does NOT call exit_app
    await expect(confirmDesktopExit(true)).resolves.toEqual({ status: "partial", failures });
    expect(invokeMock.mock.calls.map(([cmd]) => cmd)).toEqual(["desktop_exit_close_sessions"]);

    // 2. closeSessions=true with no failures calls desktop_exit_close_sessions -> exit_app
    await expect(confirmDesktopExit(true)).resolves.toEqual({ status: "closing", failures: [] });
    expect(invokeMock.mock.calls.map(([cmd]) => cmd)).toEqual([
      "desktop_exit_close_sessions",
      "desktop_exit_close_sessions",
      "exit_app",
    ]);

    // 3. closeSessions=false calls desktop_exit_notify_offline -> exit_app
    await expect(confirmDesktopExit(false)).resolves.toEqual({ status: "closing", failures: [] });
    expect(invokeMock.mock.calls.slice(-2).map(([cmd]) => cmd)).toEqual([
      "desktop_exit_notify_offline",
      "exit_app",
    ]);

    // 4. force_exit calls exit_app directly
    await expect(forceDesktopExit()).resolves.toEqual({ status: "closing", failures: [] });
    expect(invokeMock).toHaveBeenLastCalledWith("exit_app", undefined);

    // 5. cancel_exit invokes cancel_exit command
    await expect(cancelDesktopExit()).resolves.toBeUndefined();
    expect(invokeMock).toHaveBeenLastCalledWith("cancel_exit", undefined);

    // Zero HTTP calls during the entire desktop exit flow
    expect(fetchMock).not.toHaveBeenCalled();

    // 6. window.__confluaRequestDesktopExit contract works under Tauri
    const handler = vi.fn(() => true);
    const unregister = registerDesktopExitHandler(handler);
    expect(window.__confluaRequestDesktopExit?.({ activeSessionCount: 2.9 })).toBe(true);
    expect(handler).toHaveBeenCalledWith({ activeSessionCount: 2 });
    unregister();
    expect(window.__confluaRequestDesktopExit).toBeUndefined();
  });

  it("resolves initial directory via Tauri IPC and opens native dialogs with Windows executable filters", async () => {
    stubTauriWindow({ platform: "Win32" });
    const fetchMock = vi.fn();
    vi.stubGlobal("fetch", fetchMock);

    invokeMock
      .mockResolvedValueOnce({ path: "D:\\Projects" })
      .mockResolvedValueOnce({ path: "C:\\Tools" })
      .mockResolvedValueOnce({ path: "C:\\Tools" });

    openDialogMock
      .mockResolvedValueOnce("D:\\Projects\\conflua")
      .mockResolvedValueOnce("C:\\Tools\\codex.exe")
      .mockResolvedValueOnce(null);

    const bridge = getTauriDesktopBridge();
    await expect(bridge.pick_directory?.("D:\\Projects")).resolves.toEqual({
      status: "selected",
      path: "D:\\Projects\\conflua",
    });
    expect(invokeMock).toHaveBeenNthCalledWith(1, "desktop_resolve_initial_directory", {
      initialPath: "D:\\Projects",
      resolveCommand: false,
    });
    expect(openDialogMock).toHaveBeenNthCalledWith(1, {
      directory: true,
      multiple: false,
      defaultPath: "D:\\Projects",
    });

    await expect(bridge.pick_file?.("codex")).resolves.toEqual({
      status: "selected",
      path: "C:\\Tools\\codex.exe",
    });
    expect(invokeMock).toHaveBeenNthCalledWith(2, "desktop_resolve_initial_directory", {
      initialPath: "codex",
      resolveCommand: true,
    });
    expect(openDialogMock).toHaveBeenNthCalledWith(2, {
      directory: false,
      multiple: false,
      defaultPath: "C:\\Tools",
      filters: [
        { name: "Executable files", extensions: ["exe", "cmd", "bat", "com"] },
        { name: "All files", extensions: ["*"] },
      ],
    });

    await expect(bridge.pick_file?.("missing")).resolves.toEqual({
      status: "cancelled",
      path: null,
    });
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it("syncs language with deduplication and from preferences store only inside Tauri", async () => {
    stubTauriWindow();
    invokeMock.mockResolvedValue(undefined);

    expect(await syncDesktopShellLanguage("en")).toBe(true);
    expect(await syncDesktopShellLanguage("en")).toBe(false);
    expect(await syncDesktopShellLanguage("zh-CN")).toBe(true);
    expect(invokeMock).toHaveBeenCalledTimes(2);
    expect(invokeMock).toHaveBeenNthCalledWith(1, "shell_sync_language", { locale: "en" });
    expect(invokeMock).toHaveBeenNthCalledWith(2, "shell_sync_language", { locale: "zh-CN" });

    // Preferences store triggers shell_sync_language when saving local language in Tauri
    resetTauriAdapterForTest();
    invokeMock.mockReset();
    updatePreferencesMock.mockResolvedValue({
      language: "en",
      resolvedLanguage: "en",
      theme: "system",
      userName: "",
    });
    setActivePinia(createPinia());
    const preferences = usePreferencesStore();
    await expect(preferences.save("en", { local: true })).resolves.toBe(true);
    await vi.waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("shell_sync_language", { locale: "en" });
    });
  });

  it("routes app_update_* to Tauri plugin when updaterMode=tauri and to desktop_update_* IPC in bridge/default mode", async () => {
    const fetchMock = vi.fn();
    vi.stubGlobal("fetch", fetchMock);
    invokeMock.mockResolvedValue({ platform: "desktop", status: "idle" });

    // Default (omitted) & explicit bridge mode use desktop_update_* Tauri commands (zero HTTP)
    stubTauriWindow({ updaterMode: "bridge" });
    const bridge = getTauriDesktopBridge();
    await bridge.app_update_get_state?.();
    await bridge.app_update_check?.(true);
    await bridge.app_update_download?.();
    await bridge.app_update_cancel?.();
    await bridge.app_update_install?.();
    expect(invokeMock.mock.calls).toEqual([
      ["desktop_update_get_state", undefined],
      ["desktop_update_check", { manual: true }],
      ["desktop_update_download", undefined],
      ["desktop_update_cancel", undefined],
      ["desktop_update_install", undefined],
    ]);
    expect(updaterCheckMock).not.toHaveBeenCalled();
    expect(fetchMock).not.toHaveBeenCalled();

    // Tauri updater mode routes to plugin-updater and does NOT call desktop_update_* IPC or fetch
    invokeMock.mockClear();
    stubTauriWindow({ updaterMode: "tauri" });
    updaterCheckMock.mockResolvedValueOnce(null);
    await expect(bridge.app_update_check?.(true)).resolves.toMatchObject({
      platform: "desktop",
      status: "up_to_date",
    });
    expect(updaterCheckMock).toHaveBeenCalledTimes(1);
    expect(invokeMock).not.toHaveBeenCalled();
    expect(fetchMock).not.toHaveBeenCalled();

    // Missing __TAURI_INTERNALS__ in updaterMode=tauri never calls plugin-updater
    updaterCheckMock.mockClear();
    stubTauriWindow({ updaterMode: "tauri", withInternals: false });
    await expect(bridge.app_update_check?.(true)).rejects.toThrow(/Tauri shell runtime/i);
    expect(updaterCheckMock).not.toHaveBeenCalled();
  });
});
