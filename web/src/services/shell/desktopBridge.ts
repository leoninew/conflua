import { ensureDesktopEventsStarted } from "@/services/shell/desktopEvents";
import { isTauriShell } from "@/services/shell/shellKind";
import { getTauriDesktopBridge, syncTauriShellLanguage } from "@/services/shell/tauriAdapter";

export interface DesktopLanConfigInput {
  enabled?: boolean;
  port?: number;
  host?: string;
  interfaces?: string[];
}

export interface DesktopRemoteAccessConfigInput {
  gateUrl: string;
  serverDeviceId?: string;
  deviceSecret?: string;
  enabled?: boolean;
}

export interface DesktopAddRemoteGatewayInput {
  url: string;
  label?: string;
  activate?: boolean;
}

export interface DesktopUpdateRemoteGatewayInput {
  label?: string;
  url?: string;
  enabled?: boolean;
}

export interface DesktopWorkspaceTargetOptions {
  rootId?: string | null;
  relativePath?: string | null;
}

export interface DesktopWorkspaceEditorInput {
  roomId: string;
  channelId?: string | null;
  rootId?: string | null;
  relativePath?: string | null;
  line?: number | null;
  column?: number | null;
}

export interface DesktopShellBridge {
  // Exit flow
  confirm_exit?: (closeSessions: boolean) => Promise<unknown> | unknown;
  force_exit?: () => Promise<unknown> | unknown;
  cancel_exit?: () => Promise<unknown> | unknown;

  // Native path picker
  pick_directory?: (initialPath?: string) => Promise<unknown> | unknown;
  pick_file?: (initialPath?: string) => Promise<unknown> | unknown;

  // Shell state and unread indicator
  desktop_shell_get_state?: () => Promise<unknown> | unknown;
  desktop_shell_set_close_behavior?: (behavior: string) => Promise<unknown> | unknown;
  desktop_shell_dismiss_portable_migration?: () => Promise<unknown> | unknown;
  desktop_shell_set_unread_state?: (
    hasUnread: boolean,
    unreadChannelCount?: number,
  ) => Promise<unknown> | unknown;

  // Application updater
  app_update_get_state?: () => Promise<unknown> | unknown;
  app_update_check?: (manual?: boolean) => Promise<unknown> | unknown;
  app_update_download?: () => Promise<unknown> | unknown;
  app_update_cancel?: () => Promise<unknown> | unknown;
  app_update_install?: () => Promise<unknown> | unknown;
  app_update_open_download?: () => Promise<unknown> | unknown;

  // Remote access management
  remote_access_get_state?: () => Promise<unknown> | unknown;
  remote_access_refresh_state?: () => Promise<unknown> | unknown;
  remote_access_save_config?: (
    payload: DesktopRemoteAccessConfigInput,
  ) => Promise<unknown> | unknown;
  remote_access_set_enabled?: (enabled: boolean) => Promise<unknown> | unknown;
  remote_access_add_gateway?: (payload: DesktopAddRemoteGatewayInput) => Promise<unknown> | unknown;
  remote_access_update_gateway?: (
    payload: DesktopUpdateRemoteGatewayInput & { gatewayId: string },
  ) => Promise<unknown> | unknown;
  remote_access_select_gateway?: (gatewayId: string) => Promise<unknown> | unknown;
  remote_access_delete_gateway?: (gatewayId: string) => Promise<unknown> | unknown;
  remote_access_save_lan_config?: (payload: DesktopLanConfigInput) => Promise<unknown> | unknown;
  remote_access_set_lan_enabled?: (enabled: boolean) => Promise<unknown> | unknown;
  remote_access_approve_pairing?: (requestId: string) => Promise<unknown> | unknown;
  remote_access_reject_pairing?: (requestId: string) => Promise<unknown> | unknown;
  remote_access_revoke_grant?: (grantId: string) => Promise<unknown> | unknown;

  // Local workspace actions
  open_workspace_in_explorer?: (
    roomId: string,
    channelId?: string | null,
    options?: DesktopWorkspaceTargetOptions,
  ) => Promise<unknown> | unknown;
  open_workspace_in_terminal?: (
    roomId: string,
    channelId?: string | null,
    options?: DesktopWorkspaceTargetOptions,
  ) => Promise<unknown> | unknown;
  open_workspace_in_editor?: (payload: DesktopWorkspaceEditorInput) => Promise<unknown> | unknown;
}

/** Returns the active Tauri desktop shell bridge implementation, if running in Tauri. */
export function getDesktopShellBridge(): DesktopShellBridge | undefined {
  if (!isTauriShell()) {
    return undefined;
  }
  ensureDesktopEventsStarted();
  return getTauriDesktopBridge();
}

/** Subscribes to desktop shell readiness events and returns an unsubscribe callback. */
export function onDesktopShellReady(listener: () => void): () => void {
  if (!isTauriShell()) {
    return () => {};
  }
  ensureDesktopEventsStarted();
  let cancelled = false;
  queueMicrotask(() => {
    if (!cancelled) {
      listener();
    }
  });
  return () => {
    cancelled = true;
  };
}

/** Synchronizes the resolved UI locale with the active native desktop shell (Tauri only). */
export function syncDesktopShellLanguage(locale: string): Promise<boolean> {
  if (!isTauriShell()) {
    return Promise.resolve(false);
  }
  return syncTauriShellLanguage(locale);
}
