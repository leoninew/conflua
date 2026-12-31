import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { ApiClientError } from "@/services/api";
import {
  fetchArchivedChannels,
  fetchChannelMessageHeadsSummary,
  fetchChannels,
  patchChannelReadCursors,
  type Channel,
  type ChannelMessageHead,
} from "@/services/channelApi";
import {
  enableRemoteMode,
  onRemoteRevoked,
  resetRemoteContextForTest,
  selectDesktopPeer,
  selectInstance,
} from "@/services/remoteContext";
import { fetchRooms } from "@/services/roomApi";
import { useChannelsStore } from "@/stores/channels";
import { useRoomsStore } from "@/stores/rooms";
import { useNavigationActivity } from "@/stores/navigationActivity";
import { desktopPeer } from "../fixtures/desktopPeer";
import { roomFixture } from "../fixtures/room";

vi.mock("@/services/channelApi", () => ({
  fetchArchivedChannels: vi.fn(),
  fetchChannelMessageHeadsSummary: vi.fn(),
  fetchChannels: vi.fn(),
  patchChannelReadCursors: vi.fn(),
}));
vi.mock("@/services/roomApi", () => ({ fetchRooms: vi.fn() }));
const head = (
  roomId: string,
  latestSeq: number,
  channelId = "default",
  seenSeq?: number,
): ChannelMessageHead => ({
  roomId,
  channelId,
  latestSeq,
  ...(seenSeq !== undefined ? { seenSeq } : {}),
});
const summary = (heads: ChannelMessageHead[], hasActiveAgents = true) => ({
  heads,
  hasActiveAgents,
});

beforeEach(() => {
  resetRemoteContextForTest();
  vi.mocked(fetchArchivedChannels).mockResolvedValue({ channels: [], total: 0 });
  vi.mocked(patchChannelReadCursors).mockImplementation(async (cursors) => cursors);
  const data = new Map<string, string>();
  vi.stubGlobal("window", {
    localStorage: {
      getItem: (key: string) => data.get(key) ?? null,
      setItem: (key: string, value: string) => data.set(key, value),
      removeItem: (key: string) => void data.delete(key),
    },
  });
  setActivePinia(createPinia());
});
afterEach(() => {
  resetRemoteContextForTest();
  vi.unstubAllGlobals();
  vi.useRealTimers();
  vi.resetAllMocks();
});

it("baselines history once, then tracks each channel independently across reloads", () => {
  const store = useNavigationActivity();
  store.apply([head("one", 7), head("two", 10)]);
  expect(store.unread.size).toBe(0);
  const incoming = [head("one", 11), head("two", 13), head("one", 12, "new")];
  store.apply(incoming);
  store.presented("one", "default", 11);
  expect(store.unread.get("one")).toEqual(new Set(["default", "new"]));
  store.visible = true;
  store.presented("one", "default", 11);
  expect(store.unread.get("one")).toEqual(new Set(["new"]));
  setActivePinia(createPinia());
  const restored = useNavigationActivity();
  restored.apply(incoming);
  expect(restored.unread).toEqual(store.unread);
  restored.apply([head("one", 11), head("two", 10)]);
  expect(restored.unread.size).toBe(0);
});

it("only polls in the foreground and keeps reminders through a refresh failure", async () => {
  vi.useFakeTimers();
  const doc = Object.assign(new EventTarget(), { visibilityState: "visible" });
  vi.stubGlobal("document", doc);
  const fetch = vi.mocked(fetchChannelMessageHeadsSummary);
  useRoomsStore().rooms = [{ ...roomFixture().room, id: "room" }];
  fetch
    .mockResolvedValueOnce(summary([head("room", 0)]))
    .mockResolvedValueOnce(summary([head("room", 3)]))
    .mockRejectedValueOnce(new Error("offline"))
    .mockResolvedValue(summary([head("room", 4)]));
  const store = useNavigationActivity();
  const stop = store.subscribe();
  await vi.advanceTimersByTimeAsync(10000);
  expect(store.unread.has("room")).toBe(true);
  doc.visibilityState = "hidden";
  doc.dispatchEvent(new Event("visibilitychange"));
  await vi.advanceTimersByTimeAsync(15000);
  expect(fetch).toHaveBeenCalledTimes(3);
  doc.visibilityState = "visible";
  doc.dispatchEvent(new Event("visibilitychange"));
  expect(fetch).toHaveBeenCalledTimes(4);
  stop();
});

