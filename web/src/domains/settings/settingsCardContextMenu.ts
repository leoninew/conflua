import type { ContextMenuItem } from "@/services/contextMenu";

export type SettingsTranslateFn = (key: string, params?: Record<string, unknown>) => string;

export interface BuildLocalDeviceCardMenuParams {
  canRefresh: boolean;
  disabled: boolean;
  translate: SettingsTranslateFn;
  onRefresh: () => void;
}

export function buildLocalDeviceCardMenuItems(
  params: BuildLocalDeviceCardMenuParams,
): ContextMenuItem[] {
  if (!params.canRefresh) {
    return [];
  }
  return [
    {
      id: "device-refresh",
      label: params.translate("gateways.refresh"),
      icon: "refresh",
      disabled: params.disabled,
      onSelect: params.onRefresh,
    },
  ];
}

export interface BuildRemoteDeviceCardMenuParams {
  canRefresh: boolean;
  shareUrl: string | null;
  canRename: boolean;
  canRemove: boolean;
  removeDisabled?: boolean;
  disabled: boolean;
  translate: SettingsTranslateFn;
  onRefresh: () => void;
  onCopyAddress: () => void | Promise<void>;
  onRename: () => void;
  onRemove: () => void;
}

export function buildRemoteDeviceCardMenuItems(
  params: BuildRemoteDeviceCardMenuParams,
): ContextMenuItem[] {
  const { translate } = params;
  const items: ContextMenuItem[] = [];

  if (params.canRefresh) {
    items.push({
      id: "device-refresh",
      label: translate("gateways.refresh"),
      icon: "refresh",
      disabled: params.disabled,
      onSelect: params.onRefresh,
    });
  }
  if (params.shareUrl) {
    items.push({
      id: "device-copy-address",
      label: translate("remoteAccess.copy"),
      icon: "copy",
      disabled: params.disabled,
      onSelect: params.onCopyAddress,
    });
  }
  if (params.canRename) {
    items.push({
      id: "device-rename",
      label: translate("peers.renameShort"),
      icon: "edit",
      disabled: params.disabled,
      onSelect: params.onRename,
    });
  }
  if (params.canRemove) {
    if (items.length > 0) {
      items.push({ kind: "separator" });
    }
    items.push({
      id: "device-remove",
      label: translate("peers.removeDevice"),
      icon: "trash",
      tone: "destructive",
      disabled: params.disabled || Boolean(params.removeDisabled),
      onSelect: params.onRemove,
    });
  }

  return items;
}

export interface BuildGatewayCardMenuParams {
  enabled: boolean;
  busy: boolean;
  translate: SettingsTranslateFn;
  onRefresh: () => void;
  onRename: () => void;
  onDelete: () => void;
}

export function buildGatewayCardMenuItems(params: BuildGatewayCardMenuParams): ContextMenuItem[] {
  const { translate } = params;
  const items: ContextMenuItem[] = [];

  if (params.enabled) {
    items.push({
      id: "gateway-refresh",
      label: translate("gateways.refresh"),
      icon: "refresh",
      disabled: params.busy,
      onSelect: params.onRefresh,
    });
  }

  items.push(
    {
      id: "gateway-rename",
      label: translate("peers.renameShort"),
      icon: "edit",
      disabled: params.busy,
      onSelect: params.onRename,
    },
    { kind: "separator" },
    {
      id: "gateway-delete",
      label: translate("common.delete"),
      icon: "trash",
      tone: "destructive",
      disabled: params.busy || params.enabled,
      onSelect: params.onDelete,
    },
  );

  return items;
}

export interface BuildAuthGrantCardMenuParams {
  isActive: boolean;
  busy: boolean;
  translate: SettingsTranslateFn;
  onRevoke: () => void;
}

export function buildAuthGrantCardMenuItems(
  params: BuildAuthGrantCardMenuParams,
): ContextMenuItem[] {
  if (!params.isActive) {
    return [];
  }
  return [
    {
      id: "auth-grant-revoke",
      label: params.translate("remoteAccess.revoke"),
      icon: "trash",
      tone: "destructive",
      disabled: params.busy,
      onSelect: params.onRevoke,
    },
  ];
}
