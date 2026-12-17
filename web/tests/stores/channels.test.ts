import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ApiClientError } from "@/services/api";
import type { Channel } from "@/services/channelApi";
import {
  archiveChannel,
  createChannel,
  deleteChannel,
  fetchArchivedChannels,
  fetchChannel,
  fetchChannels,
  unarchiveChannel,
  updateChannel,
} from "@/services/channelApi";
import { ARCHIVED_CHANNEL_LIMIT, useChannelsStore } from "@/stores/channels";
import { roomCacheKey } from "@/services/cacheKeys";

const DEFAULT_CHANNEL_ID = "0000000000123";

vi.mock("@/services/channelApi", () => ({
  archiveChannel: vi.fn(),
  createChannel: vi.fn(),
  deleteChannel: vi.fn(),
  fetchArchivedChannels: vi.fn(),
  fetchChannel: vi.fn(),
  fetchChannels: vi.fn(),
  unarchiveChannel: vi.fn(),
  updateChannel: vi.fn(),
}));

function channel(overrides: Partial<Channel> = {}): Channel {
  return {
    id: DEFAULT_CHANNEL_ID,
    roomId: "room-1",
    name: "默认",
    description: "",
    workingPath: "D:/work/conflua",
    isDefault: true,
    status: "active",
    workspaceKind: "existing",
    createdAt: null,
    ...overrides,
  };
}