it("reconciles changed IDs, retries failed loads and leaves unopened rooms lazy", async () => {
  vi.useFakeTimers();
  vi.stubGlobal("document", Object.assign(new EventTarget(), { visibilityState: "visible" }));
  const room = (id: string) => ({ ...roomFixture().room, id });
  const channel = (roomId: string, id: string): Channel => ({
    roomId,
    id,
    name: id,
    description: "",
    workingPath: "",
    isDefault: false,
    status: "active",
    workspaceKind: "existing",
    createdAt: null,
  });
  const rooms = useRoomsStore();
  const channels = useChannelsStore();
  rooms.rooms = [room("kept"), room("gone")];
  vi.mocked(fetchChannels)
    .mockResolvedValueOnce([channel("gone", "default")])
    .mockResolvedValueOnce([channel("kept", "old")]);
  await channels.load("gone");
  await channels.load("kept");
  vi.mocked(fetchChannels)
    .mockClear()
    .mockRejectedValueOnce(new Error("offline"))
    .mockResolvedValue([channel("kept", "new"), { ...channel("kept", "old"), status: "archived" }]);
  vi.mocked(fetchRooms).mockResolvedValue([room("kept"), room("added")]);
  const rows = [head("added", 0), head("kept", 0, "new")];
  vi.mocked(fetchChannelMessageHeadsSummary).mockResolvedValue(summary(rows));
  const activity = useNavigationActivity();
  const stop = activity.subscribe();
  await vi.advanceTimersByTimeAsync(0);
  expect(rooms.rooms.map(({ id }) => id)).toEqual(["kept", "added"]);
  expect(activity.unread.size).toBe(0);
  expect(fetchChannels).toHaveBeenCalledOnce();
  await vi.advanceTimersByTimeAsync(5000);
  expect(channels.activeChannels("kept").map(({ id }) => id)).toEqual(["new"]);
  vi.mocked(fetchChannelMessageHeadsSummary).mockResolvedValue(
    summary([head("kept", 3, "new"), head("added", 2)]),
  );
  await vi.advanceTimersByTimeAsync(10000);
  expect(activity.unread.size).toBe(2);
  expect(fetchRooms).toHaveBeenCalledOnce();
  expect(vi.mocked(fetchChannels).mock.calls.map(([roomId]) => roomId)).toEqual(["kept", "kept"]);
  stop();
});

it("pauses polling when no active agent sessions exist and resumes on wake", async () => {
  vi.useFakeTimers();
  vi.stubGlobal("document", Object.assign(new EventTarget(), { visibilityState: "visible" }));
  useRoomsStore().rooms = [{ ...roomFixture().room, id: "room" }];
  const fetch = vi.mocked(fetchChannelMessageHeadsSummary);
  fetch
    .mockResolvedValueOnce(summary([head("room", 0)], false))
    .mockResolvedValue(summary([head("room", 1)], true));
  const activity = useNavigationActivity();
  const stop = activity.subscribe();
  await vi.advanceTimersByTimeAsync(0);
  expect(fetch).toHaveBeenCalledTimes(1);

  await vi.advanceTimersByTimeAsync(20000);
  expect(fetch).toHaveBeenCalledTimes(1);

  activity.wake();
  await vi.advanceTimersByTimeAsync(0);
  expect(fetch).toHaveBeenCalledTimes(2);
  expect(activity.unread.has("room")).toBe(true);

  await vi.advanceTimersByTimeAsync(5000);
  expect(fetch).toHaveBeenCalledTimes(3);
  stop();
});

