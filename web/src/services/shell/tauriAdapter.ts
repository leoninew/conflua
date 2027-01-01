import type {
  DesktopAddRemoteGatewayInput,
  DesktopLanConfigInput,
  DesktopRemoteAccessConfigInput,
  DesktopShellBridge,
  DesktopUpdateRemoteGatewayInput,
  DesktopWorkspaceEditorInput,
  DesktopWorkspaceTargetOptions,
} from "@/services/shell/desktopBridge";
import { getTauriUpdaterMode, hasTauriInternals, isTauriShell } from "@/services/shell/shellKind";
import {
  cancelTauriUpdateDownload,
  checkTauriUpdate,
  downloadTauriUpdate,
  getTauriUpdateState,
  installTauriUpdate,
  openTauriUpdateDownload,
  resetTauriUpdaterForTest,
} from "@/services/shell/tauriUpdater";

const LOCAL_REMOTE_ACCESS_BASE = "/local/remote-access";

const WINDOWS_EXECUTABLE_FILTERS = [
  { name: "Executable files", extensions: ["exe", "cmd", "bat", "com"] },
  { name: "All files", extensions: ["*"] },
];

export interface TauriShellInfo {
  version: string;
  platform: string;
  trayAvailable: boolean;
}

let lastSyncedLocale: string | undefined;
let cachedShellInfo: TauriShellInfo | null = null;

function isRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === "object" && !Array.isArray(value);
}

function isWindowsClient(): boolean {
  if (cachedShellInfo?.platform) {
    return cachedShellInfo.platform.toLowerCase().startsWith("win");
  }
  if (typeof navigator === "undefined") {
    return false;
  }
  const platformText = `${navigator.platform ?? ""} ${navigator.userAgent ?? ""}`;
  return /win/i.test(platformText);
}

async function fetchJson(
  url: string,
  options: {
    method: "GET" | "PUT" | "POST" | "PATCH" | "DELETE";
    body?: unknown;
  },
): Promise<unknown> {
  if (typeof fetch !== "function") {
    throw new Error("Fetch API is unavailable.");
  }
  const headers: Record<string, string> = {};
  if (options.body !== undefined) {
    headers["Content-Type"] = "application/json";
  }
  const response = await fetch(url, {
    method: options.method,
    credentials: "same-origin",
    headers: Object.keys(headers).length > 0 ? headers : undefined,
    body: options.body !== undefined ? JSON.stringify(options.body) : undefined,
  });
  if (response.status === 204) {
    return undefined;
  }
  let payload: unknown = null;
  try {
    payload = await response.json();
  } catch {
    payload = null;
  }
  if (!response.ok) {
    const detail = isRecord(payload)
      ? typeof payload.detail === "string"
        ? payload.detail
        : typeof payload.error === "string"
          ? payload.error
          : typeof payload.message === "string"
            ? payload.message
            : undefined
      : undefined;
    throw new Error(detail ?? `HTTP ${response.status}`);
  }
  return payload;
}

function remoteAccessRequest(
  path: string,
  method: "GET" | "PUT" | "POST" | "PATCH" | "DELETE",
  body?: unknown,
): Promise<unknown> {
  return fetchJson(`${LOCAL_REMOTE_ACCESS_BASE}${path}`, {
    method,
    body,
  });
}

async function invokeTauri<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  if (!isTauriShell() || !hasTauriInternals()) {
    throw new Error("Tauri shell runtime is unavailable.");
  }
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(command, args);
}

function mapShellState(payload: unknown): {
  trayAvailable: boolean;
  closeBehavior: string;
  platform: string;
} {
  if (!isRecord(payload)) {
    throw new Error("Invalid desktop shell state response.");
  }
  return {
    trayAvailable: payload.trayAvailable,
    closeBehavior: payload.closeBehavior,
    platform: payload.platform,
  } as { trayAvailable: boolean; closeBehavior: string; platform: string };
}

function extractFailures(payload: unknown): unknown[] {
  if (isRecord(payload) && Array.isArray(payload.failures)) {
    return payload.failures;
  }
  return [];
}

function extractInitialDirectory(payload: unknown): string | undefined {
  if (isRecord(payload) && typeof payload.path === "string" && payload.path.trim().length > 0) {
    return payload.path.trim();
  }
  return undefined;
}

function mapDialogSelection(selection: string | string[] | null | undefined): {
  status: "selected" | "cancelled";
  path: string | null;
} {
  const picked = Array.isArray(selection) ? selection[0] : selection;
  if (typeof picked !== "string" || !picked.trim()) {
    return { status: "cancelled", path: null };
  }
  return { status: "selected", path: picked };
}

function normalizeUnreadCount(value: unknown): number {
  return typeof value === "number" && Number.isFinite(value) ? Math.max(0, Math.trunc(value)) : 0;
}

