import type { AppIconName } from "@/components/AppIcon.vue";
import type { ChannelTreeNode } from "@/domains/channel/channelTree";
import { canArchiveChannel } from "@/domains/channel/useChannelArchive";
import type { Channel } from "@/services/channelApi";
import type { ContextMenuItem } from "@/services/contextMenu";

export type ChannelActionKey =
  | "viewDetails"
  | "markRead"
  | "edit"
  | "export"
  | "openExplorer"
  | "openTerminal"
  | "openEditor"
  | "archive"
  | "clear"
  | "unarchive"
  | "delete";

export interface ChannelActionEntry {
  kind: "action";
  key: ChannelActionKey;
  labelKey: string;
  icon: AppIconName;
  tone?: "default" | "destructive";
  disabled?: boolean;
}

export interface ChannelActionSeparator {
  kind: "separator";
}

export type ChannelMenuEntry = ChannelActionEntry | ChannelActionSeparator;

export type ChannelActionNode = Extract<
  ChannelTreeNode,
  { kind: "default" | "custom" | "archived" }
>;

export interface BuildChannelActionsParams {
  node: ChannelTreeNode;
  activeChannelId?: string;
  hasUnread: boolean;
  canOpenWorkspace: boolean;
  disabled?: boolean;
}

export function isChannelActionNode(node: ChannelTreeNode): node is ChannelActionNode {
  return node.kind === "default" || node.kind === "custom" || node.kind === "archived";
}

export function canOpenLocalChannelWorkspace(params: {
  channel: Channel;
  roomId?: string;
  canOpenLocalDesktop: boolean;
  mobile: boolean;
}): boolean {
  const effectiveRoomId = params.channel.roomId || params.roomId;
  return (
    params.canOpenLocalDesktop &&
    !params.mobile &&
    Boolean(effectiveRoomId) &&
    Boolean(params.channel.workingPath?.trim())
  );
}

function appendWorkspaceOpenEntries(
  entries: ChannelMenuEntry[],
  canOpenWorkspace: boolean,
  disabled: boolean,
): void {
  if (!canOpenWorkspace) {
    return;
  }
  entries.push(
    { kind: "separator" },
    {
      kind: "action",
      key: "openExplorer",
      labelKey: "desktopShell.openInExplorer",
      icon: "folder-open",
      disabled,
    },
    {
      kind: "action",
      key: "openTerminal",
      labelKey: "desktopShell.openInTerminal",
      icon: "terminal",
      disabled,
    },
    {
      kind: "action",
      key: "openEditor",
      labelKey: "externalEditor.openAction",
      icon: "external-link",
      disabled,
    },
  );
}

export function buildChannelActions(params: BuildChannelActionsParams): ChannelMenuEntry[] {
  const { node } = params;
  if (!isChannelActionNode(node)) {
    return [];
  }
  if (node.kind === "archived" && node.channel.isDefault) {
    return [];
  }

  const disabled = Boolean(params.disabled);
  const entries: ChannelMenuEntry[] = [
    {
      kind: "action",
      key: "viewDetails",
      labelKey: "timeline.view",
      icon: "info",
    },
  ];

  if (node.kind === "default") {
    if (params.hasUnread) {
      entries.push({
        kind: "action",
        key: "markRead",
        labelKey: "channel.markRead",
        icon: "check-check",
      });
    }
    entries.push({
      kind: "action",
      key: "export",
      labelKey: "channel.exportMarkdown",
      icon: "download",
      disabled,
    });
    appendWorkspaceOpenEntries(entries, params.canOpenWorkspace, disabled);
    entries.push(
      { kind: "separator" },
      {
        kind: "action",
        key: "clear",
        labelKey: "channel.clear",
        icon: "eraser",
        tone: "destructive",
        disabled,
      },
    );
    return entries;
  }

  if (node.kind === "custom") {
    if (params.hasUnread) {
      entries.push({
        kind: "action",
        key: "markRead",
        labelKey: "channel.markRead",
        icon: "check-check",
      });
    }
    entries.push(
      {
        kind: "action",
        key: "edit",
        labelKey: "common.edit",
        icon: "edit",
        disabled,
      },
      {
        kind: "action",
        key: "export",
        labelKey: "channel.exportMarkdown",
        icon: "download",
        disabled,
      },
    );
    appendWorkspaceOpenEntries(entries, params.canOpenWorkspace, disabled);
    entries.push({ kind: "separator" });
    if (canArchiveChannel(node.channel, params.activeChannelId)) {
      entries.push({
        kind: "action",
        key: "archive",
        labelKey: "channel.archive",
        icon: "archive",
        disabled,
      });
    }
    entries.push(
      {
        kind: "action",
        key: "clear",
        labelKey: "channel.clear",
        icon: "eraser",
        disabled,
      },
      {
        kind: "action",
        key: "delete",
        labelKey: "common.delete",
        icon: "trash",
        tone: "destructive",
        disabled,
      },
    );
    return entries;
  }

  entries.push(
    {
      kind: "action",
      key: "edit",
      labelKey: "common.edit",
      icon: "edit",
      disabled,
    },
    {
      kind: "action",
      key: "export",
      labelKey: "channel.exportMarkdown",
      icon: "download",
      disabled,
    },
  );
  appendWorkspaceOpenEntries(entries, params.canOpenWorkspace, disabled);
  entries.push(
    { kind: "separator" },
    {
      kind: "action",
      key: "unarchive",
      labelKey: "channel.restoreAction",
      icon: "refresh",
      disabled,
    },
    {
      kind: "action",
      key: "delete",
      labelKey: "common.delete",
      icon: "trash",
      tone: "destructive",
      disabled,
    },
  );
  return entries;
}

export function buildChannelContextMenuItems(
  params: BuildChannelActionsParams & {
    t: (key: string) => string;
    onAction: (key: ChannelActionKey) => void;
  },
): ContextMenuItem[] {
  return buildChannelActions(params).map((entry, index) => {
    if (entry.kind === "separator") {
      return { kind: "separator", id: `channel-sep-${index}` };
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