it("reuses the in-flight message heads request on a route wake", async () => {
  vi.useFakeTimers();
  vi.stubGlobal("document", Object.assign(new EventTarget(), { visibilityState: "visible" }));
  const fetch = vi.mocked(fetchChannelMessageHeadsSummary).mockResolvedValue(summary([], false));
  const activity = useNavigationActivity();
  const stop = activity.subscribe();

  activity.wake({ minIntervalMs: 2000 });
  await vi.advanceTimersByTimeAsync(0);
  expect(fetch).toHaveBeenCalledOnce();
  stop();
});

it("skips route wakes until 2 seconds after a successful response", async () => {
  vi.useFakeTimers();
  vi.stubGlobal("document", Object.assign(new EventTarget(), { visibilityState: "visible" }));
  const fetch = vi.mocked(fetchChannelMessageHeadsSummary).mockResolvedValue(summary([], false));
  const activity = useNavigationActivity();
  const stop = activity.subscribe();
  await vi.advanceTimersByTimeAsync(0);

  await vi.advanceTimersByTimeAsync(1999);
  activity.wake({ minIntervalMs: 2000 });
  expect(fetch).toHaveBeenCalledOnce();

  await vi.advanceTimersByTimeAsync(1);
  activity.wake({ minIntervalMs: 2000 });
  expect(fetch).toHaveBeenCalledTimes(2);
  stop();
});

it("refreshes immediately on an explicit wake inside the route cooldown", async () => {
  vi.useFakeTimers();
  vi.stubGlobal("document", Object.assign(new EventTarget(), { visibilityState: "visible" }));
  const fetch = vi.mocked(fetchChannelMessageHeadsSummary).mockResolvedValue(summary([], false));
  const activity = useNavigationActivity();
  const stop = activity.subscribe();
  await vi.advanceTimersByTimeAsync(0);

  activity.wake();
  expect(fetch).toHaveBeenCalledTimes(2);
  stop();
});

it("backs off to 30 seconds, then resets on changed heads or explicit wake", async () => {
  vi.useFakeTimers();
  vi.stubGlobal("document", Object.assign(new EventTarget(), { visibilityState: "visible" }));
  useRoomsStore().rooms = [{ ...roomFixture().room, id: "room" }];
  const fetch = vi
    .mocked(fetchChannelMessageHeadsSummary)
    .mockResolvedValue(summary([head("room", 1)]));
  const activity = useNavigationActivity();
  const stop = activity.subscribe();
  async function expectNextAfter(delay: number) {
    const previous = fetch.mock.calls.length;
    await vi.advanceTimersByTimeAsync(delay - 1);
    expect(fetch).toHaveBeenCalledTimes(previous);
    await vi.advanceTimersByTimeAsync(1);
    expect(fetch).toHaveBeenCalledTimes(previous + 1);
  }
  for (const delay of [5000, 10000, 20000, 30000, 30000]) {
    await expectNextAfter(delay);
  }
  fetch.mockResolvedValue(summary([head("room", 2)]));
  await expectNextAfter(30000);
  expect(activity.unread.has("room")).toBe(true);
  await expectNextAfter(5000);
  const previous = fetch.mock.calls.length;
  activity.wake();
  expect(fetch).toHaveBeenCalledTimes(previous + 1);
  await expectNextAfter(5000);
  for (const delay of [10000, 20000, 30000]) {
    await expectNextAfter(delay);
  }
  fetch.mockRejectedValueOnce(new Error("offline"));
  activity.wake();
  await expectNextAfter(5000);
  stop();
});

it("isolates initialized baseline and unread dots across remote instances after reset()", () => {
  enableRemoteMode("pc-home-01");
  const activity = useNavigationActivity();
  activity.apply([head("shared-room", 5)]);
  expect(activity.unread.size).toBe(0);

  activity.apply([head("shared-room", 9)]);
  expect(activity.unread.get("shared-room")).toEqual(new Set(["default"]));

  selectInstance("pc-work-02");
  activity.reset();

  // First snapshot on pc-work-02 must re-baseline instead of inheriting pc-home-01 initialized flag
  activity.apply([head("shared-room", 12)]);
  expect(activity.unread.size).toBe(0);

  activity.apply([head("shared-room", 15)]);
  expect(activity.unread.get("shared-room")).toEqual(new Set(["default"]));
});

