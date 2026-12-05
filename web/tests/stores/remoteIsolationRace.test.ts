import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { apiClient } from "@/services/api";
import { verifyRemoteAccess } from "@/domains/remote/remoteNavigation";
import { channelCacheKey } from "@/services/cacheKeys";
import {
  enableRemoteMode,
  getRemoteSessionGeneration,
  markAuthorized,
  notifyRemoteRevoked,
  onRemoteRevoked,
  resetRemoteContextForTest,
  selectInstance,
  useRemoteContext,
} from "@/services/remoteContext";
import {
  clearRoom,
  createRoom,
  deleteRoom,
  updateRoom,
  type ClearedRoom,
  type Room,
} from "@/services/roomApi";
import type * as roomApi from "@/services/roomApi";
import { createChannel, deleteChannel, type Channel } from "@/services/channelApi";
import type * as channelApi from "@/services/channelApi";
import { useChannelsStore } from "@/stores/channels";
import { bindRemoteStoreLifecycle } from "@/stores/remoteSession";
import { useRoomsStore } from "@/stores/rooms";

import { roomFixture } from "../fixtures/room";

vi.mock("@/services/roomApi", async (importOriginal) => ({
  ...(await importOriginal<typeof roomApi>()),
  createRoom: vi.fn(),
  deleteRoom: vi.fn(),
  updateRoom: vi.fn(),
  clearRoom: vi.fn(),
}));

vi.mock("@/services/channelApi", async (importOriginal) => ({
  ...(await importOriginal<typeof channelApi>()),
  createChannel: vi.fn(),
  deleteChannel: vi.fn(),
}));

