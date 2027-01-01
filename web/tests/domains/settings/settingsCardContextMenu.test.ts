import { describe, expect, it, vi } from "vitest";

import {
  buildAuthGrantCardMenuItems,
  buildGatewayCardMenuItems,
  buildLocalDeviceCardMenuItems,
  buildRemoteDeviceCardMenuItems,
} from "@/domains/settings/settingsCardContextMenu";
import type { ContextMenuActionItem, ContextMenuItem } from "@/services/contextMenu";

const passthroughTranslate = (key: string) => key;

function actionItems(items: readonly ContextMenuItem[]): ContextMenuActionItem[] {
  return items.filter((item): item is ContextMenuActionItem => item.kind !== "separator");
}

function findAction(items: readonly ContextMenuItem[], id: string): ContextMenuActionItem {
  const found = actionItems(items).find((item) => item.id === id);
  expect(found, `missing item ${id}`).toBeDefined();
  return found!;
}

describe("settingsCardContextMenu", () => {
  it("builds local device card menu only when refresh is permitted", () => {
    expect(
      buildLocalDeviceCardMenuItems({
        canRefresh: false,
        disabled: false,
        translate: passthroughTranslate,
        onRefresh: vi.fn(),
      }),
    ).toEqual([]);

    const onRefresh = vi.fn();
    const items = buildLocalDeviceCardMenuItems({
      canRefresh: true,
      disabled: true,
      translate: passthroughTranslate,
      onRefresh,
    });
    expect(actionItems(items).map((item) => item.id)).toEqual(["device-refresh"]);
    expect(findAction(items, "device-refresh").disabled).toBe(true);
    expect(findAction(items, "device-refresh").label).toBe("gateways.refresh");
    expect(findAction(items, "device-refresh").icon).toBe("refresh");
  });

  it("builds remote device card menu matching existing permissions and disabled flags", () => {
    expect(
      buildRemoteDeviceCardMenuItems({
        canRefresh: false,
        shareUrl: null,
        canRename: false,
        canRemove: false,
        disabled: false,
        translate: passthroughTranslate,
        onRefresh: vi.fn(),
        onCopyAddress: vi.fn(),
        onRename: vi.fn(),
        onRemove: vi.fn(),
      }),
    ).toEqual([]);

    const onRefresh = vi.fn();
    const onCopyAddress = vi.fn();
    const onRename = vi.fn();
    const onRemove = vi.fn();
    const items = buildRemoteDeviceCardMenuItems({
      canRefresh: true,
      shareUrl: "https://relay.example.com/pair",
      canRename: true,
      canRemove: true,
      removeDisabled: true,
      disabled: false,
      translate: passthroughTranslate,
      onRefresh,
      onCopyAddress,
      onRename,
      onRemove,
    });

    expect(items.map((item) => (item.kind === "separator" ? "sep" : item.id))).toEqual([
      "device-refresh",
      "device-copy-address",
      "device-rename",
      "sep",
      "device-remove",
    ]);
    expect(findAction(items, "device-refresh").disabled).toBe(false);
    expect(findAction(items, "device-copy-address").disabled).toBe(false);
    expect(findAction(items, "device-rename").disabled).toBe(false);
    expect(findAction(items, "device-remove").tone).toBe("destructive");
    expect(findAction(items, "device-remove").disabled).toBe(true);

    const busyItems = buildRemoteDeviceCardMenuItems({
      canRefresh: true,
      shareUrl: "https://relay.example.com/pair",
      canRename: true,
      canRemove: true,
      removeDisabled: false,
      disabled: true,
      translate: passthroughTranslate,
      onRefresh,
      onCopyAddress,
      onRename,
      onRemove,
    });
    for (const item of actionItems(busyItems)) {
      expect(item.disabled).toBe(true);
    }
  });

  it("builds gateway card menu forbidding delete while enabled or busy", () => {
    const enabledItems = buildGatewayCardMenuItems({
      enabled: true,
      busy: false,
      translate: passthroughTranslate,
      onRefresh: vi.fn(),
      onRename: vi.fn(),
      onDelete: vi.fn(),
    });
    expect(enabledItems.map((item) => (item.kind === "separator" ? "sep" : item.id))).toEqual([
      "gateway-refresh",
      "gateway-rename",
      "sep",
      "gateway-delete",
    ]);
    expect(findAction(enabledItems, "gateway-refresh").disabled).toBe(false);
    expect(findAction(enabledItems, "gateway-rename").disabled).toBe(false);
    expect(findAction(enabledItems, "gateway-delete").tone).toBe("destructive");
    expect(findAction(enabledItems, "gateway-delete").disabled).toBe(true);

    const disabledItems = buildGatewayCardMenuItems({
      enabled: false,
      busy: false,
      translate: passthroughTranslate,
      onRefresh: vi.fn(),
      onRename: vi.fn(),
      onDelete: vi.fn(),
    });
    expect(disabledItems.map((item) => (item.kind === "separator" ? "sep" : item.id))).toEqual([
      "gateway-rename",
      "sep",
      "gateway-delete",
    ]);
    expect(findAction(disabledItems, "gateway-delete").disabled).toBe(false);

    const busyItems = buildGatewayCardMenuItems({
      enabled: false,
      busy: true,
      translate: passthroughTranslate,
      onRefresh: vi.fn(),
      onRename: vi.fn(),
      onDelete: vi.fn(),
    });
    for (const item of actionItems(busyItems)) {
      expect(item.disabled).toBe(true);
    }
  });

  it("builds auth grant card menu only for active grants and never for revoked cards", () => {
    expect(
      buildAuthGrantCardMenuItems({
        isActive: false,
        busy: false,
        translate: passthroughTranslate,
        onRevoke: vi.fn(),
      }),
    ).toEqual([]);

    const onRevoke = vi.fn();
    const activeItems = buildAuthGrantCardMenuItems({
      isActive: true,
      busy: false,
      translate: passthroughTranslate,
      onRevoke,
    });
    expect(actionItems(activeItems).map((item) => item.id)).toEqual(["auth-grant-revoke"]);
    expect(findAction(activeItems, "auth-grant-revoke").tone).toBe("destructive");
    expect(findAction(activeItems, "auth-grant-revoke").disabled).toBe(false);

    const busyItems = buildAuthGrantCardMenuItems({
      isActive: true,
      busy: true,
      translate: passthroughTranslate,
      onRevoke,
    });
    expect(findAction(busyItems, "auth-grant-revoke").disabled).toBe(true);
  });
});
