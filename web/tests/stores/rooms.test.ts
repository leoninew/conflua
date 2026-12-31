import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { isReactive } from "vue";

import { ApiClientError } from "@/services/api";
import { clearRoom, deleteRoom, fetchRooms, updateRoom } from "@/services/roomApi";
import { fetchUiOrder, updateUiOrder } from "@/services/uiOrderApi";
import { appCacheKey, channelCacheKey, roomCacheKey } from "@/services/cacheKeys";
import {
  enableRemoteMode,
  resetRemoteContextForTest,
  selectInstance,
} from "@/services/remoteContext";
import { useChannelsStore } from "@/stores/channels";
import { MAX_CACHED_SNAPSHOTS, useRoomsStore } from "@/stores/rooms";
import { useUiOrderStore } from "@/stores/uiOrder";

import { roomFixture } from "../fixtures/room";

vi.mock("@/services/roomApi", () => ({
  clearRoom: vi.fn(),
  createRoom: vi.fn(),
  deleteRoom: vi.fn(),
  fetchRooms: vi.fn(),
  updateRoom: vi.fn(),
}));
vi.mock("@/services/uiOrderApi", () => ({
  fetchUiOrder: vi.fn(),
  updateUiOrder: vi.fn(),
}));

function storageFixture(): Storage {
  const values = new Map<string, string>();
  return {
    get length() {
      return values.size;
    },
    key: (index) => [...values.keys()][index] ?? null,
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => void values.set(key, value),
    removeItem: (key) => void values.delete(key),
    clear: () => values.clear(),
  };
}

