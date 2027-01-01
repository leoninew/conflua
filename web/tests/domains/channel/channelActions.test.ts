import { describe, expect, it } from "vitest";

import {
  buildChannelActions,
  buildChannelContextMenuItems,
  canOpenLocalChannelWorkspace,
  type ChannelActionKey,
} from "@/domains/channel/channelActions";
import type { ChannelTreeNode } from "@/domains/channel/channelTree";
import { createAppI18n } from "@/i18n";
import type { Channel } from "@/services/channelApi";

function makeChannel(overrides: Partial<Channel> = {}): Channel {
  return {
    id: "ch-1",
    roomId: "room-1",
    name: "Feature",
    description: "",
    workingPath: "D:/work/conflua-wt",
    isDefault: false,
    status: "active",
    workspaceKind: "worktree",
    createdAt: null,
    ...overrides,
  };
}

describe("channelActions", () => {
  it("evaluates canOpenLocalChannelWorkspace against desktop, mobile, roomId, and workingPath", () => {
    const channel = makeChannel();
    expect(
      canOpenLocalChannelWorkspace({ channel, canOpenLocalDesktop: true, mobile: false }),
    ).toBe(true);
    expect(
      canOpenLocalChannelWorkspace({ channel, canOpenLocalDesktop: false, mobile: false }),
    ).toBe(false);
    expect(canOpenLocalChannelWorkspace({ channel, canOpenLocalDesktop: true, mobile: true })).toBe(
      false,
    );
    expect(
      canOpenLocalChannelWorkspace({
        channel: makeChannel({ workingPath: "  " }),
        canOpenLocalDesktop: true,
        mobile: false,
      }),
    ).toBe(false);
    expect(
      canOpenLocalChannelWorkspace({
        channel: makeChannel({ roomId: "" }),
        roomId: "room-fallback",
        canOpenLocalDesktop: true,
        mobile: false,
      }),
    ).toBe(true);
  });

  it("builds default, custom active, and archived channel menu groups with export and local open actions", () => {
    const defaultNode: ChannelTreeNode = {
      key: "channel:ch-default",
      kind: "default",
      channel: makeChannel({ id: "ch-default", isDefault: true, workspaceKind: "existing" }),
    };
    const defaultKeys = buildChannelActions({
      node: defaultNode,
      activeChannelId: "ch-other",
      hasUnread: true,
      canOpenWorkspace: true,
    }).map((entry) => (entry.kind === "separator" ? "---" : entry.key));
    expect(defaultKeys).toEqual([
      "viewDetails",
      "markRead",
      "export",
      "---",
      "openExplorer",
      "openTerminal",
      "openEditor",
      "---",
      "clear",
    ]);

    const customNode: ChannelTreeNode = {
      key: "channel:ch-custom",
      kind: "custom",
      channel: makeChannel({ id: "ch-custom" }),
    };
    // Inactive custom channel can be archived
    expect(
      buildChannelActions({
        node: customNode,
        activeChannelId: "ch-default",
        hasUnread: false,
        canOpenWorkspace: true,
      }).map((entry) => (entry.kind === "separator" ? "---" : entry.key)),
    ).toEqual([
      "viewDetails",
      "edit",
      "export",
      "---",
      "openExplorer",
      "openTerminal",
      "openEditor",
      "---",
      "archive",
      "clear",
      "delete",
    ]);
    // Missing activeChannelId hides archive and non-desktop hides workspace actions
    expect(
      buildChannelActions({
        node: customNode,
        activeChannelId: undefined,
        hasUnread: false,
        canOpenWorkspace: false,
      }).map((entry) => (entry.kind === "separator" ? "---" : entry.key)),
    ).toEqual(["viewDetails", "edit", "export", "---", "clear", "delete"]);

    const archivedNode: ChannelTreeNode = {
      key: "channel:ch-arch",
      kind: "archived",
      channel: makeChannel({ id: "ch-arch", status: "archived" }),
    };
    expect(
      buildChannelActions({
        node: archivedNode,
        activeChannelId: "ch-default",
        hasUnread: true,
        canOpenWorkspace: true,
      }).map((entry) => (entry.kind === "separator" ? "---" : entry.key)),
    ).toEqual([
      "viewDetails",
      "edit",
      "export",
      "---",
      "openExplorer",
      "openTerminal",
      "openEditor",
      "---",
      "unarchive",
      "delete",
    ]);
  });

  it("returns empty actions for static placeholder nodes and archived default channel", () => {
    const staticNodes: ChannelTreeNode[] = [
      { key: "archived-root", kind: "archived-root", children: [] },
      { key: "archived-status", kind: "archived-status", status: "loading" },
      { key: "archived-load-more", kind: "archived-load-more", loading: false },
      {
        key: "channel:ch-arch-default",
        kind: "archived",
        channel: makeChannel({ id: "ch-arch-default", isDefault: true, status: "archived" }),
      },
    ];
    for (const node of staticNodes) {
      expect(
        buildChannelActions({
          node,
          hasUnread: false,
          canOpenWorkspace: true,
        }),
      ).toEqual([]);
    }
  });

  it("converts channel actions into localized context menu items", () => {
    const i18n = createAppI18n("zh-CN");
    const invoked: ChannelActionKey[] = [];
    const items = buildChannelContextMenuItems({
      node: { key: "channel:ch-1", kind: "custom", channel: makeChannel() },
      activeChannelId: "ch-default",
      hasUnread: false,
      canOpenWorkspace: true,
      t: i18n.global.t,
      onAction: (key) => invoked.push(key),
    });

    const exportItem = items.find((item) => item.id === "export");
    expect(exportItem).toBeDefined();
    if (exportItem && exportItem.kind !== "separator" && exportItem.kind !== "submenu") {
      expect(exportItem.label).toBe("导出 Markdown");
      void exportItem.onSelect();
    }
    expect(invoked).toEqual(["export"]);
  });
});