async function resolveInitialDirectory(
  initialPath: string | undefined,
  resolveCommand: boolean,
): Promise<string | undefined> {
  const payload = await invokeTauri<unknown>("desktop_resolve_initial_directory", {
    initialPath: typeof initialPath === "string" ? initialPath : "",
    resolveCommand,
  });
  return extractInitialDirectory(payload);
}

async function pickWithTauriDialog(
  initialPath: string | undefined,
  options: { directory: boolean },
): Promise<{ status: "selected" | "cancelled"; path: string | null }> {
  if (!isTauriShell() || !hasTauriInternals()) {
    throw new Error("Tauri shell runtime is unavailable.");
  }
  const defaultPath = await resolveInitialDirectory(initialPath, !options.directory);
  const { open } = await import("@tauri-apps/plugin-dialog");
  const dialogOptions: Parameters<typeof open>[0] = {
    directory: options.directory,
    multiple: false,
    ...(defaultPath ? { defaultPath } : {}),
    ...(!options.directory && isWindowsClient() ? { filters: WINDOWS_EXECUTABLE_FILTERS } : {}),
  };
  const selected = await open(dialogOptions);
  return mapDialogSelection(selected);
}

/** Reads metadata exposed by the Tauri shell_info command. */
export async function getTauriShellInfo(): Promise<TauriShellInfo | null> {
  if (!isTauriShell() || !hasTauriInternals()) {
    return null;
  }
  try {
    const info = await invokeTauri<unknown>("shell_info");
    if (
      isRecord(info) &&
      typeof info.version === "string" &&
      typeof info.platform === "string" &&
      typeof info.trayAvailable === "boolean"
    ) {
      cachedShellInfo = {
        version: info.version,
        platform: info.platform,
        trayAvailable: info.trayAvailable,
      };
      return cachedShellInfo;
    }
    return null;
  } catch {
    return null;
  }
}

/** Synchronizes the resolved UI locale with the Tauri native tray and exit dialogs. */
export async function syncTauriShellLanguage(locale: string): Promise<boolean> {
  if (!isTauriShell() || !hasTauriInternals()) {
    return false;
  }
  const normalized = typeof locale === "string" ? locale.trim() : "";
  if (!normalized || normalized === lastSyncedLocale) {
    return false;
  }
  try {
    await invokeTauri("shell_sync_language", { locale: normalized });
    lastSyncedLocale = normalized;
    return true;
  } catch {
    return false;
  }
}

function buildWorkspaceActionArgs(
  roomId: string,
  channelId?: string | null,
  options?: DesktopWorkspaceTargetOptions,
): Record<string, unknown> {
  const args: Record<string, unknown> = {
    roomId,
    channelId: channelId ?? null,
  };
  if (options) {
    args.rootId = options.rootId ?? null;
    args.relativePath = options.relativePath ?? null;
  }
  return args;
}

