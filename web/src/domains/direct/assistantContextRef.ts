import { isWorkspaceRouteName } from "@/domains/remote/workspaceReturn";
import { isDirectRoom } from "@/domains/room/projectDisplay";
import { firstRouteParam } from "@/services/appShellLogic";
import type { Channel } from "@/services/channelApi";
import type { DirectContextRef } from "@/services/directChatApi";
import type { Room } from "@/services/roomApi";

export type ResolveAssistantContextInput = {
  routeName: string | symbol | null | undefined;
  roomIdParam: string | string[] | undefined;
  channelIdParam: string | string[] | undefined;
  rooms: readonly Room[];
  findChannel: (roomId: string, channelId: string) => Channel | undefined;
  resolveEntryChannelId: (roomId: string) => string | undefined;
};

/**
 * Resolves a read-only `contextRef` pointing to the currently active regular project & channel.
 * Returns `null` during route transitions, when the room/channel is missing or mismatched, or
 * when viewing the built-in direct room or any secondary page.
 */
export function resolveAssistantContextRef(
  input: ResolveAssistantContextInput,
): DirectContextRef | null {
  if (!isWorkspaceRouteName(input.routeName)) {
    return null;
  }
  const routeRoomId = firstRouteParam(input.roomIdParam);
  const routeChannelId = firstRouteParam(input.channelIdParam);

  let room: Room | undefined;
  let channel: Channel | undefined;

  if (input.routeName === "channel") {
    if (!routeChannelId) {
      return null;
    }
    for (const candidate of input.rooms) {
      const matched = input.findChannel(candidate.id, routeChannelId);
      if (matched) {
        room = candidate;
        channel = matched;
        break;
      }
    }
    if (!room || !channel || channel.roomId !== room.id) {
      return null;
    }
  } else if (input.routeName === "room-entry") {
    if (!routeRoomId) {
      return null;
    }
    room = input.rooms.find((candidate) => candidate.id === routeRoomId);
    if (!room) {
      return null;
    }
    const channelId = input.resolveEntryChannelId(room.id);
    if (!channelId) {
      return null;
    }
    channel = input.findChannel(room.id, channelId);
    if (!channel || channel.roomId !== room.id) {
      return null;
    }
  } else {
    return null;
  }

  if (isDirectRoom(room)) {
    return null;
  }

  return {
    roomId: room.id,
    roomName: room.name,
    channelId: channel.id,
    channelName: channel.name,
  };
}

export function assistantContextScopeKey(ref: DirectContextRef | null | undefined): string | null {
  return ref ? `${ref.roomId}:${ref.channelId}` : null;
}

export function nextAssistantChatName(
  existingChannels: readonly Pick<Channel, "name">[],
  baseLabel: string,
): string {
  const taken = new Set(existingChannels.map((channel) => channel.name.trim().toLowerCase()));
  let index = 1;
  while (index < 1000) {
    const candidate = `${baseLabel} ${index}`;
    if (!taken.has(candidate.toLowerCase())) {
      return candidate;
    }
    index += 1;
  }
  return `${baseLabel} ${Date.now()}`;
}