it("halts polling immediately on grant_revoked while keeping polling on device_offline", async () => {
  vi.useFakeTimers();
  vi.stubGlobal("document", Object.assign(new EventTarget(), { visibilityState: "visible" }));
  enableRemoteMode("pc-home-01");
  useRoomsStore().rooms = [{ ...roomFixture().room, id: "room" }];
  const revoked: string[] = [];
  const unsubscribe = onRemoteRevoked((code) => revoked.push(code));

  const fetch = vi.mocked(fetchChannelMessageHeadsSummary);
  fetch
    .mockResolvedValueOnce(summary([head("room", 1)], true))
    .mockRejectedValueOnce(
      new ApiClientError("Offline", "http_error", { status: 503, code: "device_offline" }),
    )
    .mockRejectedValueOnce(
      new ApiClientError("Revoked", "http_error", { status: 401, code: "grant_revoked" }),
    );

  const activity = useNavigationActivity();
  const stop = activity.subscribe();
  await vi.advanceTimersByTimeAsync(0);
  expect(fetch).toHaveBeenCalledTimes(1);

  await vi.advanceTimersByTimeAsync(5000);
  expect(fetch).toHaveBeenCalledTimes(2);
  expect(revoked).toEqual([]);

  await vi.advanceTimersByTimeAsync(5000);
  expect(fetch).toHaveBeenCalledTimes(3);
  expect(revoked).toEqual(["grant_revoked"]);

  await vi.advanceTimersByTimeAsync(30000);
  expect(fetch).toHaveBeenCalledTimes(3);

  stop();
  unsubscribe();
});

it("increments generation on reset() so callers can re-subscribe and keep polling active", async () => {
  vi.useFakeTimers();
  vi.stubGlobal("document", Object.assign(new EventTarget(), { visibilityState: "visible" }));
  useRoomsStore().rooms = [{ ...roomFixture().room, id: "room" }];
  const fetch = vi.mocked(fetchChannelMessageHeadsSummary);
  fetch
    .mockResolvedValueOnce(summary([head("room", 1)], true))
    .mockResolvedValueOnce(summary([head("room", 2)], true))
    .mockResolvedValue(summary([head("room", 3)], true));

  const activity = useNavigationActivity();
  expect(activity.generation).toBe(0);

  const stopFirst = activity.subscribe();
  await vi.advanceTimersByTimeAsync(0);
  expect(fetch).toHaveBeenCalledTimes(1);
  expect(activity.visible).toBe(true);

  activity.reset();
  expect(activity.generation).toBe(1);
  expect(activity.visible).toBe(false);
  stopFirst();

  // Re-subscribing after reset restores foreground visibility, polling, and unread tracking.
  const stopSecond = activity.subscribe();
  await vi.advanceTimersByTimeAsync(0);
  expect(activity.visible).toBe(true);
  expect(fetch).toHaveBeenCalledTimes(2);
  expect(activity.unread.get("room")).toEqual(new Set(["default"]));

  await vi.advanceTimersByTimeAsync(5000);
  expect(fetch).toHaveBeenCalledTimes(3);

  activity.presented("room", "default", 3);
  expect(activity.unread.size).toBe(0);
  stopSecond();
});

