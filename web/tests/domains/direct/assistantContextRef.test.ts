import { describe, expect, it } from "vitest";

import {
  assistantContextScopeKey,
  nextAssistantChatName,
  resolveAssistantContextRef,
} from "@/domains/direct/assistantContextRef";
import type { Channel } from "@/services/channelApi";
import type { Room } from "@/services/roomApi";

const directRoom: Room = {
  id: "r-direct",
  name: "Chats",
  description: "",
  workspacePath: "/home/alice/.conflua/chats",
  rawWorkspacePath: "/home/alice/.conflua/chats",
  roomKind: "direct",
  createdAt: null,
};

const codeRoom: Room = {
  id: "r-code",
  name: "Conflua",
  description: "",
  workspacePath: "/work/conflua",
  rawWorkspacePath: "/work/conflua",
  roomKind: "project",
  createdAt: null,
};

const codeChannel: Channel = {
  id: "ch-main",
  roomId: "r-code",
  name: "0101",
  description: "",
  workingPath: "/work/conflua",
  isDefault: false,
  status: "active",
  workspaceKind: "existing",
  createdAt: null,
};

describe("assistantContextRef helpers", () => {
  it("resolves contextRef for active regular /channel/:channelId and /room/:roomId routes", () => {
    const channelResult = resolveAssistantContextRef({
      routeName: "channel",
      roomIdParam: undefined,
      channelIdParam: "ch-main",
      rooms: [directRoom, codeRoom],
      findChannel: (roomId, channelId) =>
        roomId === "r-code" && channelId === "ch-main" ? codeChannel : undefined,
      resolveEntryChannelId: () => undefined,
    });
    expect(channelResult).toEqual({
      roomId: "r-code",
      roomName: "Conflua",
      channelId: "ch-main",
      channelName: "0101",
    });
    expect(assistantContextScopeKey(channelResult)).toBe("r-code:ch-main");

    const entryResult = resolveAssistantContextRef({
      routeName: "room-entry",
      roomIdParam: "r-code",
      channelIdParam: undefined,
      rooms: [directRoom, codeRoom],
      findChannel: (roomId, channelId) =>
        roomId === "r-code" && channelId === "ch-main" ? codeChannel : undefined,
      resolveEntryChannelId: (roomId) => (roomId === "r-code" ? "ch-main" : undefined),
    });
    expect(entryResult).toEqual(channelResult);
  });

  it("returns null during route transitions, on mismatched channel/room, direct room, or secondary routes", () => {
    // Missing channel during transition
    expect(
      resolveAssistantContextRef({
        routeName: "channel",
        roomIdParam: undefined,
        channelIdParam: "ch-loading",
        rooms: [codeRoom],
        findChannel: () => undefined,
        resolveEntryChannelId: () => undefined,
      }),
    ).toBeNull();

    // Mismatched channel.roomId
    expect(
      resolveAssistantContextRef({
        routeName: "channel",
        roomIdParam: undefined,
        channelIdParam: "ch-main",
        rooms: [codeRoom],
        findChannel: () => ({ ...codeChannel, roomId: "r-other" }),
        resolveEntryChannelId: () => undefined,
      }),
    ).toBeNull();

    // Built-in direct room
    expect(
      resolveAssistantContextRef({
        routeName: "channel",
        roomIdParam: undefined,
        channelIdParam: "ch-d1",
        rooms: [directRoom],
        findChannel: () => ({ ...codeChannel, id: "ch-d1", roomId: "r-direct" }),
        resolveEntryChannelId: () => undefined,
      }),
    ).toBeNull();

    // Secondary routes
    for (const routeName of ["preferences", "client-settings", "connections", "remote-pair"]) {
      expect(
        resolveAssistantContextRef({
          routeName,
          roomIdParam: "r-code",
          channelIdParam: "ch-main",
          rooms: [codeRoom],
          findChannel: () => codeChannel,
          resolveEntryChannelId: () => "ch-main",
        }),
      ).toBeNull();
    }
  });

  it("generates unique incremental names for new assistant chats", () => {
    expect(nextAssistantChatName([], "新对话")).toBe("新对话 1");
    expect(nextAssistantChatName([{ name: "新对话 1" }, { name: "新对话 3" }], "新对话")).toBe(
      "新对话 2",
    );
  });
});
