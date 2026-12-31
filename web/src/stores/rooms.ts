import { defineStore } from "pinia";
import { markRaw, ref } from "vue";

import { ApiClientError } from "@/services/api";
import { useChannelsStore } from "@/stores/channels";
import { useUiOrderStore } from "@/stores/uiOrder";
import { snapshotScope } from "@/domains/channel/channelRoutes";
import { isOptimisticMessage, lastConfirmedSeq } from "@/domains/room/optimisticMessage";
import { createRoomSelectionStorage, resolveEntryRoomId } from "@/domains/room/roomSelection";
import { roomCacheKey } from "@/services/cacheKeys";
import { removeRoomCacheStorage } from "@/services/cacheStorage";

import { clearRoom, createRoom, deleteRoom, fetchRooms, updateRoom } from "@/services/roomApi";
import type {
  ClearedRoom,
  CreateRoom,
  DeleteRoomOptions,
  Delivery,
  MessagePage,
  MessageQuery,
  Room,
  RoomActivity,
  RoomMessage,
  RoomMetadata,
  RoomSnapshot,
  UpdateRoom,
} from "@/services/roomApi";

function isSameRoom(left: Room, right: Room): boolean {
  return (
    left.id === right.id &&
    left.name === right.name &&
    left.workspacePath === right.workspacePath &&
    left.rawWorkspacePath === right.rawWorkspacePath &&
    left.description === right.description &&
    (left.createdAt ?? null) === (right.createdAt ?? null) &&
    (left.repositoryKey ?? null) === (right.repositoryKey ?? null)
  );
}

function deliveryStatusRank(status: Delivery["status"]): number {
  switch (status) {
    case "pending":
      return 0;
    case "submitting":
      return 1;
    case "queued":
      return 2;
    case "received":
    case "rejected":
    case "unknown":
      return 3;
    default:
      return 0;
  }
}

function pickNewerDelivery(existing: Delivery, incoming: Delivery): Delivery {
  if (existing.updatedAt !== incoming.updatedAt) {
    return existing.updatedAt > incoming.updatedAt ? existing : incoming;
  }
  const existingRank = deliveryStatusRank(existing.status);
  const incomingRank = deliveryStatusRank(incoming.status);
  if (existingRank !== incomingRank) {
    return existingRank > incomingRank ? existing : incoming;
  }
  return existing;
}

function mergeConfirmedMessage(existing: RoomMessage, incoming: RoomMessage): RoomMessage {
  if (!existing.deliveries.length) {
    return incoming;
  }
  if (!incoming.deliveries.length) {
    return { ...incoming, deliveries: existing.deliveries };
  }
  const merged = new Map<string, Delivery>();
  for (const delivery of existing.deliveries) {
    merged.set(delivery.id, delivery);
  }
  for (const delivery of incoming.deliveries) {
    const previous = merged.get(delivery.id);
    merged.set(delivery.id, previous ? pickNewerDelivery(previous, delivery) : delivery);
  }
  return {
    ...incoming,
    deliveries: [...merged.values()],
  };
}

function markStaticDeliveryPayloads(delivery: Delivery): Delivery {
  if (delivery.receipt && typeof delivery.receipt === "object") {
    markRaw(delivery.receipt);
  }
  if (delivery.status === "received" || delivery.status === "rejected") {
    return markRaw(delivery);
  }
  return delivery;
}

function lightweightMessage(message: RoomMessage): RoomMessage {
  if (message.capabilities?.length) {
    markRaw(message.capabilities);
  }
  if (message.groupMentions?.length) {
    markRaw(message.groupMentions);
  }
  if (message.deliveries.length) {
    for (let i = 0; i < message.deliveries.length; i += 1) {
      markStaticDeliveryPayloads(message.deliveries[i]!);
    }
  }
  return message;
}

function orderedMessages(messages: RoomMessage[]): RoomMessage[] {
  const confirmedById = new Map<string, RoomMessage>();
  const confirmedPublicationIds = new Set<string>();
  const optimisticEntries: RoomMessage[] = [];

  for (const rawMessage of messages) {
    const message = lightweightMessage(rawMessage);
    if (isOptimisticMessage(message)) {
      optimisticEntries.push(message);
      continue;
    }
    confirmedById.set(message.id, message);
    if (message.publicationId) {
      confirmedPublicationIds.add(message.publicationId);
    }
  }

  const confirmed = [...confirmedById.values()].sort((left, right) => left.seq - right.seq);
  const optimisticByKey = new Map<string, RoomMessage>();
  for (const message of optimisticEntries) {
    if (message.publicationId && confirmedPublicationIds.has(message.publicationId)) {
      continue;
    }
    const dedupKey = message.publicationId ? `pub:${message.publicationId}` : message.id;
    optimisticByKey.set(dedupKey, message);
  }
  const optimistic = [...optimisticByKey.values()].sort((left, right) => left.seq - right.seq);
  return [...confirmed, ...optimistic];
}

