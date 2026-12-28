import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { ApiClientError } from "@/services/api";
import {
  fetchArchivedChannels,
  fetchChannelMessageHeadsSummary,
  fetchChannels,
  type Channel,
} from "@/services/channelApi";
import {
  enableRemoteMode,
  onRemoteRevoked,
  resetRemoteContextForTest,
  selectInstance,
} from "@/services/remoteContext";
import { fetchRooms } from "@/services/roomApi";
import { useChannelsStore } from "@/stores/channels";
import { useRoomsStore } from "@/stores/rooms";
import { useNavigationActivity } from "@/stores/navigationActivity";
import { roomFixture } from "../fixtures/room";

vi.mock("@/services/channelApi", () => ({
  fetchArchivedChannels: vi.fn(),
  fetchChannelMessageHeadsSummary: vi.fn(),
  fetchChannels: vi.fn(),
}));
vi.mock("@/services/roomApi", () => ({ fetchRooms: vi.fn() }));
const head = (roomId: string, latestSeq: number, channelId = "default") => ({
  roomId,
  channelId,
  latestSeq,
});
const summary = (heads: ReturnType<typeof head>[], hasActiveAgents = true) => ({
  heads,
  hasActiveAgents,
});

beforeEach(() => {
  resetRemoteContextForTest();
  vi.mocked(fetchArchivedChannels).mockResolvedValue({ channels: [], total: 0 });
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
