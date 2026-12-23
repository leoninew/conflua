import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock, openDialogMock, updatePreferencesMock, updaterCheckMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  openDialogMock: vi.fn(),
  updatePreferencesMock: vi.fn(),
  updaterCheckMock: vi.fn(),
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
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
import { DESKTOP_TOKEN_HEADER, resetDesktopEventsForTest } from "@/services/shell/desktopEvents";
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
  token?: string;
  withInternals?: boolean;
  platform?: string;
  updaterMode?: "tauri" | "bridge";
}) {
  const win: Record<string, unknown> = {
    __confluaDesktopShell: {
      kind: "tauri",
      apiVersion: 1,
      ...(options?.token !== undefined ? { token: options.token } : { token: "secret-tok-1" }),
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
    await expect(bridge.force_exit?.()).rejects.toThrow(/Tauri shell runtime/i);
    await expect(bridge.cancel_exit?.()).rejects.toThrow(/Tauri shell runtime/i);
    await expect(bridge.pick_directory?.("D:/repo")).rejects.toThrow(/Tauri shell runtime/i);
    expect(await syncDesktopShellLanguage("en")).toBe(false);
    expect(invokeMock).not.toHaveBeenCalled();
    expect(openDialogMock).not.toHaveBeenCalled();
  });

  it("fails fast without calling fetch when the desktop token is missing", async () => {
    stubTauriWindow({ token: "" });
    const fetchMock = vi.fn();
    vi.stubGlobal("fetch", fetchMock);

    const bridge = getTauriDesktopBridge();
    await expect(bridge.desktop_shell_get_state?.()).rejects.toThrow(/token/i);
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it("attaches X-Conflua-Desktop-Token on /local/desktop/* and maps shell, update, workspace, and remote-access responses", async () => {
    stubTauriWindow({ token: "tok-xyz" });
    const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      if (url === "/local/desktop/shell") {
        return jsonResponse({
          trayAvailable: true,
          closeBehavior: "minimize_to_tray",
          platform: "win32",
          language: "zh-CN",
          backgroundColor: "#101216",
          messages: { exitTitle: "退出 Conflua" },
        });
      }
      if (url === "/local/desktop/shell/close-behavior" && init?.method === "PUT") {
        return jsonResponse({ trayAvailable: true, closeBehavior: "exit", platform: "win32" });
      }
      if (url === "/local/desktop/update/open-download") {
        return jsonResponse({ ok: true });
      }
      if (url === "/local/desktop/workspace/explorer") {
        return jsonResponse({ status: "ok" });
      }
      if (url === "/local/desktop/workspace/terminal") {
        return jsonResponse({ status: "missing_path", code: "workspace_path_not_found" });
      }
      if (url === "/local/remote-access/state?refresh=true") {
        return jsonResponse({ refreshed: true });
      }
      if (url === "/local/remote-access/gateways/gw%201" && init?.method === "PATCH") {
        return jsonResponse({ updated: true });
      }
      return jsonResponse({ status: "idle" });
    });
    vi.stubGlobal("fetch", fetchMock);
    invokeMock.mockResolvedValue(undefined);

    const bridge = getDesktopShellBridge()!;
    await expect(bridge.desktop_shell_get_state?.()).resolves.toEqual({
      trayAvailable: true,
      closeBehavior: "minimize_to_tray",
      platform: "win32",
    });
    await expect(bridge.desktop_shell_set_close_behavior?.("exit")).resolves.toEqual({
      trayAvailable: true,
      closeBehavior: "exit",
      platform: "win32",
    });
    await expect(bridge.desktop_shell_set_unread_state?.(true, 3.8)).resolves.toEqual({
      status: "ok",
    });
    expect(invokeMock).toHaveBeenCalledWith("shell_set_unread", { hasUnread: true, count: 3 });

    await expect(bridge.app_update_check?.(true)).resolves.toEqual({ status: "idle" });
    await expect(bridge.app_update_open_download?.()).resolves.toEqual({ ok: true });
    await expect(bridge.open_workspace_in_explorer?.("room-1", "ch-1")).resolves.toEqual({
      status: "ok",
    });
    await expect(bridge.open_workspace_in_terminal?.("room-1")).resolves.toEqual({
      status: "missing_path",
      code: "workspace_path_not_found",
    });
    await expect(bridge.remote_access_refresh_state?.()).resolves.toEqual({ refreshed: true });
    await expect(
      bridge.remote_access_update_gateway?.({ gatewayId: "gw 1", enabled: false }),
    ).resolves.toEqual({ updated: true });

    const desktopCalls = fetchMock.mock.calls.filter(([url]) =>
      String(url).startsWith("/local/desktop/"),
    );
    expect(desktopCalls.length).toBeGreaterThanOrEqual(7);
    for (const [url, init] of desktopCalls) {
      expect(String(url)).not.toContain("tok-xyz");
      const headers = (init?.headers ?? {}) as Record<string, string>;
      expect(headers[DESKTOP_TOKEN_HEADER]).toBe("tok-xyz");
      expect(init?.credentials).toBe("same-origin");
    }

    const remoteCalls = fetchMock.mock.calls.filter(([url]) =>
      String(url).startsWith("/local/remote-access/"),
    );
    expect(remoteCalls).toHaveLength(2);
    for (const [, init] of remoteCalls) {
      const headers = (init?.headers ?? {}) as Record<string, string>;
      expect(headers[DESKTOP_TOKEN_HEADER]).toBeUndefined();
    }

    // 403 guard rejections surface either string detail or unified { error } contract
    fetchMock.mockResolvedValueOnce(jsonResponse({ detail: "Invalid desktop token" }, 403));
    await expect(bridge.desktop_shell_get_state?.()).rejects.toThrow("Invalid desktop token");
    fetchMock.mockResolvedValueOnce(
      jsonResponse(
        {
          code: "forbidden",
          error: "Desktop token is missing or invalid.",
          requestId: "req_test",
        },
        403,
      ),
    );
    await expect(bridge.desktop_shell_get_state?.()).rejects.toThrow(
      "Desktop token is missing or invalid.",
    );
  });

  it("handles confirm_exit partial failures, notify-offline, force_exit, cancel_exit, and window.__confluaRequestDesktopExit", async () => {
    stubTauriWindow({ token: "tok-exit" });
    const failures = [{ sessionId: "s1", code: "close_failed", status: "unknown", bindings: [] }];
    let closeSessionsCalls = 0;
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url === "/local/desktop/events") {
        return new Response(null, { status: 401 });
      }
      if (url === "/local/desktop/exit/close-sessions") {
        closeSessionsCalls += 1;
        return jsonResponse(
          closeSessionsCalls === 1
            ? { status: "partial", failures }
            : { status: "closing", failures: [] },
        );
      }
      if (url === "/local/desktop/exit/notify-offline") {
        return jsonResponse({ status: "ok" });
      }
      return jsonResponse({});
    });
    vi.stubGlobal("fetch", fetchMock);
    invokeMock.mockResolvedValue(undefined);

    const exitCalls = () =>
      fetchMock.mock.calls.filter(([url]) => String(url).startsWith("/local/desktop/exit/"));

    // 1. closeSessions=true with partial failures returns partial and does NOT call exit_app or notify-offline
    await expect(confirmDesktopExit(true)).resolves.toEqual({ status: "partial", failures });
    expect(exitCalls().map(([url]) => url)).toEqual(["/local/desktop/exit/close-sessions"]);
    expect(invokeMock).not.toHaveBeenCalled();

    // 2. closeSessions=true with no failures calls close-sessions -> exit_app (NO notify-offline)
    await expect(confirmDesktopExit(true)).resolves.toEqual({ status: "closing", failures: [] });
    expect(exitCalls().map(([url]) => url)).toEqual([
      "/local/desktop/exit/close-sessions",
      "/local/desktop/exit/close-sessions",
    ]);
    expect(invokeMock).toHaveBeenLastCalledWith("exit_app", undefined);

    // 3. closeSessions=false calls notify-offline -> exit_app (never /shutdown)
    await expect(confirmDesktopExit(false)).resolves.toEqual({ status: "closing", failures: [] });
    expect(exitCalls().map(([url]) => url)).toEqual([
      "/local/desktop/exit/close-sessions",
      "/local/desktop/exit/close-sessions",
      "/local/desktop/exit/notify-offline",
    ]);
    expect(invokeMock).toHaveBeenLastCalledWith("exit_app", undefined);
    expect(fetchMock.mock.calls.some(([url]) => String(url).includes("/shutdown"))).toBe(false);

    // 4. force_exit calls exit_app directly
    await expect(forceDesktopExit()).resolves.toEqual({ status: "closing", failures: [] });
    expect(invokeMock).toHaveBeenLastCalledWith("exit_app", undefined);

    // 5. cancel_exit invokes cancel_exit command and validates response shape
    await expect(cancelDesktopExit()).resolves.toBeUndefined();
    expect(invokeMock).toHaveBeenLastCalledWith("cancel_exit", undefined);

    // 6. window.__confluaRequestDesktopExit contract works under Tauri
    const handler = vi.fn(() => true);
    const unregister = registerDesktopExitHandler(handler);
    expect(window.__confluaRequestDesktopExit?.({ activeSessionCount: 2.9 })).toBe(true);
    expect(handler).toHaveBeenCalledWith({ activeSessionCount: 2 });
    unregister();
    expect(window.__confluaRequestDesktopExit).toBeUndefined();
  });

  it("resolves initial directory and opens Tauri dialogs with Windows executable filters", async () => {
    stubTauriWindow({ token: "tok-dlg", platform: "Win32" });
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce(jsonResponse({ path: "D:\\Projects" }))
      .mockResolvedValueOnce(jsonResponse({ path: "C:\\Tools" }))
      .mockResolvedValueOnce(jsonResponse({ path: "C:\\Tools" }));
    vi.stubGlobal("fetch", fetchMock);

    openDialogMock
      .mockResolvedValueOnce("D:\\Projects\\conflua")
      .mockResolvedValueOnce("C:\\Tools\\codex.exe")
      .mockResolvedValueOnce(null);

    const bridge = getTauriDesktopBridge();
    await expect(bridge.pick_directory?.("D:\\Projects")).resolves.toEqual({
      status: "selected",
      path: "D:\\Projects\\conflua",
    });
    expect(fetchMock.mock.calls[0][1]?.body).toBe(
      JSON.stringify({ initialPath: "D:\\Projects", resolveCommand: false }),
    );
    expect(openDialogMock).toHaveBeenNthCalledWith(1, {
      directory: true,
      multiple: false,
      defaultPath: "D:\\Projects",
    });

    await expect(bridge.pick_file?.("codex")).resolves.toEqual({
      status: "selected",
      path: "C:\\Tools\\codex.exe",
    });
    expect(fetchMock.mock.calls[1][1]?.body).toBe(
      JSON.stringify({ initialPath: "codex", resolveCommand: true }),
    );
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
  });

  it("syncs language with deduplication and from preferences store only inside Tauri", async () => {
    stubTauriWindow({ token: "tok-lang" });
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

  it("routes app_update_* to Tauri plugin when updaterMode=tauri and keeps HTTP in bridge/default mode", async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValue(jsonResponse({ platform: "desktop", status: "idle" }));
    vi.stubGlobal("fetch", fetchMock);

    // Default (omitted) & explicit bridge mode use /local/desktop/update/* HTTP endpoints
    stubTauriWindow({ token: "tok-bridge", updaterMode: "bridge" });
    const bridge = getTauriDesktopBridge();
    await bridge.app_update_check?.(true);
    expect(fetchMock).toHaveBeenCalledWith(
      "/local/desktop/update/check",
      expect.objectContaining({ method: "POST" }),
    );
    expect(updaterCheckMock).not.toHaveBeenCalled();

    // Tauri updater mode routes to plugin-updater and does NOT call /local/desktop/update/*
    fetchMock.mockClear();
    stubTauriWindow({ token: "tok-tauri", updaterMode: "tauri" });
    updaterCheckMock.mockResolvedValueOnce(null);
    await expect(bridge.app_update_check?.(true)).resolves.toMatchObject({
      platform: "desktop",
      status: "up_to_date",
    });
    expect(updaterCheckMock).toHaveBeenCalledTimes(1);
    expect(fetchMock).not.toHaveBeenCalled();

    // Missing __TAURI_INTERNALS__ in updaterMode=tauri never calls plugin-updater
    updaterCheckMock.mockClear();
    stubTauriWindow({ token: "tok-no-int", updaterMode: "tauri", withInternals: false });
    await expect(bridge.app_update_check?.(true)).rejects.toThrow(/Tauri shell runtime/i);
    expect(updaterCheckMock).not.toHaveBeenCalled();
  });
});
