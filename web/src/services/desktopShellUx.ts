import { computed, ref } from "vue";

import { subscribeUnreadSummary } from "@/services/messageAlerts";
import { activePeer, isDesktopShell } from "@/services/remoteContext";
import {
  getDesktopShellBridge,
  onDesktopShellReady,
  type DesktopShellBridge,
  type DesktopWorkspaceEditorInput,
  type DesktopWorkspaceTargetOptions,
} from "@/services/shell/desktopBridge";
import type { ExternalEditorPreference } from "@/services/preferencesApi";

export type DesktopCloseBehavior = "ask" | "minimize_to_tray" | "exit";

export interface DesktopShellState {
  trayAvailable: boolean;
  closeBehavior: DesktopCloseBehavior;
  platform: string;
}

export type DesktopWorkspaceOpenResult = {
  status:
    | "ok"
    | "not_found"
    | "missing_path"
    | "invalid_request"
    | "invalid_path"
    | "unsupported"
    | "error";
  code?: string;
  editor?: string;
  message?: string;
};

const VALID_CLOSE_BEHAVIORS: ReadonlySet<DesktopCloseBehavior> = new Set([
  "ask",
  "minimize_to_tray",
  "exit",
]);

const bridgeRevision = ref(0);
let readyWindow: Window | undefined;
let unsubscribeReady: (() => void) | undefined;

function onDesktopReady(): void {
  bridgeRevision.value += 1;
}

function ensureDesktopShellReadyListener(): void {
  if (typeof window === "undefined" || typeof window.addEventListener !== "function") {
    return;
  }
  if (readyWindow === window) {
    return;
  }
  unsubscribeReady?.();
  readyWindow = window;
  unsubscribeReady = onDesktopShellReady(onDesktopReady);
}

ensureDesktopShellReadyListener();

function getDesktopApi(): DesktopShellBridge | undefined {
  return getDesktopShellBridge();
}

function isPlainRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === "object" && !Array.isArray(value);
}

function parseDesktopShellState(value: unknown): DesktopShellState {
  if (!isPlainRecord(value)) {
    throw new Error("Invalid desktop shell state response.");
  }
  if (
    typeof value.trayAvailable !== "boolean" ||
    typeof value.closeBehavior !== "string" ||
    !VALID_CLOSE_BEHAVIORS.has(value.closeBehavior as DesktopCloseBehavior) ||
    typeof value.platform !== "string"
  ) {
    throw new Error("Malformed desktop shell state payload.");
  }
  return {
    trayAvailable: value.trayAvailable,
    closeBehavior: value.closeBehavior as DesktopCloseBehavior,
    platform: value.platform,
  };
}

const VALID_WORKSPACE_OPEN_STATUSES: ReadonlySet<DesktopWorkspaceOpenResult["status"]> = new Set([
  "ok",
  "not_found",
  "missing_path",
  "invalid_request",
  "invalid_path",
  "unsupported",
  "error",
]);

function parseWorkspaceOpenResult(value: unknown): DesktopWorkspaceOpenResult {
  if (!isPlainRecord(value) || typeof value.status !== "string") {
    throw new Error("Invalid workspace open response.");
  }
  if (VALID_WORKSPACE_OPEN_STATUSES.has(value.status as DesktopWorkspaceOpenResult["status"])) {
    const status = value.status as DesktopWorkspaceOpenResult["status"];
    return {
      status,
      ...(typeof value.code === "string" ? { code: value.code } : {}),
      ...(typeof value.editor === "string" ? { editor: value.editor } : {}),
      ...(typeof value.message === "string" ? { message: value.message } : {}),
    };
  }
  throw new Error("Unsupported workspace open status.");
}

/** True only inside the local PC desktop shell (never when controlling a remote peer or on browser/Android). */
export const canOpenLocalDesktopWorkspace = computed(() => {
  ensureDesktopShellReadyListener();
  void bridgeRevision.value;
  return isDesktopShell() && !activePeer.value;
});

/** Reads desktop tray capability and configured close behavior from the desktop shell bridge. */
export async function fetchDesktopShellState(): Promise<DesktopShellState | null> {
  if (!isDesktopShell()) {
    return null;
  }
  const api = getDesktopApi();
  if (typeof api?.desktop_shell_get_state !== "function") {
    return null;
  }
  return parseDesktopShellState(await api.desktop_shell_get_state());
}

/** Updates and persists the desktop window close behavior via the desktop shell bridge. */
export async function saveDesktopCloseBehavior(
  behavior: DesktopCloseBehavior,
): Promise<DesktopShellState | null> {
  if (!VALID_CLOSE_BEHAVIORS.has(behavior)) {
    throw new Error(`Invalid close behavior: ${behavior}`);
  }
  if (!isDesktopShell()) {
    return null;
  }
  const api = getDesktopApi();
  if (typeof api?.desktop_shell_set_close_behavior !== "function") {
    return null;
  }
  return parseDesktopShellState(await api.desktop_shell_set_close_behavior(behavior));
}