it("syncs server seenSeq, clears dots from other devices, and debounces presented updates", async () => {
  vi.useFakeTimers();
  const patch = vi.mocked(patchChannelReadCursors);
  const store = useNavigationActivity();

  // Empty rows do not lock mode into legacy fallback
  store.apply([]);
  store.apply([head("r1", 10, "c1", 6), head("r1", 8, "c2", 4), head("r2", 5, "c1", 5)]);
  expect(store.unread.get("r1")).toEqual(new Set(["c1", "c2"]));
  expect(store.unread.has("r2")).toBe(false);

  // Another device reads r1/c2 -> next apply automatically clears its dot
  store.apply([head("r1", 10, "c1", 6), head("r1", 8, "c2", 8), head("r2", 5, "c1", 5)]);
  expect(store.unread.get("r1")).toEqual(new Set(["c1"]));

  // Hidden presented is ignored; visible presented optimistically clears and coalesces within 250ms
  store.presented("r1", "c1", 10);
  expect(store.unread.get("r1")).toEqual(new Set(["c1"]));
  expect(patch).not.toHaveBeenCalled();

  store.visible = true;
  store.presented("r1", "c1", 8);
  expect(store.unread.get("r1")).toEqual(new Set(["c1"]));
  await vi.advanceTimersByTimeAsync(150);
  store.presented("r1", "c1", 10);
  expect(store.unread.size).toBe(0);
  expect(patch).not.toHaveBeenCalled();

  await vi.advanceTimersByTimeAsync(249);
  expect(patch).not.toHaveBeenCalled();
  await vi.advanceTimersByTimeAsync(1);
  expect(patch).toHaveBeenCalledTimes(1);
  expect(patch).toHaveBeenCalledWith([{ roomId: "r1", channelId: "c1", seenSeq: 10 }]);
});

it("flushes markChannelRead, markRoomRead, and markAllRead immediately in server-synced mode", async () => {
  vi.useFakeTimers();
  const patch = vi.mocked(patchChannelReadCursors);
  const store = useNavigationActivity();

  store.apply([
    head("r1", 10, "c1", 5),
    head("r1", 7, "c2", 2),
    head("r2", 4, "c1", 4),
    head("r2", 9, "c2", 3),
    head("r3", 6, "c1", 1),
  ]);
  expect(store.unread.get("r1")).toEqual(new Set(["c1", "c2"]));
  expect(store.unread.get("r2")).toEqual(new Set(["c2"]));
  expect(store.unread.get("r3")).toEqual(new Set(["c1"]));

  store.markChannelRead("r1", "c1");
  expect(store.unread.get("r1")).toEqual(new Set(["c2"]));
  await Promise.resolve();
  expect(patch).toHaveBeenNthCalledWith(1, [{ roomId: "r1", channelId: "c1", seenSeq: 10 }]);

  // Already read channel is a no-op
  store.markChannelRead("r1", "c1");
  await Promise.resolve();
  expect(patch).toHaveBeenCalledTimes(1);

  store.markRoomRead("r2");
  expect(store.unread.has("r2")).toBe(false);
  await Promise.resolve();
  expect(patch).toHaveBeenNthCalledWith(2, [{ roomId: "r2", channelId: "c2", seenSeq: 9 }]);

  store.markAllRead();
  expect(store.unread.size).toBe(0);
  await Promise.resolve();
  expect(patch).toHaveBeenNthCalledWith(3, [
    { roomId: "r1", channelId: "c2", seenSeq: 7 },
    { roomId: "r3", channelId: "c1", seenSeq: 6 },
  ]);
});