function memoryStorage(): Storage {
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

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

describe("remote multi-instance async race protection", () => {
  let local: Storage;
  let unbind: (() => void) | undefined;
  const originalAdapter = apiClient.defaults.adapter;

  beforeEach(() => {
    resetRemoteContextForTest();
    local = memoryStorage();
    vi.stubGlobal("window", {
      localStorage: local,
      sessionStorage: memoryStorage(),
      location: { pathname: "/", search: "?instance=pc-a" },
    });
    const pinia = createPinia();
    setActivePinia(pinia);
    unbind = bindRemoteStoreLifecycle(pinia);
  });

  afterEach(() => {
    apiClient.defaults.adapter = originalAdapter;
    unbind?.();
    resetRemoteContextForTest();
    vi.unstubAllGlobals();
    vi.resetAllMocks();
  });

  it("drops stale 401 grant_revoked from instance A after switching to authorized instance B", async () => {
    enableRemoteMode("pc-a");
    markAuthorized("pc-a");
    const genA = getRemoteSessionGeneration();

    const revokedCodes: string[] = [];
    const unsubscribe = onRemoteRevoked((code) => revokedCodes.push(code));

    const pendingA = deferred<never>();
    apiClient.defaults.adapter = async (config) => {
      await pendingA.promise;
      throw { isAxiosError: true, config };
    };

    const requestA = apiClient.get("/api/room").catch((err: unknown) => err);
    await Promise.resolve();

    // Switch to pc-b and authorize it before pc-a fails
    selectInstance("pc-b");
    markAuthorized("pc-b");

    // Reject pc-a with a 401 grant_revoked HTTP error
    pendingA.reject({
      isAxiosError: true,
      config: { url: "/api/room", headers: { "X-Conflua-Instance": "pc-a" } },
      response: {
        status: 401,
        headers: { "content-type": "application/json", "x-request-id": "req-a-401" },
        data: { code: "grant_revoked", error: "Revoked", requestId: "req-a-401" },
      },
    });
    await requestA;

    // Also test direct stale notification targeting pc-a or generation A
    expect(notifyRemoteRevoked("grant_revoked", { instanceId: "pc-a", generation: genA })).toBe(
      false,
    );

    const remote = useRemoteContext();
    expect(remote.instanceId.value).toBe("pc-b");
    expect(remote.authState.value).toBe("authorized");
    expect(revokedCodes).toEqual([]);
    unsubscribe();
  });

  it("preserves instance B rooms, snapshots, channels, and drafts when delayed A writes resolve", async () => {
    enableRemoteMode("pc-a");
    markAuthorized("pc-a");

    const rooms = useRoomsStore();
    const channels = useChannelsStore();
    const sharedRoom = roomFixture().room;
    const sharedChannelId = "ch-shared";

    const createDef = deferred<Room>();
    const removeDef = deferred<void>();
    const clearDef = deferred<ClearedRoom>();
    const updateDef = deferred<Room>();
    const createChDef = deferred<Channel>();
    const deleteChDef = deferred<void>();

    vi.mocked(createRoom).mockReturnValueOnce(createDef.promise);
    vi.mocked(deleteRoom).mockReturnValueOnce(removeDef.promise);
    vi.mocked(clearRoom).mockReturnValueOnce(clearDef.promise);
    vi.mocked(updateRoom).mockReturnValueOnce(updateDef.promise);
    vi.mocked(createChannel).mockReturnValueOnce(createChDef.promise);
    vi.mocked(deleteChannel).mockReturnValueOnce(deleteChDef.promise);

    // Kick off async mutations while on pc-a
    const pCreate = rooms.create({ name: "From A", workspacePath: "/a" });
    const pRemove = rooms.remove(sharedRoom.id);
    const pClear = rooms.clear(sharedRoom.id, sharedChannelId);
    const pUpdate = rooms.update(sharedRoom.id, { name: "Updated A" });
    const pCreateCh = channels.create(sharedRoom.id, {
      name: "ch-a",
      description: "",
      channelId: "ch-a-id",
      useWorktree: false,
    });
    const pRemoveCh = channels.remove(sharedRoom.id, sharedChannelId);

    // Switch to pc-b and populate identical room/channel IDs + draft cache
    selectInstance("pc-b");
    markAuthorized("pc-b");
    const snapshotB = roomFixture();
    snapshotB.room.name = "Room B";
    rooms.rooms = [snapshotB.room];
    rooms.sync(snapshotB, sharedChannelId);
    const draftKeyB = channelCacheKey(sharedRoom.id, sharedChannelId, "draft");
    local.setItem(draftKeyB, JSON.stringify({ content: "Draft on B" }));
    const channelB: Channel = {
      id: sharedChannelId,
      roomId: sharedRoom.id,
      name: "Channel B",
      description: "",
      workingPath: "/b",
      isDefault: true,
      status: "active",
      workspaceKind: "existing",
      createdAt: "2026-12-05T00:00:00Z",
    };
    channels.byRoom[`conflua:i:pc-b:room:${encodeURIComponent(sharedRoom.id)}:channels`] = [
      channelB,
    ];

    // Now resolve all delayed pc-a mutations
    createDef.resolve({ ...sharedRoom, id: "room-a-new", name: "From A" });
    removeDef.resolve();
    clearDef.resolve({
      removedMessages: 5,
      removedMembers: 0,
      metadata: {
        summary: snapshotB.summary,
        eventId: 99,
        room: { ...sharedRoom, name: "Cleared A" },
        groups: [],
        members: [],
        sessions: [],
      },
    });
    updateDef.resolve({ ...sharedRoom, name: "Updated A" });
    createChDef.resolve({ ...channelB, id: "ch-a-id", name: "ch-a" });
    deleteChDef.resolve();

    await Promise.all([pCreate, pRemove, pClear, pUpdate, pCreateCh, pRemoveCh]);

    // Instance B state and draft storage must remain completely untouched
    expect(rooms.rooms).toHaveLength(1);
    expect(rooms.rooms[0]?.id).toBe(sharedRoom.id);
    expect(rooms.rooms[0]?.name).toBe("Room B");
    expect(rooms.snapshots[rooms.snapshotKey(sharedRoom.id, sharedChannelId)]?.room.name).toBe(
      "Room B",
    );
    expect(local.getItem(draftKeyB)).toBe(JSON.stringify({ content: "Draft on B" }));
    expect(channels.channels(sharedRoom.id)).toEqual([channelB]);
  });

  it("ignores delayed verifyRemoteAccess revoked and authorized responses from instance A after switching to B", async () => {
    for (const staleState of ["revoked", "authorized"] as const) {
      resetRemoteContextForTest();
      enableRemoteMode("pc-a");

      const pendingAccess = deferred<{
        status: number;
        statusText: string;
        headers: Record<string, string>;
        data: { state: string; instanceId: string };
      }>();
      apiClient.defaults.adapter = async (config) => ({
        ...(await pendingAccess.promise),
        config,
      });

      const revokedCodes: string[] = [];
      const unsubscribe = onRemoteRevoked((code) => revokedCodes.push(code));

      const verifyA = verifyRemoteAccess("pc-a");
      await Promise.resolve();

      // Switch to pc-b and authorize it before pc-a's /gate/access returns
      selectInstance("pc-b");
      markAuthorized("pc-b");

      pendingAccess.resolve({
        status: 200,
        statusText: "OK",
        headers: { "content-type": "application/json" },
        data: { state: staleState, instanceId: "pc-a" },
      });
      await verifyA;

      const remote = useRemoteContext();
      expect(remote.instanceId.value).toBe("pc-b");
      expect(remote.authState.value).toBe("authorized");
      expect(revokedCodes).toEqual([]);
      unsubscribe();
    }
  });
});
