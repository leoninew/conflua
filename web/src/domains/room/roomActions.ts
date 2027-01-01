import type { AppIconName } from "@/components/AppIcon.vue";
import type { ContextMenuItem } from "@/services/contextMenu";
import type { Room } from "@/services/roomApi";

export type RoomActionKey =
  | "markRead"
  | "edit"
  | "collapse"
  | "uncollapse"
  | "openExplorer"
  | "openTerminal"
  | "openEditor"
  | "delete";

export interface RoomActionEntry {
  kind: "action";
  key: RoomActionKey;
  labelKey: string;
  icon: AppIconName;
  tone?: "default" | "destructive";
  disabled?: boolean;
}

export interface RoomActionSeparator {
  kind: "separator";
}

export type RoomMenuEntry = RoomActionEntry | RoomActionSeparator;

export interface BuildRoomActionsParams {
  room: Room;
  hasUnread: boolean;
  canOpenWorkspace: boolean;
  collapsed?: boolean;
  canCollapse?: boolean;
  showCollapseAction?: boolean;
}

export function buildRoomActions(params: BuildRoomActionsParams): RoomMenuEntry[] {
  const entries: RoomMenuEntry[] = [];
  if (params.hasUnread) {
    entries.push({
      kind: "action",
      key: "markRead",
      labelKey: "navigation.markRoomRead",
      icon: "check-check",
    });
  }
  entries.push({
    kind: "action",
    key: "edit",
    labelKey: "navigation.edit",
    icon: "edit",
  });
  if (params.showCollapseAction) {
    if (params.collapsed) {
      entries.push({
        kind: "action",
        key: "uncollapse",
        labelKey: "navigation.uncollapse",
        icon: "chevrons-up-down",
      });
    } else {
      entries.push({
        kind: "action",
        key: "collapse",
        labelKey: "navigation.collapse",
        icon: "chevrons-down-up",
        disabled: !params.canCollapse,
      });
    }
  }
  if (params.canOpenWorkspace && Boolean(params.room.workspacePath?.trim())) {
    entries.push(
      { kind: "separator" },
      {
        kind: "action",
        key: "openExplorer",
        labelKey: "desktopShell.openInExplorer",
        icon: "folder-open",
      },
      {
        kind: "action",
        key: "openTerminal",
        labelKey: "desktopShell.openInTerminal",
        icon: "terminal",
      },
      {
        kind: "action",
        key: "openEditor",
        labelKey: "externalEditor.openAction",
        icon: "external-link",
      },
    );
  }
  entries.push(
    { kind: "separator" },
    {
      kind: "action",
      key: "delete",
      labelKey: "common.delete",
      icon: "trash",
      tone: "destructive",
    },
  );
  return entries;
}

export function buildRoomContextMenuItems(
  params: BuildRoomActionsParams & {
    t: (key: string) => string;
    onAction: (key: RoomActionKey) => void;
  },
): ContextMenuItem[] {
  return buildRoomActions(params).map((entry, index) => {
    if (entry.kind === "separator") {
      return { kind: "separator", id: `room-sep-${index}` };
    }
    return {
      id: entry.key,
      label: params.t(entry.labelKey),
      icon: entry.icon,
      tone: entry.tone,
      disabled: entry.disabled,
      onSelect: () => params.onAction(entry.key),
    };
  });
}