it("retains failed cursor updates without clobbering newer cursors and stops on revocation or reset()", async () => {
  vi.useFakeTimers();
  enableRemoteMode("pc-home-01");
  const patch = vi.mocked(patchChannelReadCursors);
  const store = useNavigationActivity();
  store.visible = true;

  store.apply([head("r1", 10, "c1", 2), head("r2", 8, "c1", 1)]);

  let rejectFirst!: (reason: unknown) => void;
  patch.mockImplementationOnce(
    () =>
      new Promise((_resolve, reject) => {
        rejectFirst = reject;
      }),
  );

  // First flush fails while a newer cursor for r1/c1 arrives in the meantime
  store.presented("r1", "c1", 5);
  await vi.advanceTimersByTimeAsync(250);
  expect(patch).toHaveBeenCalledTimes(1);
  expect(patch).toHaveBeenNthCalledWith(1, [{ roomId: "r1", channelId: "c1", seenSeq: 5 }]);

  store.presented("r1", "c1", 9);
  rejectFirst(new Error("network down"));
  await Promise.resolve();
  await Promise.resolve();

  // Subsequent apply with stale server seenSeq=2 retries with newer seq=9 (not clobbered by failed 5)
  patch.mockResolvedValueOnce([{ roomId: "r1", channelId: "c1", seenSeq: 9 }]);
  store.apply([head("r1", 10, "c1", 2), head("r2", 8, "c1", 1)]);
  await vi.advanceTimersByTimeAsync(250);
  expect(patch).toHaveBeenNthCalledWith(2, [{ roomId: "r1", channelId: "c1", seenSeq: 9 }]);

  // reset() cancels debounced pending updates and never leaks them across devices
  store.presented("r2", "c1", 8);
  store.reset();
  await vi.advanceTimersByTimeAsync(500);
  expect(patch).toHaveBeenCalledTimes(2);

  // Revocation error during PATCH triggers notifyRemoteRevoked and clears pending work
  const revoked: string[] = [];
  const unsubscribe = onRemoteRevoked((code) => revoked.push(code));
  store.apply([head("r2", 8, "c1", 1)]);
  patch.mockRejectedValueOnce(
    new ApiClientError("Revoked", "http_error", { status: 401, code: "grant_revoked" }),
  );
  store.markRoomRead("r2");
  await Promise.resolve();
  await Promise.resolve();
  expect(revoked).toEqual(["grant_revoked"]);
  unsubscribe();
});

it("shares localStorage read cursors across LAN and Gate Desktop Peers with the same serverDeviceId in legacy fallback mode", () => {
  const lanPeer = desktopPeer({ targetId: "lan-1", mode: "lan", serverDeviceId: "studio-pc" });
  const gatePeer = desktopPeer({ targetId: "gate-1", mode: "gate", serverDeviceId: "studio-pc" });
  const otherPeer = desktopPeer({ targetId: "lan-2", mode: "lan", serverDeviceId: "office-pc" });
  const patch = vi.mocked(patchChannelReadCursors);

  selectDesktopPeer(lanPeer);
  const store = useNavigationActivity();
  store.apply([head("room-1", 5, "c1"), head("room-1", 3, "c2")]);
  expect(store.unread.size).toBe(0);

  store.apply([head("room-1", 9, "c1"), head("room-1", 6, "c2")]);
  expect(store.unread.get("room-1")).toEqual(new Set(["c1", "c2"]));

  store.markChannelRead("room-1", "c1");
  expect(store.unread.get("room-1")).toEqual(new Set(["c2"]));
  expect(patch).not.toHaveBeenCalled();

  // Switch to Gate peer for the SAME serverDeviceId -> inherits seen-seq for c1 and unread for c2
  selectDesktopPeer(gatePeer);
  store.reset();
  store.apply([head("room-1", 9, "c1"), head("room-1", 6, "c2")]);
  expect(store.unread.get("room-1")).toEqual(new Set(["c2"]));

  store.markAllRead();
  expect(store.unread.size).toBe(0);
  expect(patch).not.toHaveBeenCalled();

  // Switch back to LAN peer -> still read
  selectDesktopPeer(lanPeer);
  store.reset();
  store.apply([head("room-1", 9, "c1"), head("room-1", 6, "c2")]);
  expect(store.unread.size).toBe(0);

  // Switch to a different serverDeviceId -> isolated baseline
  selectDesktopPeer(otherPeer);
  store.reset();
  store.apply([head("room-1", 12, "c1")]);
  expect(store.unread.size).toBe(0);
  store.apply([head("room-1", 15, "c1")]);
  expect(store.unread.get("room-1")).toEqual(new Set(["c1"]));
});