describe("room state", () => {
  let local: Storage;
  let session: Storage;

  beforeEach(() => {
    vi.resetAllMocks();
    vi.mocked(fetchUiOrder).mockResolvedValue({
      version: 1,
      rooms: [],
      channels: {},
      memberTrees: {},
    });
    vi.mocked(updateUiOrder).mockResolvedValue({
      version: 1,
      rooms: [],
      channels: {},
      memberTrees: {},
    });
    resetRemoteContextForTest();
    local = storageFixture();
    session = storageFixture();
    vi.stubGlobal("window", { localStorage: local, sessionStorage: session });
    setActivePinia(createPinia());
  });

  afterEach(() => {
    resetRemoteContextForTest();
    vi.unstubAllGlobals();
  });

  it("merges activity and resources with independent versions in the selected channel", () => {
    const store = useRoomsStore();
    const initial = roomFixture();
    store.sync(initial, "channel-default");
    store.sync(roomFixture(), "other");
    const summary = { ...initial.summary, totalMessages: 100 };
    store.syncActivity(initial.room.id, { summary, eventId: 30 }, "channel-default");
    store.syncMetadata({ ...initial, members: [], eventId: 20 }, "channel-default");
    const snapshot = store.snapshots[store.snapshotKey(initial.room.id, "channel-default")];
    expect(snapshot.members).toEqual([]);
    expect(snapshot.summary.totalMessages).toBe(100);
    expect(snapshot.eventId).toBe(10);
    expect(store.metadataVersion(initial.room.id, "channel-default")).toBe(20);
    expect(store.activityVersion(initial.room.id, "channel-default")).toBe(30);
    store.syncActivity(initial.room.id, initial, "channel-default");
    expect(snapshot.summary.totalMessages).toBe(100);
    expect(store.snapshots[store.snapshotKey(initial.room.id, "other")].summary).toEqual(
      roomFixture().summary,
    );
  });

  it("refreshes the project list after it has already been loaded", async () => {
    const first = roomFixture().room;
    const second = { ...first, id: "other" };
    vi.mocked(fetchRooms).mockResolvedValueOnce([first]).mockResolvedValueOnce([first, second]);
    const store = useRoomsStore();
    expect(store.loadFailed).toBe(false);

    await store.load();
    await store.load();

    expect(fetchRooms).toHaveBeenCalledTimes(2);
    expect(store.loadFailed).toBe(false);
    expect(store.rooms).toEqual([first, second]);
  });

  it("removes a deleted room and its snapshot while retaining other rooms", async () => {
    const store = useRoomsStore();
    const snapshot = roomFixture();
    const otherRoom = { ...snapshot.room, id: "other" };
    store.rooms = [snapshot.room, otherRoom];
    store.sync(snapshot, "channel-default");
    store.sync({ ...snapshot, room: otherRoom }, "channel-default");
    vi.mocked(deleteRoom).mockResolvedValue();

    await store.remove(snapshot.room.id);

    expect(deleteRoom).toHaveBeenCalledWith(snapshot.room.id);
    expect(store.rooms).toEqual([otherRoom]);
    expect(store.snapshots[store.snapshotKey(snapshot.room.id, "channel-default")]).toBeUndefined();
    expect(store.snapshots[store.snapshotKey(otherRoom.id, "channel-default")].room).toEqual(
      otherRoom,
    );
  });

  it("cleans every channel's stored data and room navigation when a room is deleted", async () => {
    const store = useRoomsStore();
    const channels = useChannelsStore();
    const room = roomFixture().room;
    const otherId = `${room.id}:other`;
    store.rooms = [room, { ...room, id: otherId }];
    for (const roomId of [room.id, otherId]) {
      local.setItem(roomCacheKey(roomId, "channels-order"), '["unopened"]');
      local.setItem(roomCacheKey(roomId, "selected-channel"), JSON.stringify("unopened"));
      channels.loadedRooms[roomCacheKey(roomId, "channels")] = true;
      channels.byRoom[roomCacheKey(roomId, "channels")] = [];
      local.setItem(channelCacheKey(roomId, "unopened", "members-order"), '["member"]');
      local.setItem(
        channelCacheKey(roomId, "unopened", "task-dag-positions"),
        '{"t1":{"x":10,"y":20}}',
      );
      session.setItem(channelCacheKey(roomId, "unopened", "draft"), "draft");
      session.setItem(channelCacheKey(roomId, "unopened", "publication"), "pending");
      session.setItem(channelCacheKey(roomId, "unopened", "channel-creation"), "creating");
    }
    local.setItem(appCacheKey("panels"), "preference");
    local.setItem(appCacheKey("rooms-order"), "order");
    vi.mocked(deleteRoom).mockResolvedValue();

    await store.remove(room.id);

    expect(local.length).toBe(6);
    expect(session.length).toBe(3);
    expect(local.getItem(roomCacheKey(room.id, "selected-channel"))).toBeNull();
    expect(local.getItem(channelCacheKey(room.id, "unopened", "task-dag-positions"))).toBeNull();
    expect(session.getItem(channelCacheKey(room.id, "unopened", "draft"))).toBeNull();
    expect(local.getItem(channelCacheKey(otherId, "unopened", "members-order"))).toBe('["member"]');
    expect(local.getItem(channelCacheKey(otherId, "unopened", "task-dag-positions"))).toBe(
      '{"t1":{"x":10,"y":20}}',
    );
    expect(session.getItem(channelCacheKey(otherId, "unopened", "publication"))).toBe("pending");
    expect(session.getItem(channelCacheKey(otherId, "unopened", "channel-creation"))).toBe(
      "creating",
    );
    expect(local.getItem(appCacheKey("panels"))).toBe("preference");
    expect(local.getItem(appCacheKey("rooms-order"))).toBe("order");
    expect(channels.loadedRooms[roomCacheKey(room.id, "channels")]).toBeUndefined();
    expect(channels.byRoom[roomCacheKey(room.id, "channels")]).toBeUndefined();
    expect(channels.loadedRooms[roomCacheKey(otherId, "channels")]).toBe(true);
    expect(channels.preferredChannel(otherId)).toBe("unopened");
  });

  it("retains a room and its snapshot when deletion fails", async () => {
    const store = useRoomsStore();
    const snapshot = roomFixture();
    store.rooms = [snapshot.room];
    store.sync(snapshot, "channel-default");
    const draftKey = channelCacheKey(snapshot.room.id, "unopened", "draft");
    session.setItem(draftKey, "keep");
    vi.mocked(deleteRoom).mockRejectedValue(new Error("unavailable"));

    await expect(store.remove(snapshot.room.id)).rejects.toThrow("unavailable");
    expect(session.getItem(draftKey)).toBe("keep");
    expect(store.rooms).toEqual([snapshot.room]);
    expect(store.snapshots[store.snapshotKey(snapshot.room.id, "channel-default")]).toEqual(
      snapshot,
    );
  });

  it("forwards closeSession option and evicts room on roomDeletionPartial", async () => {
    const store = useRoomsStore();
    const channels = useChannelsStore();
    const snapshot = roomFixture();
    const otherRoom = { ...snapshot.room, id: "other" };
    store.rooms = [snapshot.room, otherRoom];
    store.recentRoomId = snapshot.room.id;
    store.sync(snapshot, "channel-default");
    store.sync({ ...snapshot, room: otherRoom }, "channel-default");
    channels.loadedRooms[roomCacheKey(snapshot.room.id, "channels")] = true;
    const draftKey = channelCacheKey(snapshot.room.id, "unopened", "draft");
    session.setItem(draftKey, "clear-me");

    const partialError = new ApiClientError("Partial room delete", "http_error", {
      code: "room_delete_partial",
      outcome: "partial",
      status: 409,
      roomDeletionPartial: {
        roomId: snapshot.room.id,
        sessionCloseFailures: [
          {
            sessionId: "sess-1",
            code: "session_close_rejected",
            status: "rejected",
            bindings: [],
          },
        ],
      },
    });
    vi.mocked(deleteRoom).mockRejectedValueOnce(partialError);

    await expect(store.remove(snapshot.room.id, { closeSession: false })).rejects.toBe(
      partialError,
    );
    expect(deleteRoom).toHaveBeenCalledWith(snapshot.room.id, { closeSession: false });
    expect(store.rooms).toEqual([otherRoom]);
    expect(store.recentRoomId).toBeUndefined();
    expect(store.snapshots[store.snapshotKey(snapshot.room.id, "channel-default")]).toBeUndefined();
    expect(channels.loadedRooms[roomCacheKey(snapshot.room.id, "channels")]).toBeUndefined();
    expect(session.getItem(draftKey)).toBeNull();
  });

  it("clears messages and pagination while applying member changes only to that room", async () => {
    const store = useRoomsStore();
    const snapshot = roomFixture();
    const other = { ...roomFixture(), room: { ...snapshot.room, id: "other" } };
    store.rooms = [snapshot.room, other.room];
    store.sync(
      { ...snapshot, hasMore: true, hasNewer: true, nextBeforeSeq: 10 },
      "channel-default",
    );
    store.sync(other, "channel-default");
    const metadata = {
      ...snapshot,
      members: snapshot.members.map((member, index) =>
        index === 0 ? { ...member, deletedAt: "2026-11-12T10:00:00Z" } : member,
      ),
      summary: {
        totalMessages: 0,
        queuedCount: 0,
        receivedCount: 0,
        pendingCount: 0,
        submittingCount: 0,
        rejectedCount: 0,
        unknownCount: 0,
      },
      eventId: 20,
    };
    vi.mocked(clearRoom).mockResolvedValue({ removedMessages: 2, removedMembers: 1, metadata });

    await store.clear(snapshot.room.id, "channel-default");

    expect(store.rooms).toEqual([snapshot.room, other.room]);
    expect(store.snapshots[store.snapshotKey(snapshot.room.id, "channel-default")]).toEqual({
      ...metadata,
      messages: [],
      hasMore: false,
      hasNewer: false,
      nextBeforeSeq: null,
      nextAfterSeq: null,
    });
    expect(store.snapshots[store.snapshotKey(other.room.id, "channel-default")]).toEqual(other);
    store.syncMetadata({ ...snapshot, eventId: 15 }, "channel-default");
    expect(
      store.snapshots[store.snapshotKey(snapshot.room.id, "channel-default")].members[0].deletedAt,
    ).toBeTruthy();
  });

  it("retains messages and members when clearing fails", async () => {
    const store = useRoomsStore();
    const snapshot = roomFixture();
    store.sync(snapshot, "channel-default");
    vi.mocked(clearRoom).mockRejectedValue(new Error("unavailable"));

    await expect(store.clear(snapshot.room.id, "channel-default")).rejects.toThrow("unavailable");
    expect(store.snapshots[store.snapshotKey(snapshot.room.id, "channel-default")]).toEqual(
      snapshot,
    );
  });

  it("updates the visible room name without changing its path", async () => {
    const store = useRoomsStore();
    const snapshot = roomFixture();
    store.rooms = [snapshot.room];
    store.sync(snapshot, "channel-default");
    vi.mocked(updateRoom).mockResolvedValue({ ...snapshot.room, name: "Renamed" });

    await store.update(snapshot.room.id, { name: "Renamed" });

    expect(updateRoom).toHaveBeenCalledWith(snapshot.room.id, { name: "Renamed" });
    expect(store.rooms[0]).toEqual({
      ...snapshot.room,
      name: "Renamed",
    });
    expect(store.rooms[0].workspacePath).toBe(snapshot.room.workspacePath);
  });

  it("preserves the input path and refreshes cached room paths across channels", async () => {
    const store = useRoomsStore();
    const snapshot = roomFixture();
    store.rooms = [snapshot.room];
    store.sync(snapshot, "channel-default");
    store.sync(roomFixture(), "other");
    const request = { name: "Moved", workspacePath: " D:\\Other\\Project\\ " };
    const updated = {
      ...snapshot.room,
      name: request.name,
      rawWorkspacePath: request.workspacePath,
      workspacePath: "D:/Other/Project",
    };
    vi.mocked(updateRoom).mockResolvedValue(updated);

    await store.update(snapshot.room.id, request);

    expect(updateRoom).toHaveBeenCalledWith(snapshot.room.id, request);
    expect(store.rooms[0]).toEqual(updated);
    expect(store.snapshots[store.snapshotKey(snapshot.room.id, "channel-default")].room).toEqual(
      updated,
    );
    expect(store.snapshots[store.snapshotKey(snapshot.room.id, "other")].room).toEqual(updated);
  });

  it("prepends earlier pages once while retaining live delivery updates and global totals", () => {
    const store = useRoomsStore();
    const initial = roomFixture();
    const earlier = { ...initial.messages[0], id: "older", seq: 0 };
    const previous = structuredClone(initial.messages[0]);
    store.sync(initial, "channel-default");
    const liveMessage = { ...initial.messages[0], content: "已更新投递状态" };
    store.applyMessages(initial.room.id, [liveMessage], {}, "channel-default");
    store.prependPage(
      initial.room.id,
      {
        messages: [earlier, previous],
        hasMore: true,
        nextBeforeSeq: 0,
        hasNewer: true,
      },
      "channel-default",
    );

    const snapshot = store.snapshots[store.snapshotKey(initial.room.id, "channel-default")];
    expect(snapshot.messages.map((message) => message.id)).toEqual([
      "older",
      "msg-0001",
      "msg-0002",
    ]);
    expect(snapshot.messages[1].content).toBe("已更新投递状态");
    expect(snapshot.hasMore).toBe(true);
    expect(snapshot.hasNewer).toBe(false);
    expect(snapshot.summary.totalMessages).toBe(2);
  });

  it("applies delivery updates and appends new messages matching member", () => {
    const store = useRoomsStore();
    const initial = roomFixture();
    store.sync(initial, "channel-default");
    const newest = { ...initial.messages[1], id: "msg-0003", seq: 3 };
    const unrelated = { ...newest, id: "msg-0004", seq: 4, senderId: "frontend-worker" };
    store.applyMessages(
      initial.room.id,
      [newest, unrelated],
      {
        memberId: "backend-worker",
      },
      "channel-default",
    );
    expect(
      store.snapshots[store.snapshotKey(initial.room.id, "channel-default")].messages.map(
        (message) => message.seq,
      ),
    ).toEqual([1, 2, 3]);

    store.snapshots[store.snapshotKey(initial.room.id, "channel-default")].hasNewer = true;
    store.applyMessages(
      initial.room.id,
      [
        { ...newest, content: "更新已加载消息" },
        { ...newest, id: "msg-0005", seq: 5 },
      ],
      {},
      "channel-default",
    );
    expect(
      store.snapshots[store.snapshotKey(initial.room.id, "channel-default")].messages.at(-1)
        ?.content,
    ).toBe("更新已加载消息");
    expect(
      store.snapshots[store.snapshotKey(initial.room.id, "channel-default")].messages.map(
        (message) => message.seq,
      ),
    ).toEqual([1, 2, 3]);
  });

  it("only appends messages containing the literal search keyword", () => {
    const store = useRoomsStore();
    const initial = roomFixture();
    store.sync({ ...initial, messages: [] }, "channel-default");
    const matching = { ...initial.messages[0], content: "接口%_ 已确认" };
    const unrelated = { ...initial.messages[1], content: "接口变更" };

    store.applyMessages(
      initial.room.id,
      [matching, unrelated],
      { keyword: "接口%_" },
      "channel-default",
    );

    expect(store.snapshots[store.snapshotKey(initial.room.id, "channel-default")].messages).toEqual(
      [matching],
    );
  });

  it.each([
    { query: {}, expected: [3, 4, 5, 6, 7] },
    { query: { memberId: "backend-worker" }, expected: [3, 4, 5, 6] },
    { query: { memberId: "user" }, expected: [5, 7] },
  ])("matches member filters: $query", ({ query, expected }) => {
    const store = useRoomsStore();
    const initial = roomFixture();
    const sent = { ...initial.messages[1], id: "sent", seq: 3 };
    const received = {
      ...sent,
      id: "received",
      seq: 4,
      senderId: "frontend-worker",
      mentionedMemberIds: [],
      recipientIds: ["backend-worker", "test-worker"],
    };
    const anotherDirect = {
      ...sent,
      id: "another-direct",
      seq: 5,
      mentionedMemberIds: ["user"],
      recipientIds: ["user"],
    };
    const direct = { ...received, id: "direct", seq: 6 };
    const userOnly = {
      ...anotherDirect,
      id: "user-only",
      seq: 7,
      senderId: "frontend-worker",
      deliveries: [],
    };
    store.sync({ ...initial, messages: [] }, "channel-default");
    store.applyMessages(
      initial.room.id,
      [sent, received, anotherDirect, direct, userOnly],
      query,
      "channel-default",
    );

    expect(
      store.snapshots[store.snapshotKey(initial.room.id, "channel-default")].messages.map(
        (message) => message.seq,
      ),
    ).toEqual(expected);
  });

  it("remembers selected room per device, recovers after reset, and clears selected-room on eviction", async () => {
    const store = useRoomsStore();
    const first = { ...roomFixture().room, id: "room-1" };
    const second = { ...first, id: "room-2" };
    const third = { ...first, id: "room-3" };

    enableRemoteMode("pc-home-01");
    store.rooms = [first, second, third];
    store.rememberRoom("room-2");
    expect(store.preferredRoomId()).toBe("room-2");
    expect(local.getItem(appCacheKey("selected-room"))).toBe(JSON.stringify("room-2"));

    // Switch to another device and reset memory state
    selectInstance("pc-work-02");
    store.reset();
    const uiOrder = useUiOrderStore();
    uiOrder.reset();
    store.rooms = [first, second, third];
    // Stale localStorage rooms-order must not override server ui-order
    local.setItem(appCacheKey("rooms-order"), JSON.stringify(["room-2", "room-1"]));
    uiOrder.rooms = ["room-3", "room-1"];
    expect(store.entryRoomId()).toBe("room-3");
    store.rememberRoom("room-3");

    // Switch back to first device and reset -> restores room-2 from device cache
    selectInstance("pc-home-01");
    store.reset();
    uiOrder.reset();
    store.rooms = [first, second, third];
    expect(store.entryRoomId()).toBe("room-2");

    // Deleting a non-selected room keeps selected-room intact
    vi.mocked(deleteRoom).mockResolvedValue();
    await store.remove("room-3");
    expect(local.getItem(appCacheKey("selected-room"))).toBe(JSON.stringify("room-2"));

    // Deleting the selected room clears selected-room and falls back cleanly
    vi.mocked(deleteRoom).mockResolvedValue();
    await store.remove("room-2");
    expect(local.getItem(appCacheKey("selected-room"))).toBeNull();
    expect(store.entryRoomId()).toBe("room-1");
  });

  it("appends newer message pages in seq order and updates hasNewer and nextAfterSeq", () => {
    const store = useRoomsStore();
    const initial = roomFixture();
    initial.hasNewer = true;
    initial.nextAfterSeq = 2;
    store.sync(initial, "channel-default");

    const base = initial.messages[0]!;
    store.appendPage(
      initial.room.id,
      {
        messages: [
          { ...base, id: "msg-4", seq: 4, content: "fourth" },
          { ...base, id: "msg-3", seq: 3, content: "third" },
        ],
        hasMore: true,
        nextBeforeSeq: 3,
        hasNewer: false,
        nextAfterSeq: null,
      },
      "channel-default",
    );

    const updated = store.snapshots[store.snapshotKey(initial.room.id, "channel-default")]!;
    expect(updated.messages.map((message) => message.seq)).toEqual([1, 2, 3, 4]);
    expect(updated.hasNewer).toBe(false);
    expect(updated.nextAfterSeq).toBeNull();
  });

  it("removes deleted messages in place for the target channel only", () => {
    const store = useRoomsStore();
    const initial = roomFixture();
    const otherChannel = roomFixture();
    store.sync(initial, "channel-default");
    store.sync(otherChannel, "channel-other");

    store.removeMessages(initial.room.id, ["msg-0001"], "channel-default");

    const updated = store.snapshots[store.snapshotKey(initial.room.id, "channel-default")]!;
    const untouched = store.snapshots[store.snapshotKey(initial.room.id, "channel-other")]!;
    expect(updated.messages.map((message) => message.id)).toEqual(["msg-0002"]);
    expect(untouched.messages.map((message) => message.id)).toEqual(["msg-0001", "msg-0002"]);

    // Removing missing IDs or unknown channels is a safe no-op
    store.removeMessages(initial.room.id, ["non-existent"], "channel-default");
    store.removeMessages(initial.room.id, ["msg-0002"], "missing-channel");
    expect(updated.messages.map((message) => message.id)).toEqual(["msg-0002"]);
  });

  it("loads server ui-order alongside rooms and still succeeds when ui-order fetch fails", async () => {
    const first = { ...roomFixture().room, id: "room-1" };
    const second = { ...first, id: "room-2" };
    vi.mocked(fetchRooms).mockResolvedValue([first, second]);
    vi.mocked(fetchUiOrder).mockResolvedValueOnce({
      version: 1,
      rooms: ["room-2", "room-1"],
      channels: {},
      memberTrees: {},
    });

    const store = useRoomsStore();
    await store.load();
    await useUiOrderStore().ensureLoaded();
    expect(store.entryRoomId()).toBe("room-2");

    // Reset and simulate /api/ui-order failing -> rooms still load normally
    store.reset();
    useUiOrderStore().reset();
    vi.mocked(fetchUiOrder).mockRejectedValueOnce(new Error("ui-order unavailable"));
    await store.load();
    await useUiOrderStore().ensureLoaded();
    expect(store.rooms.map((room) => room.id)).toEqual(["room-1", "room-2"]);
    expect(store.entryRoomId()).toBe("room-1");
  });

  it("skips replacing room entries when sync/syncMetadata receives identical room fields", () => {
    const store = useRoomsStore();
    const initial = roomFixture();
    store.rooms = [{ ...initial.room }];
    const storedRoom = store.rooms[0];
    const spliceSpy = vi.spyOn(store.rooms, "splice");

    store.sync({ ...initial, room: { ...initial.room } }, "channel-default");
    expect(spliceSpy).not.toHaveBeenCalled();
    expect(store.rooms[0]).toBe(storedRoom);

    store.syncMetadata({ ...initial, eventId: 20, room: { ...initial.room } }, "channel-default");
    expect(spliceSpy).not.toHaveBeenCalled();
    expect(store.rooms[0]).toBe(storedRoom);

    const renamedRoom = { ...initial.room, name: "Updated Project" };
    store.syncMetadata({ ...initial, eventId: 21, room: renamedRoom }, "channel-default");
    expect(spliceSpy).toHaveBeenCalledTimes(1);
    expect(store.rooms[0]).toEqual(renamedRoom);
    expect(store.rooms[0]?.name).toBe("Updated Project");
  });

  it("inserts, confirms, removes optimistic messages and deduplicates against WS events without downgrading deliveries", () => {
    const store = useRoomsStore();
    const initial = roomFixture();
    const roomId = initial.room.id;
    const channelId = "channel-default";
    store.sync(initial, channelId);
    const scope = store.snapshotKey(roomId, channelId);

    const optimistic = {
      ...initial.messages[0]!,
      id: "optimistic:pub-new",
      publicationId: "pub-new",
      seq: 3,
      content: "Optimistic hello",
      deliveries: [],
    };
    store.insertOptimisticMessage(roomId, channelId, optimistic);
    expect(store.snapshots[scope]!.messages.map((m) => m.id)).toEqual([
      "msg-0001",
      "msg-0002",
      "optimistic:pub-new",
    ]);

    // Concurrent real message arriving via WS while optimistic is pending is accepted despite same provisional seq
    const concurrent = {
      ...initial.messages[1]!,
      id: "msg-0003",
      publicationId: "pub-other",
      seq: 3,
      content: "Agent reply",
    };
    store.applyMessages(roomId, [concurrent], {}, channelId);
    expect(store.snapshots[scope]!.messages.map((m) => m.id)).toEqual([
      "msg-0001",
      "msg-0002",
      "msg-0003",
      "optimistic:pub-new",
    ]);

    // 201 confirms optimistic message in-place without duplicates
    const confirmed = {
      ...optimistic,
      id: "msg-0004",
      seq: 4,
      deliveries: [
        {
          ...initial.messages[0]!.deliveries[0]!,
          id: "del-4",
          status: "pending" as const,
          updatedAt: "2026-12-31T01:00:01Z",
          receivedAt: null,
        },
      ],
    };
    store.confirmOptimisticMessage(roomId, channelId, optimistic.id, confirmed);
    expect(store.snapshots[scope]!.messages.map((m) => m.id)).toEqual([
      "msg-0001",
      "msg-0002",
      "msg-0003",
      "msg-0004",
    ]);

    // Subsequent WS delivery update merges in-place without duplicates
    const wsReceived = {
      ...confirmed,
      deliveries: [
        {
          ...confirmed.deliveries[0]!,
          status: "received" as const,
          updatedAt: "2026-12-31T01:00:03Z",
          receivedAt: "2026-12-31T01:00:03Z",
        },
      ],
    };
    store.applyMessages(roomId, [wsReceived], {}, channelId);
    expect(store.snapshots[scope]!.messages).toHaveLength(4);
    expect(store.snapshots[scope]!.messages[3]!.deliveries[0]!.status).toBe("received");

    // Case: WS arrives BEFORE 201 response -> optimistic removed by publicationId and late 201 never downgrades deliveries
    const optimisticEarlyWs = {
      ...optimistic,
      id: "optimistic:pub-ws-first",
      publicationId: "pub-ws-first",
      seq: 5,
      content: "WS beat 201",
    };
    store.insertOptimisticMessage(roomId, channelId, optimisticEarlyWs);
    const wsBeat201 = {
      ...optimisticEarlyWs,
      id: "msg-0005",
      seq: 5,
      deliveries: [
        {
          ...confirmed.deliveries[0]!,
          id: "del-5",
          status: "received" as const,
          updatedAt: "2026-12-31T01:00:05Z",
          receivedAt: "2026-12-31T01:00:05Z",
        },
      ],
    };
    store.applyMessages(roomId, [wsBeat201], {}, channelId);
    expect(store.snapshots[scope]!.messages.map((m) => m.id)).toEqual([
      "msg-0001",
      "msg-0002",
      "msg-0003",
      "msg-0004",
      "msg-0005",
    ]);

    const late201 = {
      ...wsBeat201,
      deliveries: [
        {
          ...confirmed.deliveries[0]!,
          id: "del-5",
          status: "pending" as const,
          updatedAt: "2026-12-31T01:00:04Z",
          receivedAt: null,
        },
      ],
    };
    const mergedResult = store.confirmOptimisticMessage(
      roomId,
      channelId,
      optimisticEarlyWs.id,
      late201,
    );
    expect(mergedResult.deliveries[0]!.status).toBe("received");
    expect(store.snapshots[scope]!.messages).toHaveLength(5);
    expect(store.snapshots[scope]!.messages[4]!.deliveries[0]!.status).toBe("received");

    // Historical page (hasNewer === true): late confirmation must not append a sequence gap
    // or inflate summary.totalMessages
    store.snapshots[scope]!.hasNewer = true;
    const totalBeforeHistory = store.snapshots[scope]!.summary.totalMessages;
    const gapMsg = {
      ...confirmed,
      id: "msg-0200",
      publicationId: "pub-200",
      seq: 200,
    };
    const gapReturned = store.confirmOptimisticMessage(roomId, channelId, undefined, gapMsg);
    expect(gapReturned.id).toBe("msg-0200");
    expect(store.snapshots[scope]!.messages.map((m) => m.id)).toEqual([
      "msg-0001",
      "msg-0002",
      "msg-0003",
      "msg-0004",
      "msg-0005",
    ]);
    expect(store.snapshots[scope]!.summary.totalMessages).toBe(totalBeforeHistory);
    store.snapshots[scope]!.hasNewer = false;

    // Failed optimistic message removal leaves confirmed messages untouched
    const optimisticFail = {
      ...optimistic,
      id: "optimistic:pub-fail",
      publicationId: "pub-fail",
      seq: 6,
    };
    store.insertOptimisticMessage(roomId, channelId, optimisticFail);
    expect(store.snapshots[scope]!.messages).toHaveLength(6);
    store.removeOptimisticMessage(roomId, channelId, optimisticFail.id);
    expect(store.snapshots[scope]!.messages).toHaveLength(5);
  });

  it("enforces an LRU cap of 10 cached channel snapshots and evicts least-recently-used entries", () => {
    const store = useRoomsStore();
    const base = roomFixture();
    const roomId = base.room.id;

    for (let i = 1; i <= MAX_CACHED_SNAPSHOTS; i += 1) {
      store.sync(roomFixture(), `ch-${i}`);
    }
    expect(Object.keys(store.snapshots)).toHaveLength(MAX_CACHED_SNAPSHOTS);

    // Touch ch-1 so ch-2 becomes the least-recently-used snapshot
    store.syncMetadata({ ...roomFixture(), eventId: 20 }, "ch-1");
    store.sync(roomFixture(), "ch-11");

    expect(Object.keys(store.snapshots)).toHaveLength(MAX_CACHED_SNAPSHOTS);
    expect(store.snapshots[store.snapshotKey(roomId, "ch-1")]).toBeDefined();
    expect(store.snapshots[store.snapshotKey(roomId, "ch-2")]).toBeUndefined();
    expect(store.snapshots[store.snapshotKey(roomId, "ch-11")]).toBeDefined();
  });

  it("marks static delivery receipts, terminal deliveries, and capability arrays non-reactive while keeping snapshot mutations reactive", () => {
    const store = useRoomsStore();
    const initial = roomFixture();
    const receipt = { rawPayload: { nested: { token: "abc" } } };
    initial.messages[0]!.capabilities = [{ type: "skill", id: "s1", name: "check" }];
    initial.messages[0]!.deliveries = [
      {
        ...initial.messages[0]!.deliveries[0]!,
        status: "received",
        receipt,
      },
      {
        ...initial.messages[0]!.deliveries[0]!,
        id: "del-pending",
        status: "pending",
        receipt: { pendingMeta: true },
      },
    ];

    store.sync(initial, "channel-default");
    const scope = store.snapshotKey(initial.room.id, "channel-default");
    const storedMsg = store.snapshots[scope]!.messages[0]!;

    expect(isReactive(storedMsg.capabilities)).toBe(false);
    expect(isReactive(storedMsg.deliveries[0])).toBe(false);
    expect(isReactive(storedMsg.deliveries[0]!.receipt)).toBe(false);
    expect(isReactive(storedMsg.deliveries[1]!.receipt)).toBe(false);
    expect(isReactive(store.snapshots[scope]!.messages)).toBe(true);
  });
});