describe("channel state", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    vi.mocked(fetchArchivedChannels).mockResolvedValue({ channels: [], total: 0 });
    setActivePinia(createPinia());
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("discovers each room's default by flag and enters a valid recent channel when available", async () => {
    const otherDefault = channel({ id: "0000000000223", roomId: "room-2" });
    const additional = channel({ id: "0000000000124", isDefault: false });
    vi.mocked(fetchChannels).mockResolvedValueOnce([additional, channel()]);
    vi.mocked(fetchChannels).mockResolvedValueOnce([otherDefault]);
    const store = useChannelsStore();
    await store.load("room-1");
    await store.load("room-2");

    expect(store.entryChannelId("room-1")).toBe(DEFAULT_CHANNEL_ID);
    expect(store.entryChannelId("room-2")).toBe(otherDefault.id);
    store.remember("room-1", additional.id);
    expect(store.entryChannelId("room-1")).toBe(additional.id);
    expect(store.entryChannelId("room-2")).toBe(otherDefault.id);
  });

  it("loads only active channels initially, lazy-loads archived channels on demand, and supports backend archived search", async () => {
    const recent = channel({
      id: "recent",
      name: "1203 Recent",
      isDefault: false,
      status: "archived",
      archivedAt: "2026-12-01T00:00:00Z",
    });
    const archived = channel({
      id: "archived",
      name: "1201 Older",
      isDefault: false,
      status: "archived",
      archivedAt: "2026-01-01T00:00:00Z",
    });
    const olderMatch = channel({
      id: "older-match",
      name: "1203 Deep Archive",
      isDefault: false,
      status: "archived",
      archivedAt: "2025-11-01T00:00:00Z",
    });
    vi.mocked(fetchChannels).mockResolvedValue([channel()]);
    vi.mocked(fetchArchivedChannels)
      .mockResolvedValueOnce({ channels: [recent, archived], total: 10 })
      .mockResolvedValueOnce({ channels: [recent, olderMatch], total: 2 });
    const store = useChannelsStore();

    await store.load("room-1");
    await store.load("room-1");

    expect(fetchChannels).toHaveBeenCalledOnce();
    expect(fetchChannels).toHaveBeenCalledWith("room-1", {
      status: "active",
      signal: expect.any(AbortSignal),
    });
    expect(fetchArchivedChannels).not.toHaveBeenCalled();
    expect(store.archivedLoaded("room-1")).toBe(false);
    expect(store.activeChannels("room-1").map((item) => item.id)).toEqual([DEFAULT_CHANNEL_ID]);
    expect(store.resolveChannelId("room-1", DEFAULT_CHANNEL_ID)).toBe(DEFAULT_CHANNEL_ID);

    await Promise.all([store.loadArchived("room-1"), store.loadArchived("room-1")]);
    expect(fetchArchivedChannels).toHaveBeenCalledOnce();
    expect(fetchArchivedChannels).toHaveBeenCalledWith("room-1", {
      limit: ARCHIVED_CHANNEL_LIMIT,
      offset: 0,
      signal: expect.any(AbortSignal),
    });
    expect(store.archivedLoaded("room-1")).toBe(true);
    expect(store.archivedLoading("room-1")).toBe(false);
    expect(store.archivedError("room-1")).toBeNull();
    expect(store.archivedChannels("room-1").map((item) => item.id)).toEqual(["recent", "archived"]);
    expect(store.archivedTotal("room-1")).toBe(10);
    expect(store.resolveChannelId("room-1", "archived")).toBe("archived");
    store.remember("room-1", DEFAULT_CHANNEL_ID);
    store.remember("room-1", "archived");
    expect(store.preferredChannel("room-1")).toBe(DEFAULT_CHANNEL_ID);
    expect(store.resolveChannelId("room-1", "deleted")).toBeUndefined();
    expect(store.resolveChannelId("room-1", "missing")).toBeUndefined();

    const hits = await store.searchArchived("room-1", "1203");
    expect(fetchArchivedChannels).toHaveBeenLastCalledWith("room-1", {
      keyword: "1203",
      limit: ARCHIVED_CHANNEL_LIMIT,
      signal: undefined,
    });
    expect(hits.map((item) => item.id)).toEqual(["recent", "older-match"]);
    expect(store.channel("room-1", "older-match")).toEqual(olderMatch);
    expect(store.archivedTotal("room-1")).toBe(10);
  });

  it("tracks archived load errors, allows retry, and skips backfill when archived list is unloaded", async () => {
    const target = channel({ id: "arch-only", isDefault: false, status: "archived" });
    vi.mocked(fetchChannels).mockResolvedValue([channel()]);
    vi.mocked(fetchChannel).mockResolvedValueOnce(target);
    vi.mocked(deleteChannel).mockResolvedValueOnce();
    vi.mocked(fetchArchivedChannels)
      .mockRejectedValueOnce(new Error("offline"))
      .mockResolvedValueOnce({ channels: [], total: 0 });
    const store = useChannelsStore();

    await store.load("room-1");
    await store.lookup("room-1", target.id);
    await store.remove("room-1", target.id);
    expect(fetchArchivedChannels).not.toHaveBeenCalled();

    await expect(store.loadArchived("room-1")).rejects.toThrow("offline");
    expect(store.archivedLoaded("room-1")).toBe(false);
    expect(store.archivedError("room-1")).not.toBeNull();

    await store.loadArchived("room-1", true);
    expect(store.archivedLoaded("room-1")).toBe(true);
    expect(store.archivedError("room-1")).toBeNull();

    store.reset("room-1");
    expect(store.archivedLoaded("room-1")).toBe(false);
    expect(store.archivedError("room-1")).toBeNull();
  });

  it("restores the selected channel per room after the store is recreated", () => {
    const values = new Map<string, string>();
    vi.stubGlobal("window", {
      localStorage: {
        getItem: (key: string) => values.get(key) ?? null,
        setItem: (key: string, value: string) => values.set(key, value),
        removeItem: (key: string) => void values.delete(key),
      },
    });
    const firstStore = useChannelsStore();
    firstStore.byRoom[roomCacheKey("room-1", "channels")] = [channel({ id: "channel-api" })];
    firstStore.byRoom[roomCacheKey("room-2", "channels")] = [
      channel({ id: "channel-design", roomId: "room-2" }),
    ];
    firstStore.remember("room-1", "channel-api");
    firstStore.remember("room-2", "channel-design");

    setActivePinia(createPinia());
    const restoredStore = useChannelsStore();

    expect(restoredStore.preferredChannel("room-1")).toBe("channel-api");
    expect(restoredStore.preferredChannel("room-2")).toBe("channel-design");
  });

  it("refreshes a revisited room and drops a selection archived elsewhere", async () => {
    const previous = channel({ id: "channel-api", isDefault: false });
    const added = channel({ id: "channel-new", isDefault: false });
    const other = channel({ roomId: "room-2" });
    vi.mocked(fetchChannels)
      .mockResolvedValueOnce([channel(), previous])
      .mockResolvedValueOnce([other])
      .mockResolvedValueOnce([channel(), added, { ...previous, status: "archived" }]);
    const store = useChannelsStore();
    await store.load("room-1");
    store.remember("room-1", previous.id);
    await store.load("room-2");

    await store.load("room-1", true);

    expect(fetchChannels).toHaveBeenCalledTimes(3);
    expect(store.activeChannels("room-1").map((item) => item.id)).toEqual([
      DEFAULT_CHANNEL_ID,
      added.id,
    ]);
    expect(store.preferredChannel("room-1")).toBeUndefined();
    expect(store.activeChannels("room-2")).toEqual([other]);
  });

  it("stores the created channel and its description", async () => {
    vi.mocked(createChannel).mockResolvedValue(
      channel({ id: "channel-new", name: "API", description: "Backend work", isDefault: false }),
    );
    const store = useChannelsStore();
    const request = {
      name: "API",
      description: "Backend work",
      channelId: "channel-new",
      useWorktree: false,
    };

    await store.create("room-1", request);

    expect(createChannel).toHaveBeenCalledWith("room-1", request);
    expect(store.channel("room-1", "channel-new")?.description).toBe("Backend work");
    expect(store.preferredChannel("room-1")).toBe("channel-new");
  });

  it("updates channel details without changing channel order or current selection", async () => {
    const store = useChannelsStore();
    const target = channel({ id: "channel-api", isDefault: false });
    store.byRoom[roomCacheKey("room-1", "channels")] = [channel(), target];
    store.remember("room-1", target.id);
    const request = { name: "Backend", description: "API changes" };
    vi.mocked(updateChannel).mockResolvedValue({ ...target, ...request });

    await store.update("room-1", target.id, request);

    expect(updateChannel).toHaveBeenCalledWith("room-1", target.id, request);
    expect(store.channels("room-1").map((item) => item.id)).toEqual([
      DEFAULT_CHANNEL_ID,
      target.id,
    ]);
    expect(store.channel("room-1", target.id)).toEqual({ ...target, ...request });
    expect(store.preferredChannel("room-1")).toBe(target.id);
    vi.mocked(updateChannel).mockRejectedValue(new Error("Name conflict"));
    await expect(
      store.update("room-1", target.id, { name: "Duplicate", description: "" }),
    ).rejects.toThrow("Name conflict");
    expect(store.channel("room-1", target.id)?.name).toBe("Backend");
  });

  it("looks up an unconfirmed channel without creating another one", async () => {
    vi.mocked(fetchChannel).mockResolvedValue(
      channel({ id: "channel-new", name: "API", isDefault: false }),
    );
    const store = useChannelsStore();

    await store.lookup("room-1", "channel-new");

    expect(fetchChannel).toHaveBeenCalledWith("room-1", "channel-new");
    expect(store.channel("room-1", "channel-new")?.name).toBe("API");
    expect(createChannel).not.toHaveBeenCalled();
  });

  it("removes the deleted channel from selection while preserving other channels and rooms", async () => {
    const store = useChannelsStore();
    store.byRoom[roomCacheKey("room-1", "channels")] = [
      channel(),
      channel({ id: "channel-api", isDefault: false }),
    ];
    store.byRoom[roomCacheKey("room-2", "channels")] = [channel({ roomId: "room-2" })];
    store.remember("room-1", "channel-api");
    store.remember("room-2", DEFAULT_CHANNEL_ID);
    vi.mocked(deleteChannel).mockResolvedValue();

    await store.remove("room-1", "channel-api");

    expect(deleteChannel).toHaveBeenCalledWith("room-1", "channel-api");
    expect(store.activeChannels("room-1").map((item) => item.id)).toEqual([DEFAULT_CHANNEL_ID]);
    expect(store.resolveChannelId("room-1", "channel-api")).toBeUndefined();
    expect(store.preferredChannel("room-1")).toBeUndefined();
    expect(store.channel("room-2", DEFAULT_CHANNEL_ID)?.roomId).toBe("room-2");
    expect(store.preferredChannel("room-2")).toBe(DEFAULT_CHANNEL_ID);
  });

  it("retains the channel and selection when deletion is rejected", async () => {
    const store = useChannelsStore();
    const target = channel({ id: "channel-api", isDefault: false });
    store.byRoom[roomCacheKey("room-1", "channels")] = [channel(), target];
    store.remember("room-1", target.id);
    vi.mocked(deleteChannel).mockRejectedValue(new Error("Channel is busy"));

    await expect(store.remove("room-1", target.id)).rejects.toThrow("Channel is busy");

    expect(store.channel("room-1", target.id)).toEqual(target);
    expect(store.preferredChannel("room-1")).toBe(target.id);
  });

  it("forwards closeSession option and evicts channel on channelDeletionPartial", async () => {
    const store = useChannelsStore();
    const target = channel({ id: "channel-api", isDefault: false });
    store.byRoom[roomCacheKey("room-1", "channels")] = [channel(), target];
    store.remember("room-1", target.id);
    vi.mocked(deleteChannel).mockResolvedValueOnce();

    await store.remove("room-1", target.id, { closeSession: false });
    expect(deleteChannel).toHaveBeenCalledWith("room-1", target.id, { closeSession: false });

    store.byRoom[roomCacheKey("room-1", "channels")] = [channel(), target];
    store.remember("room-1", target.id);
    const partialError = new ApiClientError("Partial channel delete", "http_error", {
      code: "channel_delete_partial",
      outcome: "partial",
      status: 503,
      channelDeletionPartial: {
        channelId: target.id,
        sessionCloseFailures: [
          {
            sessionId: "sess-1",
            code: "session_close_unknown",
            status: "unknown",
            bindings: [],
          },
        ],
      },
    });
    vi.mocked(deleteChannel).mockRejectedValueOnce(partialError);

    await expect(store.remove("room-1", target.id, { closeSession: true })).rejects.toBe(
      partialError,
    );
    expect(store.resolveChannelId("room-1", target.id)).toBeUndefined();
    expect(store.preferredChannel("room-1")).toBeUndefined();
  });

  it("forwards worktree deletion options and evicts channel on worktree-only partial failure", async () => {
    const store = useChannelsStore();
    const target = channel({
      id: "channel-wt",
      isDefault: false,
      workspaceKind: "worktree",
      branch: "conflua/ai-mcp",
      baseBranch: "develop",
    });
    store.byRoom[roomCacheKey("room-1", "channels")] = [channel(), target];
    store.remember("room-1", target.id);
    const worktreePartial = new ApiClientError("Worktree cleanup failed", "http_error", {
      code: "channel_delete_partial",
      outcome: "partial",
      status: 409,
      channelDeletionPartial: {
        channelId: target.id,
        sessionCloseFailures: [],
        worktreeCleanupFailure: {
          stage: "worktree",
          code: "worktree_remove_failed",
          message: "Directory in use",
          path: "D:/work/conflua-ai-mcp",
          branch: "conflua/ai-mcp",
        },
      },
    });
    vi.mocked(deleteChannel).mockRejectedValueOnce(worktreePartial);

    const options = {
      closeSession: true,
      removeWorktree: true,
      deleteBranch: true,
      forceDeleteBranch: false,
    };
    await expect(store.remove("room-1", target.id, options)).rejects.toBe(worktreePartial);
    expect(deleteChannel).toHaveBeenCalledWith("room-1", target.id, options);
    expect(store.resolveChannelId("room-1", target.id)).toBeUndefined();
    expect(store.preferredChannel("room-1")).toBeUndefined();
  });

  it("archives by status without removing cached data or changing the current channel", async () => {
    const store = useChannelsStore();
    const target = channel({ id: "channel-api", isDefault: false });
    store.byRoom[roomCacheKey("room-1", "channels")] = [channel(), target];
    store.byRoom[roomCacheKey("room-2", "channels")] = [channel({ roomId: "room-2" })];
    store.remember("room-1", DEFAULT_CHANNEL_ID);
    const archived = { ...target, name: "Finished API", status: "archived" } as const;
    vi.mocked(archiveChannel).mockResolvedValue(archived);

    await store.archive("room-1", target.id, archived.name);

    expect(archiveChannel).toHaveBeenCalledWith("room-1", target.id, archived.name);
    expect(store.channel("room-1", target.id)).toEqual(archived);
    expect(store.resolveChannelId("room-1", target.id)).toBe(target.id);
    expect(store.preferredChannel("room-1")).toBe(DEFAULT_CHANNEL_ID);
    expect(store.activeChannels("room-2")).toHaveLength(1);
    expect(deleteChannel).not.toHaveBeenCalled();
  });

  it("keeps the channel available when archiving fails", async () => {
    const store = useChannelsStore();
    const target = channel({ id: "channel-api", isDefault: false });
    store.byRoom[roomCacheKey("room-1", "channels")] = [channel(), target];
    vi.mocked(archiveChannel).mockRejectedValue(new Error("Archive failed"));

    await expect(store.archive("room-1", target.id, "Finished API")).rejects.toThrow(
      "Archive failed",
    );

    expect(store.resolveChannelId("room-1", target.id)).toBe(target.id);
    expect(store.channel("room-1", target.id)).toEqual(target);
  });

  it("forwards closeSession option and marks channel archived on partial close failure", async () => {
    const store = useChannelsStore();
    const target = channel({ id: "channel-api", isDefault: false });
    const archived: Channel = { ...target, name: "Finished API", status: "archived" };
    store.byRoom[roomCacheKey("room-1", "channels")] = [channel(), target];
    store.remember("room-1", target.id);
    vi.mocked(archiveChannel).mockResolvedValueOnce(archived);

    await store.archive("room-1", target.id, archived.name, { closeSession: false });
    expect(archiveChannel).toHaveBeenCalledWith("room-1", target.id, archived.name, {
      closeSession: false,
    });

    store.byRoom[roomCacheKey("room-1", "channels")] = [channel(), target];
    store.remember("room-1", target.id);
    const partialError = new ApiClientError("Partial archive", "http_error", {
      code: "channel_archive_partial",
      outcome: "partial",
      status: 503,
      channelArchivePartial: {
        channelId: target.id,
        channel: archived,
        sessionCloseFailures: [
          {
            sessionId: "sess-1",
            code: "session_close_unknown",
            status: "unknown",
            bindings: [],
          },
        ],
      },
    });
    vi.mocked(archiveChannel).mockRejectedValueOnce(partialError);

    await expect(
      store.archive("room-1", target.id, archived.name, { closeSession: true }),
    ).rejects.toBe(partialError);
    expect(store.channel("room-1", target.id)).toEqual(archived);
    expect(store.resolveChannelId("room-1", target.id)).toBe(target.id);
    expect(store.preferredChannel("room-1")).toBeUndefined();
  });

  it("restores a renamed channel and removes another archive while retaining the active entry", async () => {
    const store = useChannelsStore();
    const restored = channel({ id: "restore", isDefault: false, name: "API 2", archivedAt: null });
    const archived = {
      ...restored,
      status: "archived",
      name: "API",
      archivedAt: "2026-12-01T12:00:00Z",
    } as const;
    vi.mocked(fetchChannels).mockResolvedValue([channel()]);
    vi.mocked(fetchArchivedChannels).mockResolvedValueOnce({
      channels: [archived, { ...archived, id: "remove" }],
      total: 2,
    });
    vi.mocked(unarchiveChannel).mockResolvedValue(restored);
    await store.load("room-1");
    await store.loadArchived("room-1");
    await store.unarchive("room-1", archived.id, restored.name);
    store.remember("room-1", restored.id);
    await store.remove("room-1", "remove");
    expect(unarchiveChannel).toHaveBeenCalledWith("room-1", archived.id, { name: "API 2" });
    expect(store.channel("room-1", restored.id)).toEqual(restored);
    expect(store.archivedChannels("room-1")).toEqual([]);
    expect(store.archivedTotal("room-1")).toBe(0);
    expect(store.entryChannelId("room-1")).toBe(restored.id);
  });

  it("retains a looked-up older archived channel across room reloads so it stays restorable", async () => {
    const older = channel({
      id: "arch-6",
      name: "Older Archive",
      isDefault: false,
      status: "archived",
      archivedAt: "2026-01-01T00:00:00Z",
    });
    const recent = channel({
      id: "arch-1",
      name: "Recent Archive",
      isDefault: false,
      status: "archived",
      archivedAt: "2026-12-01T00:00:00Z",
    });
    const restored: Channel = { ...older, status: "active", archivedAt: null };
    vi.mocked(fetchChannels).mockResolvedValue([channel()]);
    vi.mocked(fetchArchivedChannels).mockResolvedValue({ channels: [recent], total: 6 });
    vi.mocked(fetchChannel).mockResolvedValue(older);
    vi.mocked(unarchiveChannel).mockResolvedValue(restored);
    const store = useChannelsStore();

    await store.load("room-1");
    await store.lookup("room-1", older.id);
    await store.load("room-1", true);
    await store.loadArchived("room-1", true);

    expect(store.channel("room-1", older.id)).toEqual(older);
    await store.unarchive("room-1", older.id);
    expect(store.channel("room-1", older.id)).toEqual(restored);
    expect(store.activeChannels("room-1").map((item) => item.id)).toContain(older.id);
  });

  it("discards stale out-of-order archived backfill responses after rapid mutations", async () => {
    const archivedItems = Array.from({ length: 6 }, (_, index) =>
      channel({
        id: `arch-${index + 1}`,
        name: `Archived ${index + 1}`,
        isDefault: false,
        status: "archived",
        archivedAt: `2026-12-0${6 - index}T00:00:00Z`,
      }),
    );
    const seventh = channel({
      id: "arch-7",
      name: "Archived 7",
      isDefault: false,
      status: "archived",
      archivedAt: "2026-11-30T00:00:00Z",
    });
    let resolveFirstBackfill!: (value: { channels: Channel[]; total: number }) => void;
    let resolveSecondBackfill!: (value: { channels: Channel[]; total: number }) => void;
    const firstBackfill = new Promise<{ channels: Channel[]; total: number }>((resolve) => {
      resolveFirstBackfill = resolve;
    });
    const secondBackfill = new Promise<{ channels: Channel[]; total: number }>((resolve) => {
      resolveSecondBackfill = resolve;
    });

    vi.mocked(fetchChannels).mockResolvedValue([channel()]);
    vi.mocked(fetchArchivedChannels)
      .mockResolvedValueOnce({ channels: archivedItems.slice(0, 5), total: 7 })
      .mockReturnValueOnce(firstBackfill)
      .mockReturnValueOnce(secondBackfill);
    vi.mocked(deleteChannel).mockResolvedValue();

    const store = useChannelsStore();
    await store.load("room-1");
    await store.loadArchived("room-1");

    await store.remove("room-1", "arch-1");
    await store.remove("room-1", "arch-2");

    resolveSecondBackfill({
      channels: [...archivedItems.slice(2, 6), seventh],
      total: 5,
    });
    await Promise.resolve();
    await Promise.resolve();

    resolveFirstBackfill({
      channels: archivedItems.slice(1, 6),
      total: 6,
    });
    await Promise.resolve();
    await Promise.resolve();

    expect(store.archivedTotal("room-1")).toBe(5);
    expect(store.archivedChannels("room-1").map((item) => item.id)).toEqual([
      "arch-3",
      "arch-4",
      "arch-5",
      "arch-6",
      "arch-7",
    ]);
    expect(store.channel("room-1", "arch-2")).toBeUndefined();
  });

  it("drops searched archived channels after remote deletion and ignores stale search responses", async () => {
    const remoteDeleted = channel({
      id: "arch-remote",
      name: "Remote Deleted",
      isDefault: false,
      status: "archived",
      archivedAt: "2026-01-01T00:00:00Z",
    });
    const localDeleted = channel({
      id: "arch-local",
      name: "Local Deleted",
      isDefault: false,
      status: "archived",
      archivedAt: "2026-02-01T00:00:00Z",
    });
    let resolveStaleSearch!: (value: { channels: Channel[]; total: number }) => void;
    const staleSearch = new Promise<{ channels: Channel[]; total: number }>((resolve) => {
      resolveStaleSearch = resolve;
    });
    let resolveStaleLookup!: (value: Channel) => void;
    const staleLookup = new Promise<Channel>((resolve) => {
      resolveStaleLookup = resolve;
    });

    vi.mocked(fetchChannels).mockResolvedValue([channel()]);
    vi.mocked(fetchArchivedChannels)
      .mockResolvedValueOnce({ channels: [localDeleted], total: 2 })
      .mockResolvedValueOnce({ channels: [remoteDeleted], total: 1 })
      .mockResolvedValueOnce({ channels: [], total: 0 })
      .mockReturnValueOnce(staleSearch);
    vi.mocked(fetchChannel).mockReturnValueOnce(staleLookup);
    vi.mocked(deleteChannel).mockResolvedValue();

    const store = useChannelsStore();
    await store.load("room-1");
    await store.loadArchived("room-1");
    await store.searchArchived("room-1", "Remote");
    expect(store.resolveChannelId("room-1", remoteDeleted.id)).toBe(remoteDeleted.id);

    await store.loadArchived("room-1", true);
    expect(store.archivedTotal("room-1")).toBe(0);
    expect(store.resolveChannelId("room-1", remoteDeleted.id)).toBeUndefined();

    const pendingSearch = store.searchArchived("room-1", "Local");
    const pendingLookup = store.lookup("room-1", localDeleted.id);
    await store.remove("room-1", localDeleted.id);
    resolveStaleSearch({ channels: [localDeleted], total: 1 });
    resolveStaleLookup(localDeleted);
    await expect(pendingSearch).resolves.toEqual([]);
    await expect(pendingLookup).resolves.toEqual(localDeleted);
    expect(store.resolveChannelId("room-1", localDeleted.id)).toBeUndefined();
  });

  it("retains a searched older archive while it exists on reload and drops it once soft-deleted", async () => {
    const recent = Array.from({ length: 5 }, (_, index) =>
      channel({
        id: `arch-${index + 1}`,
        name: `Recent ${index + 1}`,
        isDefault: false,
        status: "archived",
        archivedAt: `2026-12-0${5 - index}T00:00:00Z`,
      }),
    );
    const older = channel({
      id: "arch-6",
      name: "Older Searched Archive",
      isDefault: false,
      status: "archived",
      archivedAt: "2026-01-01T00:00:00Z",
    });

    vi.mocked(fetchChannels).mockResolvedValue([channel()]);
    vi.mocked(fetchArchivedChannels)
      .mockResolvedValueOnce({ channels: recent, total: 6 })
      .mockResolvedValueOnce({ channels: [older], total: 1 })
      .mockResolvedValueOnce({ channels: recent, total: 6 })
      .mockResolvedValueOnce({ channels: recent, total: 5 });
    vi.mocked(fetchChannel)
      .mockResolvedValueOnce(older)
      .mockRejectedValueOnce(new Error("Channel unavailable"));

    const store = useChannelsStore();
    await store.load("room-1");
    await store.loadArchived("room-1");
    await store.searchArchived("room-1", "Older");
    store.retainArchived("room-1", older.id);

    await store.loadArchived("room-1", true);
    expect(store.resolveChannelId("room-1", older.id)).toBe(older.id);
    expect(store.channel("room-1", older.id)).toEqual(older);

    await store.loadArchived("room-1", true);
    expect(store.archivedTotal("room-1")).toBe(5);
    expect(store.resolveChannelId("room-1", older.id)).toBeUndefined();
    expect(store.channel("room-1", older.id)).toBeUndefined();
  });

  it("paginates archived channels 5 at a time using offset and appends without truncating", async () => {
    const page1 = Array.from({ length: 5 }, (_, index) =>
      channel({
        id: `arch-${index + 1}`,
        name: `Archived ${index + 1}`,
        isDefault: false,
        status: "archived",
        archivedAt: `2026-12-${String(12 - index).padStart(2, "0")}T00:00:00Z`,
      }),
    );
    const page2 = Array.from({ length: 5 }, (_, index) =>
      channel({
        id: `arch-${index + 6}`,
        name: `Archived ${index + 6}`,
        isDefault: false,
        status: "archived",
        archivedAt: `2026-12-${String(7 - index).padStart(2, "0")}T00:00:00Z`,
      }),
    );
    const page3 = [
      channel({
        id: "arch-11",
        name: "Archived 11",
        isDefault: false,
        status: "archived",
        archivedAt: "2026-12-01T00:00:00Z",
      }),
    ];
    vi.mocked(fetchChannels).mockResolvedValue([channel()]);
    vi.mocked(fetchArchivedChannels)
      .mockResolvedValueOnce({ channels: page1, total: 11 })
      .mockResolvedValueOnce({ channels: page2, total: 11 })
      .mockResolvedValueOnce({ channels: page3, total: 11 });

    const store = useChannelsStore();
    await store.load("room-1");
    await store.loadArchived("room-1");

    expect(store.archivedChannels("room-1").map((c) => c.id)).toEqual(page1.map((c) => c.id));
    expect(store.archivedHasMore("room-1")).toBe(true);

    await store.loadMoreArchived("room-1");
    expect(fetchArchivedChannels).toHaveBeenNthCalledWith(2, "room-1", {
      limit: ARCHIVED_CHANNEL_LIMIT,
      offset: 5,
      signal: expect.any(AbortSignal),
    });
    expect(store.archivedChannels("room-1").map((c) => c.id)).toEqual([
      ...page1.map((c) => c.id),
      ...page2.map((c) => c.id),
    ]);
    expect(store.archivedHasMore("room-1")).toBe(true);
    expect(store.archivedLoadingMore("room-1")).toBe(false);

    await store.loadMoreArchived("room-1");
    expect(fetchArchivedChannels).toHaveBeenNthCalledWith(3, "room-1", {
      limit: ARCHIVED_CHANNEL_LIMIT,
      offset: 10,
      signal: expect.any(AbortSignal),
    });
    expect(store.archivedChannels("room-1")).toHaveLength(11);
    expect(store.archivedHasMore("room-1")).toBe(false);

    // Calling loadMoreArchived again after all items loaded is a no-op.
    await store.loadMoreArchived("room-1");
    expect(fetchArchivedChannels).toHaveBeenCalledTimes(3);
  });

  it("refreshes externally renamed channel metadata on forced load without eager archived fetch", async () => {
    const original = channel({ id: "ch-1211", name: "1211", isDefault: false });
    const renamed = channel({
      id: "ch-1211",
      name: "1211-补充-release",
      description: "核对提交历史",
      isDefault: false,
    });
    vi.mocked(fetchChannels)
      .mockResolvedValueOnce([channel(), original])
      .mockResolvedValueOnce([channel(), renamed]);

    const store = useChannelsStore();
    await store.load("room-1");
    expect(store.channel("room-1", "ch-1211")?.name).toBe("1211");

    await store.load("room-1", true);
    expect(fetchChannels).toHaveBeenCalledTimes(2);
    expect(store.channel("room-1", "ch-1211")?.name).toBe("1211-补充-release");
    expect(store.channel("room-1", "ch-1211")?.description).toBe("核对提交历史");
    expect(fetchArchivedChannels).not.toHaveBeenCalled();
  });

  it("syncs archivedByRoom, lookedUpByRoom, and byRoom when updating an archived channel without reverting on reload", async () => {
    const listedArchived = channel({
      id: "arch-listed",
      name: "Listed Archive",
      description: "old listed desc",
      isDefault: false,
      status: "archived",
      archivedAt: "2026-12-02T00:00:00Z",
    });
    const updatedListed: Channel = {
      ...listedArchived,
      name: "默认",
      description: "updated listed desc",
    };
    const lookedUpArchived = channel({
      id: "arch-deep",
      name: "Deep Archive",
      description: "old deep desc",
      isDefault: false,
      status: "archived",
      archivedAt: "2026-01-01T00:00:00Z",
    });
    const updatedLookedUp: Channel = {
      ...lookedUpArchived,
      name: "Deep Archive Renamed",
      description: "updated deep desc",
    };

    let resolveStaleBackfill!: (value: { channels: Channel[]; total: number }) => void;
    const staleBackfill = new Promise<{ channels: Channel[]; total: number }>((resolve) => {
      resolveStaleBackfill = resolve;
    });

    vi.mocked(fetchChannels).mockResolvedValue([channel()]);
    vi.mocked(fetchArchivedChannels)
      .mockResolvedValueOnce({ channels: [listedArchived], total: 2 })
      .mockReturnValueOnce(staleBackfill);
    vi.mocked(fetchChannel).mockResolvedValueOnce(lookedUpArchived);
    vi.mocked(updateChannel)
      .mockResolvedValueOnce(updatedListed)
      .mockResolvedValueOnce(updatedLookedUp);

    const store = useChannelsStore();
    await store.load("room-1");
    await store.loadArchived("room-1");
    await store.lookup("room-1", lookedUpArchived.id);

    // Start a refreshArchived in the background before updating the listed archived channel.
    const pendingBackfill = store.refreshArchived("room-1");
    await store.update("room-1", listedArchived.id, {
      name: updatedListed.name,
      description: updatedListed.description,
    });
    resolveStaleBackfill({ channels: [listedArchived], total: 2 });
    await pendingBackfill;

    expect(store.archivedChannels("room-1")).toEqual([updatedListed]);
    expect(store.channel("room-1", listedArchived.id)).toEqual(updatedListed);

    // Update the looked-up older archived channel (not present in archivedByRoom).
    await store.update("room-1", lookedUpArchived.id, {
      name: updatedLookedUp.name,
      description: updatedLookedUp.description,
    });
    expect(store.channel("room-1", lookedUpArchived.id)).toEqual(updatedLookedUp);
    expect(store.archivedChannels("room-1")).toEqual([updatedListed]);

    // Reloading active channels must retain the updated looked-up archived channel.
    await store.load("room-1", true);
    expect(store.channel("room-1", lookedUpArchived.id)).toEqual(updatedLookedUp);
    expect(store.channel("room-1", listedArchived.id)).toEqual(updatedListed);
  });

  it("clears both selected-channel and main-tab caches when the cached channel is deleted or archived", async () => {
    const values = new Map<string, string>();
    vi.stubGlobal("window", {
      localStorage: {
        getItem: (key: string) => values.get(key) ?? null,
        setItem: (key: string, value: string) => values.set(key, value),
        removeItem: (key: string) => void values.delete(key),
      },
    });
    const selectedKey = roomCacheKey("room-1", "selected-channel");
    const mainTabKey = roomCacheKey("room-1", "main-tab");
    const target = channel({ id: "channel-api", isDefault: false });
    const other = channel({ id: "channel-other", isDefault: false });
    const store = useChannelsStore();

    // 1. Deleting the cached channel clears both caches; deleting another channel preserves them.
    store.byRoom[roomCacheKey("room-1", "channels")] = [channel(), target, other];
    store.remember("room-1", target.id);
    values.set(mainTabKey, JSON.stringify("chat"));
    vi.mocked(deleteChannel).mockResolvedValue();

    await store.remove("room-1", other.id);
    expect(values.get(selectedKey)).toBe(JSON.stringify(target.id));
    expect(values.get(mainTabKey)).toBe(JSON.stringify("chat"));

    await store.remove("room-1", target.id);
    expect(values.get(selectedKey)).toBeUndefined();
    expect(values.get(mainTabKey)).toBeUndefined();
    expect(store.preferredChannel("room-1")).toBeUndefined();

    // 2. Archiving the cached channel clears both caches; archiving another channel preserves them.
    store.byRoom[roomCacheKey("room-1", "channels")] = [channel(), target, other];
    store.remember("room-1", target.id);
    values.set(mainTabKey, JSON.stringify("chat"));
    vi.mocked(archiveChannel)
      .mockResolvedValueOnce({ ...other, status: "archived", archivedAt: "2026-12-17T00:00:00Z" })
      .mockResolvedValueOnce({ ...target, status: "archived", archivedAt: "2026-12-17T00:00:00Z" });

    await store.archive("room-1", other.id, other.name);
    expect(values.get(selectedKey)).toBe(JSON.stringify(target.id));
    expect(values.get(mainTabKey)).toBe(JSON.stringify("chat"));

    await store.archive("room-1", target.id, target.name);
    expect(values.get(selectedKey)).toBeUndefined();
    expect(values.get(mainTabKey)).toBeUndefined();
    expect(store.preferredChannel("room-1")).toBeUndefined();

    // 3. Remote deletion or archiving detected during load() clears both caches.
    store.byRoom[roomCacheKey("room-1", "channels")] = [channel(), target];
    store.remember("room-1", target.id);
    values.set(mainTabKey, JSON.stringify("chat"));
    vi.mocked(fetchChannels).mockResolvedValueOnce([channel()]);

    await store.load("room-1", true);
    expect(values.get(selectedKey)).toBeUndefined();
    expect(values.get(mainTabKey)).toBeUndefined();
    expect(store.cachedActiveChannelId("room-1")).toBeUndefined();
  });
});
