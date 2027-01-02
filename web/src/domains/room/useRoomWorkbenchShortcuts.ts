import type { Ref } from "vue";

import { stepActiveChannelId } from "@/domains/channel/channelSelection";
import type { RoomMainTab } from "@/domains/room/useRoomPanel";
import type { Channel } from "@/services/channelApi";
import { useKeyboardShortcut } from "@/services/keyboardShortcuts";

export interface RoomWorkbenchShortcutsOptions {
  active: () => boolean;
  mobile: () => boolean;
  hasRoomContext: () => boolean;
  isArchivedChannel: () => boolean;
  tasksEnabled?: () => boolean;
  detailsEnabled?: () => boolean;
  drawerOpen: () => boolean;
  orderedActiveChannels: () => readonly Pick<Channel, "id">[];
  currentChannelId: () => string | undefined;
  sidebarView: Ref<"channels" | "files">;
  activeMainTab: Ref<RoomMainTab>;
  selectChannel: (channelId: string) => void | Promise<void>;
  focusEditorInChat: () => void | Promise<void>;
  openSearch: () => void | Promise<void>;
  toggleNavigation: () => void;
  toggleDetails: () => void;
}

export function useRoomWorkbenchShortcuts(options: RoomWorkbenchShortcutsOptions) {
  function stepChannel(delta: -1 | 1): boolean {
    const currentId = options.currentChannelId();
    const nextId = stepActiveChannelId(options.orderedActiveChannels(), currentId, delta);
    if (!nextId || nextId === currentId) {
      return false;
    }
    void options.selectChannel(nextId);
    return true;
  }

  const workbenchShortcutsEnabled = () =>
    options.active() && !options.mobile() && options.hasRoomContext();

  useKeyboardShortcut(
    "focus-composer",
    () => {
      options.sidebarView.value = "channels";
      void options.focusEditorInChat();
    },
    {
      enabled: () => workbenchShortcutsEnabled() && !options.isArchivedChannel(),
    },
  );

  useKeyboardShortcut(
    "search-messages",
    () => {
      options.sidebarView.value = "channels";
      void options.openSearch();
    },
    {
      enabled: workbenchShortcutsEnabled,
    },
  );

  useKeyboardShortcut("prev-channel", () => stepChannel(-1), {
    enabled: () => workbenchShortcutsEnabled() && options.orderedActiveChannels().length >= 2,
  });

  useKeyboardShortcut("next-channel", () => stepChannel(1), {
    enabled: () => workbenchShortcutsEnabled() && options.orderedActiveChannels().length >= 2,
  });

  useKeyboardShortcut(
    "switch-tab-chat",
    () => {
      options.sidebarView.value = "channels";
      options.activeMainTab.value = "chat";
    },
    {
      enabled: workbenchShortcutsEnabled,
    },
  );

  useKeyboardShortcut(
    "switch-tab-tasks",
    () => {
      options.sidebarView.value = "channels";
      options.activeMainTab.value = "tasks";
    },
    {
      enabled: () => workbenchShortcutsEnabled() && (options.tasksEnabled?.() ?? true),
    },
  );

  useKeyboardShortcut(
    "toggle-left-sidebar",
    () => {
      options.toggleNavigation();
    },
    {
      enabled: workbenchShortcutsEnabled,
    },
  );

  useKeyboardShortcut(
    "toggle-right-panel",
    () => {
      options.toggleDetails();
    },
    {
      enabled: () => workbenchShortcutsEnabled() && (options.detailsEnabled?.() ?? true),
      allowWhenModalOpen: () =>
        options.drawerOpen() &&
        typeof document !== "undefined" &&
        document.querySelector(
          '[role="dialog"][data-state="open"]:not(.model-popover):not(.room-details-drawer)',
        ) === null,
    },
  );

  return { stepChannel, workbenchShortcutsEnabled };
}
