import { isWorkspaceRouteName } from "@/domains/remote/workspaceReturn";
import type { UnreadSummary } from "@/services/messageAlerts";

export type GlobalNetworkBannerKind = "offline" | "reconnected" | null;

export function firstRouteParam(value: string | string[] | undefined): string | undefined {
  return typeof value === "string" ? value : Array.isArray(value) ? value[0] : undefined;
}

export function resolveRouteRoomId(input: {
  routeName: string | symbol | null | undefined;
  roomIdParam?: string | string[];
  channelIdParam?: string | string[];
  rooms: readonly { id: string }[];
  hasChannel: (roomId: string, channelId: string) => boolean;
}): string | undefined {
  const routeRoomId = firstRouteParam(input.roomIdParam);
  if (routeRoomId) {
    return routeRoomId;
  }
  if (input.routeName === "channel") {
    const routeChannelId = firstRouteParam(input.channelIdParam);
    if (routeChannelId) {
      return input.rooms.find((room) => input.hasChannel(room.id, routeChannelId))?.id;
    }
  }
  return undefined;
}

export function resolveActiveTitleRoomName<
  TRoom extends { id: string; name: string } = { id: string; name: string },
>(input: {
  canRunWorkspaceSession: boolean;
  routeName: string | symbol | null | undefined;
  roomIdParam?: string | string[];
  channelIdParam?: string | string[];
  rooms: readonly TRoom[];
  hasChannel: (roomId: string, channelId: string) => boolean;
  preferredRoomId: string | undefined;
  formatRoomName?: (room: TRoom) => string;
}): string | undefined {
  if (!input.canRunWorkspaceSession || !isWorkspaceRouteName(input.routeName)) {
    return undefined;
  }
  const format = input.formatRoomName ?? ((room: TRoom) => room.name);
  const routeRoomId = firstRouteParam(input.roomIdParam);
  if (routeRoomId) {
    const matched = input.rooms.find((room) => room.id === routeRoomId);
    return matched ? format(matched) : undefined;
  }
  const routeChannelId = firstRouteParam(input.channelIdParam);
  if (routeChannelId) {
    const matched = input.rooms.find((room) => input.hasChannel(room.id, routeChannelId));
    if (matched) {
      return format(matched);
    }
  }
  if (!input.preferredRoomId) {
    return undefined;
  }
  const preferred = input.rooms.find((room) => room.id === input.preferredRoomId);
  return preferred ? format(preferred) : undefined;
}

export function computeUnreadSummary(
  unread: ReadonlyMap<string, ReadonlySet<string>>,
): UnreadSummary {
  let unreadChannelCount = 0;
  for (const channels of unread.values()) {
    unreadChannelCount += channels.size;
  }
  return {
    hasUnread: unreadChannelCount > 0,
    unreadRoomCount: unread.size,
    unreadChannelCount,
  };
}

export function resolveGlobalNetworkBannerKind(input: {
  isOnline: boolean;
  reconnectedRecently: boolean;
}): GlobalNetworkBannerKind {
  if (!input.isOnline) {
    return "offline";
  }
  if (input.reconnectedRecently) {
    return "reconnected";
  }
  return null;
}

export function shouldShowGlobalNetworkBanner(input: {
  showRoomNavigation: boolean;
  isSecondaryHeader: boolean;
  bannerKind: GlobalNetworkBannerKind;
}): boolean {
  return (!input.showRoomNavigation || input.isSecondaryHeader) && input.bannerKind !== null;
}

export function shouldWakeActivityOnRouteChange(input: {
  routeName: string | symbol | null | undefined;
  prevRoomId: string | undefined;
  nextRoomId: string | undefined;
  canRunWorkspaceSession: boolean;
}): boolean {
  if (input.routeName === "room" || input.routeName === "room-entry") {
    return false;
  }
  if (input.routeName === "channel" && input.nextRoomId && input.nextRoomId === input.prevRoomId) {
    return false;
  }
  return input.canRunWorkspaceSession;
}

export async function executeSoftRefresh(deps: {
  switching: boolean;
  checkAssetsChanged: () => Promise<boolean>;
  resetStores: () => void;
  bumpNonce: () => void;
  waitNextTick: () => Promise<void>;
  notifyReady: () => void;
}): Promise<"soft" | "reload"> {
  if (deps.switching) {
    return "reload";
  }
  const assetsChanged = await deps.checkAssetsChanged();
  if (assetsChanged) {
    return "reload";
  }
  deps.resetStores();
  deps.bumpNonce();
  await deps.waitNextTick();
  deps.notifyReady();
  return "soft";
}