/** Pushes aggregated unread indicator state to the native desktop tray controller. */
export async function syncDesktopUnreadState(
  hasUnread: boolean,
  unreadChannelCount = 0,
): Promise<boolean> {
  if (!isDesktopShell()) {
    return false;
  }
  const api = getDesktopApi();
  if (typeof api?.desktop_shell_set_unread_state !== "function") {
    return false;
  }
  const count =
    typeof unreadChannelCount === "number" && Number.isFinite(unreadChannelCount)
      ? Math.max(0, Math.trunc(unreadChannelCount))
      : 0;
  try {
    await api.desktop_shell_set_unread_state(Boolean(hasUnread), count);
    return true;
  } catch {
    return false;
  }
}

/** Opens the local registered room/channel workspace directory (or reveals a file) in the OS file manager. */
export async function openWorkspaceInExplorer(
  roomId: string,
  channelId?: string | null,
  options?: DesktopWorkspaceTargetOptions,
): Promise<DesktopWorkspaceOpenResult> {
  if (!canOpenLocalDesktopWorkspace.value) {
    return { status: "unsupported" };
  }
  const api = getDesktopApi();
  if (typeof api?.open_workspace_in_explorer !== "function") {
    return { status: "unsupported" };
  }
  const result =
    options !== undefined
      ? await api.open_workspace_in_explorer(roomId, channelId ?? null, options)
      : await api.open_workspace_in_explorer(roomId, channelId ?? null);
  return parseWorkspaceOpenResult(result);
}

/** Opens a native OS terminal in the local registered room/channel workspace directory (or file parent directory). */
export async function openWorkspaceInTerminal(
  roomId: string,
  channelId?: string | null,
  options?: DesktopWorkspaceTargetOptions,
): Promise<DesktopWorkspaceOpenResult> {
  if (!canOpenLocalDesktopWorkspace.value) {
    return { status: "unsupported" };
  }
  const api = getDesktopApi();
  if (typeof api?.open_workspace_in_terminal !== "function") {
    return { status: "unsupported" };
  }
  const result =
    options !== undefined
      ? await api.open_workspace_in_terminal(roomId, channelId ?? null, options)
      : await api.open_workspace_in_terminal(roomId, channelId ?? null);
  return parseWorkspaceOpenResult(result);
}

/** Opens the local registered room/channel/root workspace (and optional file/line) in an external IDE. */
export async function openWorkspaceInEditor(
  payload: DesktopWorkspaceEditorInput,
): Promise<DesktopWorkspaceOpenResult> {
  if (!canOpenLocalDesktopWorkspace.value) {
    return { status: "unsupported" };
  }
  const api = getDesktopApi();
  if (typeof api?.open_workspace_in_editor !== "function") {
    return { status: "unsupported", code: "editor_unavailable" };
  }
  return parseWorkspaceOpenResult(
    await api.open_workspace_in_editor({
      roomId: payload.roomId,
      channelId: payload.channelId ?? null,
      rootId: payload.rootId ?? null,
      relativePath: payload.relativePath ?? null,
      line: payload.line ?? null,
      column: payload.column ?? null,
    }),
  );
}

export function formatExternalEditorLabel(editor: ExternalEditorPreference | undefined): string {
  switch (editor) {
    case "vscode":
      return "VS Code";
    case "cursor":
      return "Cursor";
    case "windsurf":
      return "Windsurf";
    case "custom":
      return "IDE";
    default:
      return "IDE";
  }
}

/** Connects the unread summary bus to the desktop tray icon bridge with deduplication. */
export function initDesktopShellUnreadBridge(): () => void {
  let lastSynced: { hasUnread: boolean; unreadChannelCount: number } | undefined;

  const unsubscribe = subscribeUnreadSummary((summary) => {
    if (!isDesktopShell()) {
      return;
    }
    const hasUnread = Boolean(summary.hasUnread);
    const unreadChannelCount =
      typeof summary.unreadChannelCount === "number" && Number.isFinite(summary.unreadChannelCount)
        ? Math.max(0, Math.trunc(summary.unreadChannelCount))
        : 0;
    if (
      lastSynced &&
      lastSynced.hasUnread === hasUnread &&
      lastSynced.unreadChannelCount === unreadChannelCount
    ) {
      return;
    }
    lastSynced = { hasUnread, unreadChannelCount };
    void syncDesktopUnreadState(hasUnread, unreadChannelCount).catch(() => undefined);
  });

  return () => {
    unsubscribe();
    lastSynced = undefined;
  };
}

/** Resets bridge readiness cache and listeners for unit tests. */
export function resetDesktopShellUxForTest(): void {
  unsubscribeReady?.();
  unsubscribeReady = undefined;
  readyWindow = undefined;
  bridgeRevision.value += 1;
  ensureDesktopShellReadyListener();
}
