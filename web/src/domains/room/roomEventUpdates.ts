import { fetchRoomActivity, fetchRoomMessageUpdates, fetchRoomMetadata } from "@/services/roomApi";
import type {
  MessageQuery,
  RoomActivity,
  RoomEvent,
  RoomMessage,
  RoomMetadata,
} from "@/services/roomApi";

export function queueChangedSince(events: RoomEvent[], after: number): boolean {
  return events.some(
    (event) =>
      event.eventId > after &&
      (event.kind === "delivery" || event.kind === "clear" || event.kind === "message_deleted"),
  );
}

export function tasksChanged(events: RoomEvent[]): boolean {
  return events.some((event) => event.kind === "task");
}

export type RoomEventUpdateOptions = {
  metadataEventId?: number;
  activityEventId?: number;
  fetchMetadata?: typeof fetchRoomMetadata;
};

export async function loadRoomEventUpdates(
  roomId: string,
  channelId: string,
  events: RoomEvent[],
  query: MessageQuery,
  retainedIds: Set<string>,
  signal?: AbortSignal,
  options?: RoomEventUpdateOptions,
): Promise<{
  state: RoomActivity | RoomMetadata | undefined;
  messages: RoomMessage[];
  deletedMessageIds: string[];
}> {
  const deletedMessageIds = [
    ...new Set(
      events.flatMap((event) => {
        if (event.kind !== "message_deleted") {
          return [];
        }
        const targetId = event.messageId ?? event.entityId;
        return targetId ? [targetId] : [];
      }),
    ),
  ];
  const deletedSet = new Set(deletedMessageIds);
  const messageIds = [
    ...new Set(
      events.flatMap((event) =>
        event.messageId && !deletedSet.has(event.messageId) ? [event.messageId] : [],
      ),
    ),
  ];
  const metadataEventId = options?.metadataEventId ?? 0;
  const activityEventId = options?.activityEventId ?? 0;
  const fetchMetadata = options?.fetchMetadata ?? fetchRoomMetadata;
  const resourcesChanged = events.some(
    (event) =>
      ["room", "member", "session"].includes(event.kind) && event.eventId > metadataEventId,
  );
  const activityChanged = events.some(
    (event) => event.kind !== "task" && event.eventId > activityEventId,
  );
  const [state, messages] = await Promise.all([
    resourcesChanged
      ? fetchMetadata(roomId, signal, channelId)
      : activityChanged
        ? fetchRoomActivity(roomId, signal, channelId)
        : Promise.resolve(undefined),
    messageIds.length
      ? fetchRoomMessageUpdates(
          roomId,
          {
            messageIds,
            retainedIds: messageIds.filter((id) => retainedIds.has(id)),
            memberId: query.memberId,
            keyword: query.keyword,
          },
          signal,
          channelId,
        )
      : Promise.resolve([]),
  ]);
  return { state, messages, deletedMessageIds };
}
