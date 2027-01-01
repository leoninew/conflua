import { defineStore } from "pinia";
import { ref } from "vue";

import { isDirectRoom } from "@/domains/room/projectDisplay";
import { isWorkspaceRouteName } from "@/domains/remote/workspaceReturn";
import { useChannelsStore } from "@/stores/channels";
import type { DirectChannelEntry } from "@/stores/directChat";
import { useMemberActivityStore } from "@/stores/memberActivity";
import { useRoomsStore } from "@/stores/rooms";

export function shouldShowAssistantButton(input: {
  canRunWorkspaceSession: boolean;
  routeName: string | symbol | null | undefined;
  hasResolvedRoom: boolean;
  isCurrentRoomDirect: boolean;
}): boolean {
  return (
    input.canRunWorkspaceSession &&
    isWorkspaceRouteName(input.routeName) &&
    input.routeName !== "room" &&
    input.hasResolvedRoom &&
    !input.isCurrentRoomDirect
  );
}

/**
 * Only auto-closes the drawer when explicitly leaving workspace routes or resolving into the
 * built-in direct room. Unresolved transition routes (e.g. project A -> uncached project B)
 * keep the drawer mounted and streaming.
 */
export function shouldCloseAssistantDrawer(input: {
  canRunWorkspaceSession: boolean;
  routeName: string | symbol | null | undefined;
  isCurrentRoomDirect: boolean;
}): boolean {
  return (
    !input.canRunWorkspaceSession ||
    !isWorkspaceRouteName(input.routeName) ||
    input.isCurrentRoomDirect
  );
}

export function hasOpenAssistantOverlay(
  doc: Pick<Document, "querySelector"> | undefined = typeof document !== "undefined"
    ? document
    : undefined,
): boolean {
  if (!doc || typeof doc.querySelector !== "function") {
    return false;
  }
  return (
    doc.querySelector('[role="dialog"][data-state="open"], [role="menu"][data-state="open"]') !==
    null
  );
}

export function hasDirectAssistantActivity(input: {
  directRoomId: string;
  unreadRoomIds: ReadonlyMap<string, ReadonlySet<string>>;
  activeChannelIds: readonly string[];
  isChannelStreaming: (channelId: string) => boolean;
  directEntries: Readonly<Record<string, DirectChannelEntry>>;
}): boolean {
  if (input.unreadRoomIds.has(input.directRoomId)) {
    return true;
  }
  if (input.activeChannelIds.some((channelId) => input.isChannelStreaming(channelId))) {
    return true;
  }
  return Object.values(input.directEntries).some(
    (item) => item.state?.roomId === input.directRoomId && item.activeTurn?.status === "streaming",
  );
}

export const useAssistantDrawerStore = defineStore("assistantDrawer", () => {
  const open = ref(false);
  const selectedChannelId = ref<string | undefined>(undefined);
  const contextAttachmentDismissedScope = ref<string | null>(null);

  function resolveDefaultChannelId(): string | undefined {
    const roomsStore = useRoomsStore();
    const channelsStore = useChannelsStore();
    const directRoom = roomsStore.rooms.find((room) => isDirectRoom(room));
    if (!directRoom) {
      return undefined;
    }
    const current = selectedChannelId.value;
    if (current) {
      const active = channelsStore.activeChannels(directRoom.id);
      if (active.length === 0 || active.some((channel) => channel.id === current)) {
        return current;
      }
    }
    return (
      channelsStore.entryChannelId(directRoom.id) ?? channelsStore.preferredChannel(directRoom.id)
    );
  }

  function isContextDismissed(scopeKey: string | null | undefined): boolean {
    return Boolean(scopeKey && contextAttachmentDismissedScope.value === scopeKey);
  }

  function openDrawer(channelId?: string): void {
    // Strictly mutually exclusive with MemberActivityDrawer so right-side panels never overlap.
    useMemberActivityStore().close();
    if (channelId) {
      selectedChannelId.value = channelId;
    } else if (!selectedChannelId.value) {
      selectedChannelId.value = resolveDefaultChannelId();
    }
    open.value = true;
  }

  function close(): void {
    open.value = false;
  }

  function toggle(): void {
    if (open.value) {
      close();
      return;
    }
    openDrawer();
  }

  function setSelectedChannel(channelId: string | undefined): void {
    selectedChannelId.value = channelId;
  }

  function dismissContextScope(scopeKey: string): void {
    contextAttachmentDismissedScope.value = scopeKey;
  }

  function restoreContextScope(): void {
    contextAttachmentDismissedScope.value = null;
  }

  function reset(): void {
    open.value = false;
    selectedChannelId.value = undefined;
    contextAttachmentDismissedScope.value = null;
  }

  return {
    open,
    selectedChannelId,
    contextAttachmentDismissedScope,
    resolveDefaultChannelId,
    isContextDismissed,
    openDrawer,
    close,
    toggle,
    setSelectedChannel,
    dismissContextScope,
    restoreContextScope,
    reset,
  };
});