it("buffers presented() before first apply() without leaking stale localStorage into server mode", async () => {
  vi.useFakeTimers();
  window.localStorage.setItem("conflua:room:r1:channel:c1:seen-seq", "99");
  const patch = vi.mocked(patchChannelReadCursors);
  const store = useNavigationActivity();
  store.visible = true;

  // Timeline renders before first /api/channel/message-heads arrives
  store.presented("r1", "c1", 10);
  expect(patch).not.toHaveBeenCalled();

  // First server response arrives with seenSeq=4, latestSeq=12 -> stale 99 must not mask seq 12
  store.apply([head("r1", 12, "c1", 4)]);
  expect(store.unread.get("r1")).toEqual(new Set(["c1"]));

  // Buffered presented seq=10 flushes to server after debounce
  await vi.advanceTimersByTimeAsync(250);
  expect(patch).toHaveBeenCalledTimes(1);
  expect(patch).toHaveBeenCalledWith([{ roomId: "r1", channelId: "c1", seenSeq: 10 }]);
});

it("ignores active channel seenSeq advancement in poll stability check so polling backs off past 5s", async () => {
  vi.useFakeTimers();
  vi.stubGlobal("document", Object.assign(new EventTarget(), { visibilityState: "visible" }));
  useRoomsStore().rooms = [{ ...roomFixture().room, id: "r1" }];
  const fetch = vi.mocked(fetchChannelMessageHeadsSummary);
  fetch
    .mockResolvedValueOnce(summary([head("r1", 10, "c1", 6), head("r1", 4, "c2", 4)], true))
    .mockResolvedValueOnce(summary([head("r1", 10, "c1", 10), head("r1", 4, "c2", 4)], true))
    .mockResolvedValue(summary([head("r1", 10, "c1", 10), head("r1", 4, "c2", 4)], true));

  const activity = useNavigationActivity();
  const stop = activity.subscribe();
  await vi.advanceTimersByTimeAsync(0);
  expect(fetch).toHaveBeenCalledTimes(1);

  // User reads active channel r1/c1 -> advances seenSeq on server
  activity.presented("r1", "c1", 10);

  // First poll at 5s sees active channel seenSeq advance from 6 -> 10 with same latestSeq
  await vi.advanceTimersByTimeAsync(5000);
  expect(fetch).toHaveBeenCalledTimes(2);

  // Poll interval backs off to 10s (does NOT lock at 5s!)
  await vi.advanceTimersByTimeAsync(9999);
  expect(fetch).toHaveBeenCalledTimes(2);
  await vi.advanceTimersByTimeAsync(1);
  expect(fetch).toHaveBeenCalledTimes(3);

  // Next poll backs off to 20s
  await vi.advanceTimersByTimeAsync(19999);
  expect(fetch).toHaveBeenCalledTimes(3);
  await vi.advanceTimersByTimeAsync(1);
  expect(fetch).toHaveBeenCalledTimes(4);

  stop();
});

class FakeBroadcastChannel {
  static channels = new Map<string, Set<FakeBroadcastChannel>>();
  onmessage: ((event: MessageEvent) => void) | null = null;
  closed = false;

  constructor(readonly name: string) {
    const group = FakeBroadcastChannel.channels.get(name) ?? new Set();
    group.add(this);
    FakeBroadcastChannel.channels.set(name, group);
  }

  postMessage(data: unknown): void {
    if (this.closed) {
      return;
    }
    const group = FakeBroadcastChannel.channels.get(this.name);
    if (!group) {
      return;
    }
    const cloned = structuredClone(data);
    for (const peer of [...group]) {
      if (peer !== this && !peer.closed) {
        peer.onmessage?.({ data: cloned } as MessageEvent);
      }
    }
  }

  close(): void {
    this.closed = true;
    FakeBroadcastChannel.channels.get(this.name)?.delete(this);
  }
}