export const MAX_CACHED_SNAPSHOTS = 10;

export const useRoomsStore = defineStore("rooms", () => {
  const selectionStorage = createRoomSelectionStorage();
  const rooms = ref<Room[]>([]);
  const loadFailed = ref(false);
  const recentRoomId = ref<string>();
  const createOpen = ref(false);
  const snapshots = ref<Record<string, RoomSnapshot>>({});
  const snapshotAccessOrder: string[] = [];
  const metadataVersions: Record<string, number> = {};
  const activityVersions: Record<string, number> = {};
  let pending: Promise<Room[]> | undefined;
  let loadGeneration = 0;

  function touchSnapshot(scope: string): void {
    const existingIndex = snapshotAccessOrder.indexOf(scope);
    if (existingIndex !== -1) {
      snapshotAccessOrder.splice(existingIndex, 1);
    }
    snapshotAccessOrder.push(scope);
    while (snapshotAccessOrder.length > MAX_CACHED_SNAPSHOTS) {
      const oldestScope = snapshotAccessOrder.shift();
      if (!oldestScope) {
        break;
      }
      delete snapshots.value[oldestScope];
      delete metadataVersions[oldestScope];
      delete activityVersions[oldestScope];
    }
  }

  async function load(): Promise<void> {
    const version = loadGeneration;
    const uiOrder = useUiOrderStore();
    void uiOrder.ensureLoaded();
    pending ??= fetchRooms();
    try {
      const loaded = await pending;
      if (version !== loadGeneration) {
        return;
      }
      rooms.value = loaded;
      loadFailed.value = false;
    } catch (caught) {
      if (version !== loadGeneration) {
        return;
      }
      loadFailed.value = true;
      throw caught;
    } finally {
      if (version === loadGeneration) {
        pending = undefined;
      }
    }
  }

  function reset(): void {
    loadGeneration++;
    pending = undefined;
    rooms.value = [];
    loadFailed.value = false;
    recentRoomId.value = undefined;
    createOpen.value = false;
    snapshots.value = {};
    snapshotAccessOrder.length = 0;
    for (const key of Object.keys(metadataVersions)) {
      delete metadataVersions[key];
    }
    for (const key of Object.keys(activityVersions)) {
      delete activityVersions[key];
    }
  }

  async function create(request: CreateRoom): Promise<Room> {
    const version = loadGeneration;
    const room = await createRoom(request);
    if (version !== loadGeneration) {
      return room;
    }
    rooms.value.push(room);
    return room;
  }

  function evictRoom(roomId: string): void {
    for (const key of Object.keys(snapshots.value)) {
      if (key.startsWith(`${roomCacheKey(roomId)}:channel:`)) {
        delete snapshots.value[key];
      }
    }
    for (let i = snapshotAccessOrder.length - 1; i >= 0; i -= 1) {
      if (snapshotAccessOrder[i]?.startsWith(`${roomCacheKey(roomId)}:channel:`)) {
        snapshotAccessOrder.splice(i, 1);
      }
    }
    for (const key of Object.keys(metadataVersions)) {
      if (key.startsWith(`${roomCacheKey(roomId)}:channel:`)) {
        delete metadataVersions[key];
      }
    }
    for (const key of Object.keys(activityVersions)) {
      if (key.startsWith(`${roomCacheKey(roomId)}:channel:`)) {
        delete activityVersions[key];
      }
    }
    useChannelsStore().reset(roomId);
    removeRoomCacheStorage(roomId);
    rooms.value = rooms.value.filter((room) => room.id !== roomId);
    if (recentRoomId.value === roomId) {
      recentRoomId.value = undefined;
    }
    if (selectionStorage.load() === roomId) {
      selectionStorage.remove();
    }
  }

  function rememberRoom(roomId: string): void {
    recentRoomId.value = roomId;
    selectionStorage.save(roomId);
  }

  function preferredRoomId(): string | undefined {
    return recentRoomId.value ?? selectionStorage.load();
  }

  function entryRoomId(): string | undefined {
    const storedId = selectionStorage.load();
    if (storedId && !rooms.value.some((room) => room.id === storedId)) {
      selectionStorage.remove();
    }
    return resolveEntryRoomId(rooms.value, {
      preferredRoomId: recentRoomId.value ?? storedId,
      orderedRoomIds: useUiOrderStore().rooms,
    });
  }

  async function remove(roomId: string, options?: DeleteRoomOptions): Promise<void> {
    const version = loadGeneration;
    try {
      await (options !== undefined ? deleteRoom(roomId, options) : deleteRoom(roomId));
    } catch (caught) {
      if (
        version === loadGeneration &&
        caught instanceof ApiClientError &&
        caught.roomDeletionPartial?.roomId === roomId
      ) {
        evictRoom(roomId);
      }
      throw caught;
    }
    if (version !== loadGeneration) {
      return;
    }
    evictRoom(roomId);
  }

  async function update(roomId: string, request: UpdateRoom): Promise<Room> {
    const version = loadGeneration;
    const room = await updateRoom(roomId, request);
    if (version !== loadGeneration) {
      return room;
    }
    updateRoomName(room);
    for (const [scope, snapshot] of Object.entries(snapshots.value)) {
      if (scope.startsWith(`${roomCacheKey(room.id)}:channel:`)) {
        snapshot.room = room;
      }
    }
    return room;
  }

  async function clear(roomId: string, channelId: string): Promise<ClearedRoom> {
    const version = loadGeneration;
    const result = await clearRoom(roomId, channelId);
    if (version !== loadGeneration) {
      return result;
    }
    sync(
      {
        ...result.metadata,
        messages: [],
        hasMore: false,
        hasNewer: false,
        nextBeforeSeq: null,
        nextAfterSeq: null,
      },
      channelId,
    );
    return result;
  }

  function snapshotKey(roomId: string, channelId: string): string {
    return snapshotScope(roomId, channelId);
  }

  function sync(snapshot: RoomSnapshot, channelId: string): void {
    const scope = snapshotScope(snapshot.room.id, channelId);
    for (let i = 0; i < snapshot.messages.length; i += 1) {
      lightweightMessage(snapshot.messages[i]!);
    }
    snapshots.value[scope] = snapshot;
    metadataVersions[scope] = snapshot.eventId;
    activityVersions[scope] = snapshot.eventId;
    touchSnapshot(scope);
    updateRoomName(snapshot.room);
  }

  function updateRoomName(room: Room): void {
    const index = rooms.value.findIndex((candidate) => candidate.id === room.id);
    if (index === -1 || isSameRoom(rooms.value[index], room)) {
      return;
    }
    rooms.value.splice(index, 1, room);
  }

  function syncMetadata(metadata: RoomMetadata, channelId: string): void {
    const scope = snapshotScope(metadata.room.id, channelId);
    const snapshot = snapshots.value[scope];
    if (!snapshot || metadata.eventId < (metadataVersions[scope] ?? 0)) {
      return;
    }
    metadataVersions[scope] = metadata.eventId;
    snapshot.room = metadata.room;
    snapshot.groups = metadata.groups;
    snapshot.members = metadata.members;
    snapshot.sessions = metadata.sessions;
    touchSnapshot(scope);
    syncActivity(metadata.room.id, metadata, channelId);
    updateRoomName(metadata.room);
  }

  function syncActivity(roomId: string, activity: RoomActivity, channelId: string): void {
    const scope = snapshotScope(roomId, channelId);
    const snapshot = snapshots.value[scope];
    if (!snapshot || activity.eventId < (activityVersions[scope] ?? 0)) {
      return;
    }
    activityVersions[scope] = activity.eventId;
    snapshot.summary = activity.summary;
  }

  function prependPage(roomId: string, page: MessagePage, channelId: string): void {
    const scope = snapshotScope(roomId, channelId);
    const snapshot = snapshots.value[scope];
    snapshot.messages = orderedMessages([...page.messages, ...snapshot.messages]);
    snapshot.hasMore = page.hasMore;
    snapshot.nextBeforeSeq = page.nextBeforeSeq;
    touchSnapshot(scope);
  }

  function appendPage(roomId: string, page: MessagePage, channelId: string): void {
    const scope = snapshotScope(roomId, channelId);
    const snapshot = snapshots.value[scope];
    if (!snapshot) {
      return;
    }
    snapshot.messages = orderedMessages([...snapshot.messages, ...page.messages]);
    snapshot.hasNewer = page.hasNewer;
    snapshot.nextAfterSeq = page.nextAfterSeq ?? null;
    touchSnapshot(scope);
  }

  function applyMessages(
    roomId: string,
    messages: RoomMessage[],
    query: MessageQuery,
    channelId: string,
  ): void {
    const scope = snapshotScope(roomId, channelId);
    const snapshot = snapshots.value[scope];
    if (!snapshot) {
      return;
    }
    const included = new Set(
      snapshot.messages
        .filter((message) => !isOptimisticMessage(message))
        .map((message) => message.id),
    );
    const optimisticPublicationIds = new Set(
      snapshot.messages
        .filter((message) => isOptimisticMessage(message) && Boolean(message.publicationId))
        .map((message) => message.publicationId as string),
    );
    const newestSeq = lastConfirmedSeq(snapshot.messages);
    const updates = messages.filter(
      (message) =>
        included.has(message.id) ||
        (Boolean(message.publicationId) &&
          optimisticPublicationIds.has(message.publicationId as string)) ||
        (!snapshot.hasNewer &&
          message.seq > newestSeq &&
          (!query.memberId ||
            message.senderId === query.memberId ||
            message.recipientIds.includes(query.memberId)) &&
          (!query.keyword || message.content.includes(query.keyword))),
    );
    snapshot.messages = orderedMessages([...snapshot.messages, ...updates]);
    touchSnapshot(scope);
  }

  function insertOptimisticMessage(roomId: string, channelId: string, message: RoomMessage): void {
    const scope = snapshotScope(roomId, channelId);
    const snapshot = snapshots.value[scope];
    if (!snapshot) {
      return;
    }
    snapshot.messages = orderedMessages([...snapshot.messages, message]);
    touchSnapshot(scope);
  }

  function confirmOptimisticMessage(
    roomId: string,
    channelId: string,
    optimisticId: string | undefined,
    confirmed: RoomMessage,
  ): RoomMessage {
    const scope = snapshotScope(roomId, channelId);
    const snapshot = snapshots.value[scope];
    if (!snapshot) {
      return confirmed;
    }
    const remaining = snapshot.messages.filter(
      (message) =>
        message.id !== optimisticId &&
        !(
          isOptimisticMessage(message) &&
          Boolean(confirmed.publicationId) &&
          message.publicationId === confirmed.publicationId
        ),
    );
    const existingConfirmed = remaining.find(
      (message) => !isOptimisticMessage(message) && message.id === confirmed.id,
    );
    const merged = existingConfirmed
      ? mergeConfirmedMessage(existingConfirmed, confirmed)
      : confirmed;
    if (snapshot.hasNewer && !existingConfirmed) {
      if (remaining.length !== snapshot.messages.length) {
        snapshot.messages = remaining;
      }
      return merged;
    }
    snapshot.messages = orderedMessages([...remaining, merged]);
    touchSnapshot(scope);
    if (!existingConfirmed) {
      snapshot.summary = {
        ...snapshot.summary,
        totalMessages: snapshot.summary.totalMessages + 1,
      };
    }
    return merged;
  }

  function removeOptimisticMessage(
    roomId: string,
    channelId: string,
    optimisticId: string | undefined,
  ): void {
    if (!optimisticId) {
      return;
    }
    const scope = snapshotScope(roomId, channelId);
    const snapshot = snapshots.value[scope];
    if (!snapshot) {
      return;
    }
    const remaining = snapshot.messages.filter((message) => message.id !== optimisticId);
    if (remaining.length !== snapshot.messages.length) {
      snapshot.messages = remaining;
    }
  }

  function removeMessages(roomId: string, messageIds: readonly string[], channelId: string): void {
    if (!messageIds.length) {
      return;
    }
    const scope = snapshotScope(roomId, channelId);
    const snapshot = snapshots.value[scope];
    if (!snapshot) {
      return;
    }
    const removed = new Set(messageIds);
    const remaining = snapshot.messages.filter((message) => !removed.has(message.id));
    if (remaining.length !== snapshot.messages.length) {
      const removedConfirmedCount = snapshot.messages.reduce(
        (count, message) =>
          count + (removed.has(message.id) && !isOptimisticMessage(message) ? 1 : 0),
        0,
      );
      snapshot.messages = remaining;
      if (removedConfirmedCount > 0) {
        snapshot.summary = {
          ...snapshot.summary,
          totalMessages: Math.max(0, snapshot.summary.totalMessages - removedConfirmedCount),
        };
      }
    }
  }

  function metadataVersion(roomId: string, channelId: string): number {
    return metadataVersions[snapshotScope(roomId, channelId)] ?? 0;
  }

  function activityVersion(roomId: string, channelId: string): number {
    return activityVersions[snapshotScope(roomId, channelId)] ?? 0;
  }

  return {
    rooms,
    loadFailed,
    recentRoomId,
    rememberRoom,
    preferredRoomId,
    entryRoomId,
    createOpen,
    snapshots,
    snapshotKey,
    metadataVersion,
    activityVersion,
    load,
    create,
    evictRoom,
    update,
    remove,
    clear,
    sync,
    syncMetadata,
    syncActivity,
    prependPage,
    appendPage,
    applyMessages,
    insertOptimisticMessage,
    confirmOptimisticMessage,
    removeOptimisticMessage,
    removeMessages,
    reset,
  };
});
