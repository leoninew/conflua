import { openInstanceSwitcher } from "@/domains/remote/instanceSwitcher";
import { openAndroidGatewayManager } from "@/services/capacitorShell";
import type { AccessMode } from "@/services/remoteContext";

export type HostSwitchAction =
  "android-gateway" | "web-gateway-settings" | "gate-dialog" | "back-local";

export interface HostSwitchContext {
  isAndroidShell: boolean;
  accessMode: AccessMode;
  hasActivePeer: boolean;
  canRunWorkspaceSession: boolean;
  routeName?: string | symbol | null;
  mobile?: boolean;
}

export function resolveAppMenuHostSwitchAction(ctx: HostSwitchContext): HostSwitchAction | null {
  if (ctx.isAndroidShell) {
    return "android-gateway";
  }
  if (ctx.accessMode === "gate" || ctx.accessMode === "lan") {
    return ctx.canRunWorkspaceSession ? "web-gateway-settings" : null;
  }
  if (ctx.mobile && ctx.hasActivePeer) {
    return "back-local";
  }
  return null;
}

export function resolveInitialStateEscapeActions(ctx: HostSwitchContext): HostSwitchAction[] {
  if (ctx.hasActivePeer) {
    return ["back-local"];
  }
  if (ctx.isAndroidShell) {
    return ctx.accessMode === "gate" ? ["gate-dialog", "android-gateway"] : ["android-gateway"];
  }
  if (ctx.accessMode === "gate") {
    return ["gate-dialog"];
  }
  if (ctx.accessMode === "lan" && ctx.canRunWorkspaceSession) {
    return ["web-gateway-settings"];
  }
  return [];
}

export function resolveInitialStateEscapeAction(ctx: HostSwitchContext): HostSwitchAction | null {
  return resolveInitialStateEscapeActions(ctx)[0] ?? null;
}

export function executeHostSwitchAction(
  action: HostSwitchAction,
  handlers: {
    openGatewaySettings: () => void;
    returnToLocal: () => void;
  },
): void {
  if (action === "android-gateway") {
    openAndroidGatewayManager("list");
    return;
  }
  if (action === "web-gateway-settings") {
    handlers.openGatewaySettings();
    return;
  }
  if (action === "gate-dialog") {
    openInstanceSwitcher();
    return;
  }
  handlers.returnToLocal();
}
