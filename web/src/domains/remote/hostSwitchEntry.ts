import { openInstanceSwitcher } from "@/domains/remote/instanceSwitcher";
import { openAndroidHostManager } from "@/services/capacitorShell";
import type { AccessMode } from "@/services/remoteContext";

export type HostSwitchAction = "android-switch" | "gate-dialog" | "lan-settings" | "back-local";

export interface HostSwitchContext {
  isAndroidShell: boolean;
  accessMode: AccessMode;
  hasActivePeer: boolean;
  canRunWorkspaceSession: boolean;
  routeName?: string | symbol | null;
  mobile?: boolean;
}

export function resolveTopbarHostSwitchAction(ctx: HostSwitchContext): HostSwitchAction | null {
  if (ctx.routeName === "preferences") {
    return null;
  }
  if (ctx.isAndroidShell) {
    return "android-switch";
  }
  if (ctx.accessMode === "gate") {
    return ctx.routeName === "remote-picker" ? null : "gate-dialog";
  }
  if (ctx.accessMode === "lan") {
    return ctx.canRunWorkspaceSession ? "lan-settings" : null;
  }
  if (ctx.mobile && ctx.hasActivePeer) {
    return "back-local";
  }
  return null;
}

export function resolveAppMenuHostSwitchAction(ctx: HostSwitchContext): HostSwitchAction | null {
  if (ctx.isAndroidShell) {
    return "android-switch";
  }
  if (ctx.accessMode === "gate") {
    return "gate-dialog";
  }
  if (ctx.accessMode === "lan" && ctx.canRunWorkspaceSession) {
    return "lan-settings";
  }
  return null;
}

export function resolveInitialStateEscapeAction(ctx: HostSwitchContext): HostSwitchAction | null {
  if (ctx.hasActivePeer) {
    return "back-local";
  }
  if (ctx.isAndroidShell) {
    return "android-switch";
  }
  if (ctx.accessMode === "gate") {
    return "gate-dialog";
  }
  if (ctx.accessMode === "lan" && ctx.canRunWorkspaceSession) {
    return "lan-settings";
  }
  return null;
}

export function executeHostSwitchAction(
  action: HostSwitchAction,
  handlers: {
    openLanSettings: () => void;
    returnToLocal: () => void;
  },
): void {
  if (action === "android-switch") {
    openAndroidHostManager("switch");
    return;
  }
  if (action === "gate-dialog") {
    openInstanceSwitcher();
    return;
  }
  if (action === "lan-settings") {
    handlers.openLanSettings();
    return;
  }
  handlers.returnToLocal();
}