const tauriDesktopBridge: DesktopShellBridge = {
  // Exit flow
  async confirm_exit(closeSessions: boolean) {
    if (closeSessions) {
      const result = await invokeTauri<unknown>("desktop_exit_close_sessions");
      const failures = extractFailures(result);
      if (failures.length > 0 || (isRecord(result) && result.status === "partial")) {
        return { status: "partial", failures };
      }
    } else {
      await invokeTauri("desktop_exit_notify_offline");
    }
    await invokeTauri("exit_app");
    return { status: "closing", failures: [] };
  },
  async force_exit() {
    await invokeTauri("exit_app");
    return { status: "closing", failures: [] };
  },
  async cancel_exit() {
    await invokeTauri("cancel_exit");
    return { status: "cancelled" };
  },

  // Native path picker
  pick_directory(initialPath?: string) {
    return pickWithTauriDialog(initialPath, { directory: true });
  },
  pick_file(initialPath?: string) {
    return pickWithTauriDialog(initialPath, { directory: false });
  },

  // Shell state and unread indicator
  async desktop_shell_get_state() {
    return mapShellState(await invokeTauri("desktop_shell_get_state"));
  },
  async desktop_shell_set_close_behavior(behavior: string) {
    return mapShellState(await invokeTauri("desktop_shell_set_close_behavior", { behavior }));
  },
  desktop_shell_dismiss_portable_migration() {
    return invokeTauri("desktop_shell_dismiss_portable_migration");
  },
  async desktop_shell_set_unread_state(hasUnread: boolean, unreadChannelCount = 0) {
    const count = normalizeUnreadCount(unreadChannelCount);
    await invokeTauri("shell_set_unread", { hasUnread: Boolean(hasUnread), count });
    return { status: "ok" };
  },

  // Application updater
  app_update_get_state() {
    if (getTauriUpdaterMode() === "tauri") {
      return getTauriUpdateState();
    }
    return invokeTauri("desktop_update_get_state");
  },
  app_update_check(manual = true) {
    if (getTauriUpdaterMode() === "tauri") {
      return checkTauriUpdate();
    }
    return invokeTauri("desktop_update_check", { manual: Boolean(manual) });
  },
  app_update_download() {
    if (getTauriUpdaterMode() === "tauri") {
      return downloadTauriUpdate();
    }
    return invokeTauri("desktop_update_download");
  },
  app_update_cancel() {
    if (getTauriUpdaterMode() === "tauri") {
      return cancelTauriUpdateDownload();
    }
    return invokeTauri("desktop_update_cancel");
  },
  app_update_install() {
    if (getTauriUpdaterMode() === "tauri") {
      return installTauriUpdate();
    }
    return invokeTauri("desktop_update_install");
  },
  async app_update_open_download() {
    if (getTauriUpdaterMode() === "tauri") {
      return openTauriUpdateDownload();
    }
    const result = await invokeTauri<unknown>("desktop_update_open_download");
    if (isRecord(result)) {
      return { ok: Boolean(result.ok) };
    }
    return { ok: Boolean(result) };
  },

  // Remote access management (reuses /local/remote-access/* shared with local browser)
  remote_access_get_state() {
    return remoteAccessRequest("/state", "GET");
  },
  remote_access_refresh_state() {
    return remoteAccessRequest("/state?refresh=true", "GET");
  },
  remote_access_save_config(payload: DesktopRemoteAccessConfigInput) {
    return remoteAccessRequest("/config", "PUT", payload);
  },
  remote_access_set_enabled(enabled: boolean) {
    return remoteAccessRequest("/enabled", "POST", { enabled });
  },
  remote_access_add_gateway(payload: DesktopAddRemoteGatewayInput) {
    return remoteAccessRequest("/gateways", "POST", payload);
  },
  remote_access_update_gateway(payload: DesktopUpdateRemoteGatewayInput & { gatewayId: string }) {
    const { gatewayId, ...body } = payload;
    return remoteAccessRequest(`/gateways/${encodeURIComponent(gatewayId)}`, "PATCH", body);
  },
  remote_access_select_gateway(gatewayId: string) {
    return remoteAccessRequest(`/gateways/${encodeURIComponent(gatewayId)}/select`, "POST");
  },
  remote_access_delete_gateway(gatewayId: string) {
    return remoteAccessRequest(`/gateways/${encodeURIComponent(gatewayId)}`, "DELETE");
  },
  remote_access_save_lan_config(payload: DesktopLanConfigInput) {
    return remoteAccessRequest("/lan/config", "PUT", payload);
  },
  remote_access_set_lan_enabled(enabled: boolean) {
    return remoteAccessRequest("/lan/enabled", "POST", { enabled });
  },
  remote_access_approve_pairing(requestId: string) {
    return remoteAccessRequest(`/pairings/${encodeURIComponent(requestId)}/approve`, "POST");
  },
  remote_access_reject_pairing(requestId: string) {
    return remoteAccessRequest(`/pairings/${encodeURIComponent(requestId)}/reject`, "POST");
  },
  remote_access_revoke_grant(grantId: string) {
    return remoteAccessRequest(`/grants/${encodeURIComponent(grantId)}/revoke`, "POST");
  },

  // Local workspace actions
  open_workspace_in_explorer(
    roomId: string,
    channelId?: string | null,
    options?: DesktopWorkspaceTargetOptions,
  ) {
    return invokeTauri(
      "desktop_open_workspace_explorer",
      buildWorkspaceActionArgs(roomId, channelId, options),
    );
  },
  open_workspace_in_terminal(
    roomId: string,
    channelId?: string | null,
    options?: DesktopWorkspaceTargetOptions,
  ) {
    return invokeTauri(
      "desktop_open_workspace_terminal",
      buildWorkspaceActionArgs(roomId, channelId, options),
    );
  },
  open_workspace_in_editor(payload: DesktopWorkspaceEditorInput) {
    return invokeTauri("desktop_open_workspace_editor", {
      roomId: payload.roomId,
      channelId: payload.channelId ?? null,
      rootId: payload.rootId ?? null,
      relativePath: payload.relativePath ?? null,
      line: payload.line ?? null,
      column: payload.column ?? null,
    });
  },
};

/** Returns the Tauri implementation of DesktopShellBridge. */
export function getTauriDesktopBridge(): DesktopShellBridge {
  return tauriDesktopBridge;
}

/** Clears cached locale, shell info, and updater state (for unit tests). */
export function resetTauriAdapterForTest(): void {
  lastSyncedLocale = undefined;
  cachedShellInfo = null;
  resetTauriUpdaterForTest();
}
