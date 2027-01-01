import { describe, expect, it } from "vitest";

import {
  buildRoomActions,
  buildRoomContextMenuItems,
  type RoomActionKey,
} from "@/domains/room/roomActions";
import { createAppI18n } from "@/i18n";
import type { Room } from "@/services/roomApi";

const baseRoom: Room = {
  id: "room-1",
  name: "Conflua",
  workspacePath: "D:/work/conflua",
  rawWorkspacePath: "D:/work/conflua",
  description: "",
};

describe("roomActions", () => {
  it("builds shared room menu actions with external IDE entry for local desktop rooms", () => {
    const entries = buildRoomActions({
      room: baseRoom,
      hasUnread: true,
      canOpenWorkspace: true,
      collapsed: false,
      canCollapse: true,
      showCollapseAction: true,
    });

    expect(entries.map((entry) => (entry.kind === "separator" ? "---" : entry.key))).toEqual([
      "markRead",
      "edit",
      "collapse",
      "---",
      "openExplorer",
      "openTerminal",
      "openEditor",
      "---",
      "delete",
    ]);
    expect(entries.at(-1)).toMatchObject({
      kind: "action",
      key: "delete",
      tone: "destructive",
    });
  });

  it("hides workspace open actions when remote, web, or workspacePath is missing/blank", () => {
    const remoteOrWeb = buildRoomActions({
      room: baseRoom,
      hasUnread: false,
      canOpenWorkspace: false,
      collapsed: true,
      showCollapseAction: true,
    });
    expect(remoteOrWeb.map((entry) => (entry.kind === "separator" ? "---" : entry.key))).toEqual([
      "edit",
      "uncollapse",
      "---",
      "delete",
    ]);

    const blankPath = buildRoomActions({
      room: { ...baseRoom, workspacePath: "   " },
      hasUnread: false,
      canOpenWorkspace: true,
      showCollapseAction: false,
    });
    expect(blankPath.map((entry) => (entry.kind === "separator" ? "---" : entry.key))).toEqual([
      "edit",
      "---",
      "delete",
    ]);
  });

  it("disables collapse when canCollapse is false and dispatches context menu callbacks", () => {
    const i18n = createAppI18n("zh-CN");
    const invoked: RoomActionKey[] = [];
    const items = buildRoomContextMenuItems({
      room: baseRoom,
      hasUnread: false,
      canOpenWorkspace: true,
      collapsed: false,
      canCollapse: false,
      showCollapseAction: true,
      t: i18n.global.t,
      onAction: (key) => invoked.push(key),
    });

    const collapseItem = items.find((item) => item.id === "collapse");
    expect(collapseItem?.kind).toBeUndefined();
    if (collapseItem && collapseItem.kind !== "separator" && collapseItem.kind !== "submenu") {
      expect(collapseItem.disabled).toBe(true);
    }

    const editorItem = items.find((item) => item.id === "openEditor");
    expect(editorItem).toBeDefined();
    if (editorItem && editorItem.kind !== "separator" && editorItem.kind !== "submenu") {
      expect(editorItem.label).toBe("在外部 IDE 打开");
      void editorItem.onSelect();
    }
    expect(invoked).toEqual(["openEditor"]);
  });
});