it("elects a single BroadcastChannel leader across tabs, broadcasts heads & seenSeq, handles failover >6s, and isolates remote targets", async () => {
  vi.useFakeTimers();
  FakeBroadcastChannel.channels.clear();
  vi.stubGlobal("window", {
    BroadcastChannel: FakeBroadcastChannel,
    location: { origin: "https://conflua.example" },
    localStorage: {
      getItem: () => null,
      setItem: () => {},
      removeItem: () => {},
    },
  });
  const doc = Object.assign(new EventTarget(), { visibilityState: "visible" });
  vi.stubGlobal("document", doc);

  const fetch = vi.mocked(fetchChannelMessageHeadsSummary);
  fetch
    .mockResolvedValueOnce(summary([head("r1", 5, "c1", 2)], true))
    .mockResolvedValueOnce(summary([head("r1", 7, "c1", 2)], true))
    .mockResolvedValue(summary([head("r1", 9, "c1", 2)], true));

  // Tab A (Pinia 1) boots and becomes Leader after 50ms probe
  const piniaA = createPinia();
  setActivePinia(piniaA);
  useRoomsStore(piniaA).rooms = [{ ...roomFixture().room, id: "r1" }];
  const tabA = useNavigationActivity(piniaA);
  const stopA = tabA.subscribe();
  await vi.advanceTimersByTimeAsync(50);
  expect(fetch).toHaveBeenCalledTimes(1);
  expect(tabA.unread.get("r1")).toEqual(new Set(["c1"]));

  // Tab B (Pinia 2, same origin & target) joins -> receives Leader heartbeat + heads, becomes Follower with 0 HTTP fetches
  const piniaB = createPinia();
  setActivePinia(piniaB);
  useRoomsStore(piniaB).rooms = [{ ...roomFixture().room, id: "r1" }];
  const tabB = useNavigationActivity(piniaB);
  const stopB = tabB.subscribe();
  await vi.advanceTimersByTimeAsync(100);
  expect(fetch).toHaveBeenCalledTimes(1);
  expect(tabB.unread.get("r1")).toEqual(new Set(["c1"]));

  // Next poll at 5s runs ONLY on Leader Tab A and broadcasts latest heads (seq 7) to Follower Tab B
  await vi.advanceTimersByTimeAsync(4900);
  expect(fetch).toHaveBeenCalledTimes(2);
  expect(tabB.unread.get("r1")).toEqual(new Set(["c1"]));

  // Follower Tab B calls presented() -> broadcasts seenSeq=7 to Tab A so both tabs clear unread dot immediately
  tabB.presented("r1", "c1", 7);
  expect(tabB.unread.size).toBe(0);
  expect(tabA.unread.size).toBe(0);

  // Tab C on a DIFFERENT remote target (pc-work-02) is isolated and elects its own Leader
  enableRemoteMode("pc-work-02");
  const piniaC = createPinia();
  setActivePinia(piniaC);
  useRoomsStore(piniaC).rooms = [{ ...roomFixture().room, id: "r1" }];
  const tabC = useNavigationActivity(piniaC);
  const stopC = tabC.subscribe();
  await vi.advanceTimersByTimeAsync(50);
  expect(fetch).toHaveBeenCalledTimes(3);
  expect(tabC.unread.get("r1")).toEqual(new Set(["c1"]));
  // Tab C reading does NOT leak to Tab A/B
  tabC.presented("r1", "c1", 9);
  expect(tabC.unread.size).toBe(0);
  stopC();
  resetRemoteContextForTest();

  // Simulate Tab A crashing silently (close its BroadcastChannel without resigning)
  const allChannels = [...(FakeBroadcastChannel.channels.get("conflua-nav-activity") ?? [])];
  allChannels[0]?.close();
  const callsBeforeCrash = fetch.mock.calls.length;

  // Before 6s lease expires, Tab B stays Follower; after >6s lease expires, Tab B takes over and polls!
  await vi.advanceTimersByTimeAsync(3500);
  const callsMidLease = fetch.mock.calls.length;
  // Advance past 6s lease timeout so Tab B assumes leadership
  await vi.advanceTimersByTimeAsync(4000);
  expect(fetch.mock.calls.length).toBeGreaterThan(Math.max(callsBeforeCrash, callsMidLease));

  stopA();
  stopB();
  FakeBroadcastChannel.channels.clear();
});
