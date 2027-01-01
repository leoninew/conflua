import { createPinia, setActivePinia } from "pinia";
import { beforeEach, describe, expect, it } from "vitest";

import { roomCacheKey } from "@/services/cacheKeys";
import { findShortcutConflict } from "@/services/keyboardShortcuts";
import type { Member } from "@/services/roomApi";
import {
  hasDirectAssistantActivity,
  hasOpenAssistantOverlay,
  shouldCloseAssistantDrawer,
  shouldShowAssistantButton,
  useAssistantDrawerStore,
} from "@/stores/assistantDrawer";
import { useChannelsStore } from "@/stores/channels";
import { useDirectChatStore } from "@/stores/directChat";
import { useMemberActivityStore } from "@/stores/memberActivity";
import { useRoomsStore } from "@/stores/rooms";

const agentMember: Member = {
  id: "m-agent",
  kind: "agent",
  sessionId: "s-1",
  name: "Claude",
  initials: "C",
  presence: "available",
  activity: "",
  activitySource: "session",
  observedAt: null,
  deletedAt: null,
};

describe("useAssistantDrawerStore and header logic", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
  });

  it("resolves default direct channel, remembers selection, and manages context dismissal", () => {
    const rooms = useRoomsStore();
    const channels = useChannelsStore();
    const store = useAssistantDrawerStore();

    rooms.rooms = [
      {
        id: "r-direct",
        name: "Chats",
        description: "",
        workspacePath: "/home/alice/.conflua/chats",
        rawWorkspacePath: "/home/alice/.conflua/chats",
        roomKind: "direct",
        createdAt: null,
      },
    ];
    channels.byRoom[roomCacheKey("r-direct", "channels")] = [
      {
        id: "ch-direct-default",
        roomId: "r-direct",
        name: "default",
        description: "",
        workingPath: "/home/alice/.conflua/chats",
        isDefault: true,
        status: "active",
        workspaceKind: "existing",
        createdAt: null,
      },
      {
        id: "ch-direct-recent",
        roomId: "r-direct",
        name: "Recent",
        description: "",
        workingPath: "/home/alice/.conflua/chats",
        isDefault: false,
        status: "active",
        workspaceKind: "existing",
        createdAt: null,
      },
    ];
    // No remembered channel yet -> falls back to default channel
    expect(store.resolveDefaultChannelId()).toBe("ch-direct-default");
    channels.remember("r-direct", "ch-direct-recent");

    expect(store.open).toBe(false);
    expect(store.selectedChannelId).toBeUndefined();

    store.openDrawer();
    expect(store.open).toBe(true);
    expect(store.selectedChannelId).toBe("ch-direct-recent");

    store.setSelectedChannel("ch-direct-2");
    expect(store.selectedChannelId).toBe("ch-direct-2");

    expect(store.isContextDismissed("r-code:ch-1")).toBe(false);
    store.dismissContextScope("r-code:ch-1");
    expect(store.isContextDismissed("r-code:ch-1")).toBe(true);
    expect(store.isContextDismissed("r-code:ch-2")).toBe(false);

    store.restoreContextScope();
    expect(store.isContextDismissed("r-code:ch-1")).toBe(false);

    store.toggle();
    expect(store.open).toBe(false);
    store.toggle();
    expect(store.open).toBe(true);

    store.reset();
    expect(store.open).toBe(false);
    expect(store.selectedChannelId).toBeUndefined();
    expect(store.contextAttachmentDismissedScope).toBeNull();
  });

  it("enforces strict bidirectional mutual exclusion with MemberActivityDrawer", () => {
    const assistant = useAssistantDrawerStore();
    const activity = useMemberActivityStore();

    activity.setActiveScope({ roomId: "r-code", channelId: "ch-1" });
    expect(
      activity.open({
        roomId: "r-code",
        roomName: "Conflua",
        channelId: "ch-1",
        channelName: "main",
        isDefaultChannel: true,
        member: agentMember,
      }),
    ).toBe(true);
    expect(activity.isOpen).toBe(true);
    expect(assistant.open).toBe(false);

    // Opening assistant drawer closes MemberActivityDrawer
    assistant.openDrawer("ch-direct-1");
    expect(assistant.open).toBe(true);
    expect(activity.isOpen).toBe(false);

    // Opening MemberActivityDrawer closes assistant drawer
    expect(
      activity.open({
        roomId: "r-code",
        roomName: "Conflua",
        channelId: "ch-1",
        channelName: "main",
        isDefaultChannel: true,
        member: agentMember,
      }),
    ).toBe(true);
    expect(activity.isOpen).toBe(true);
    expect(assistant.open).toBe(false);

    // Cross-scope open from GlobalAssistantDrawer preserves regular activeScope
    activity.close();
    assistant.openDrawer("ch-direct-1");
    expect(
      activity.openCrossScope({
        roomId: "r-direct",
        roomName: "Chats",
        channelId: "ch-direct-1",
        channelName: "default",
        isDefaultChannel: true,
        member: { ...agentMember, id: "m-direct" },
      }),
    ).toBe(true);
    expect(assistant.open).toBe(false);
    expect(activity.activeScope).toEqual({ roomId: "r-code", channelId: "ch-1" });
    expect(activity.target?.roomId).toBe("r-direct");
    expect(activity.activeScope?.roomId !== activity.target?.roomId).toBe(true);

    // Closing cross-scope drawer leaves regular activeScope intact so reopening regular member works
    activity.close();
    expect(activity.isOpen).toBe(false);
    expect(activity.overrideTarget).toBeNull();
    expect(activity.activeScope).toEqual({ roomId: "r-code", channelId: "ch-1" });
    expect(
      activity.open({
        roomId: "r-code",
        roomName: "Conflua",
        channelId: "ch-1",
        channelName: "main",
        isDefaultChannel: true,
        member: agentMember,
      }),
    ).toBe(true);
    expect(activity.target?.roomId).toBe("r-code");
  });

  it("enforces exact header button visibility across workspace, cold start, unresolved deep links, direct, and secondary routes", () => {
    expect(
      shouldShowAssistantButton({
        canRunWorkspaceSession: true,
        routeName: "channel",
        hasResolvedRoom: true,
        isCurrentRoomDirect: false,
      }),
    ).toBe(true);
    expect(
      shouldShowAssistantButton({
        canRunWorkspaceSession: true,
        routeName: "room-entry",
        hasResolvedRoom: true,
        isCurrentRoomDirect: false,
      }),
    ).toBe(true);
    // Cold start `/` and unresolved deep links (e.g. uncached /channel/:directId) must NOT show button
    expect(
      shouldShowAssistantButton({
        canRunWorkspaceSession: true,
        routeName: "room",
        hasResolvedRoom: false,
        isCurrentRoomDirect: false,
      }),
    ).toBe(false);
    expect(
      shouldShowAssistantButton({
        canRunWorkspaceSession: true,
        routeName: "channel",
        hasResolvedRoom: false,
        isCurrentRoomDirect: false,
      }),
    ).toBe(false);
    expect(
      shouldShowAssistantButton({
        canRunWorkspaceSession: true,
        routeName: "channel",
        hasResolvedRoom: true,
        isCurrentRoomDirect: true,
      }),
    ).toBe(false);
    for (const routeName of [
      "preferences",
      "client-settings",
      "connections",
      "remote-pair",
      "remote-picker",
    ]) {
      expect(
        shouldShowAssistantButton({
          canRunWorkspaceSession: true,
          routeName,
          hasResolvedRoom: true,
          isCurrentRoomDirect: false,
        }),
      ).toBe(false);
    }
    expect(
      shouldShowAssistantButton({
        canRunWorkspaceSession: false,
        routeName: "channel",
        hasResolvedRoom: true,
        isCurrentRoomDirect: false,
      }),
    ).toBe(false);

    // Keep-alive transition protection: unresolved workspace route must NOT close drawer
    expect(
      shouldCloseAssistantDrawer({
        canRunWorkspaceSession: true,
        routeName: "channel",
        isCurrentRoomDirect: false,
      }),
    ).toBe(false);
    expect(
      shouldCloseAssistantDrawer({
        canRunWorkspaceSession: true,
        routeName: "channel",
        isCurrentRoomDirect: true,
      }),
    ).toBe(true);
    expect(
      shouldCloseAssistantDrawer({
        canRunWorkspaceSession: true,
        routeName: "preferences",
        isCurrentRoomDirect: false,
      }),
    ).toBe(true);
  });

  it("detects open dialog/popover/menu overlays so Escape closes child overlays before the assistant drawer", () => {
    expect(hasOpenAssistantOverlay({ querySelector: () => null })).toBe(false);

    let capturedSelector = "";
    const hasOpen = hasOpenAssistantOverlay({
      querySelector: (selector: string) => {
        capturedSelector = selector;
        return {} as Element;
      },
    });
    expect(hasOpen).toBe(true);
    expect(capturedSelector).toContain('[role="dialog"][data-state="open"]');
    expect(capturedSelector).toContain('[role="menu"][data-state="open"]');
  });

  it("detects unread and streaming indicator activity for the built-in direct room", () => {
    const directChat = useDirectChatStore();
    expect(
      hasDirectAssistantActivity({
        directRoomId: "r-direct",
        unreadRoomIds: new Map(),
        activeChannelIds: ["ch-1"],
        isChannelStreaming: (id) => directChat.isStreaming(id),
        directEntries: directChat.entries,
      }),
    ).toBe(false);

    expect(
      hasDirectAssistantActivity({
        directRoomId: "r-direct",
        unreadRoomIds: new Map([["r-direct", new Set(["ch-1"])]]),
        activeChannelIds: ["ch-1"],
        isChannelStreaming: (id) => directChat.isStreaming(id),
        directEntries: directChat.entries,
      }),
    ).toBe(true);

    directChat.applyStreamEvent({
      type: "direct_stream_started",
      channelId: "ch-2",
      sessionId: "s-2",
      turnId: "t-2",
      runtime: "claude",
      model: "claude-sonnet-4-6",
      status: "streaming",
      startedAt: "2027-01-02T00:00:00.000Z",
    });
    expect(
      hasDirectAssistantActivity({
        directRoomId: "r-direct",
        unreadRoomIds: new Map(),
        activeChannelIds: ["ch-1", "ch-2"],
        isChannelStreaming: (id) => directChat.isStreaming(id),
        directEntries: directChat.entries,
      }),
    ).toBe(true);
  });

  it("registers toggle-assistant default combo (Mod+Shift+A) without conflicting with existing shortcuts", () => {
    expect(findShortcutConflict({ code: "KeyA", keyFallback: "a", mod: true, shift: true })).toBe(
      "toggle-assistant",
    );
    expect(
      findShortcutConflict(
        { code: "KeyA", keyFallback: "a", mod: true, shift: true },
        "toggle-assistant",
      ),
    ).toBeUndefined();
  });
});
