import { effectScope, type EffectScope } from "vue";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  DEFAULT_MOBILE_PROJECT_SORT,
  isCustomMobileProjectSort,
  parseMobileProjectSortPreference,
  sortProjects,
  useMobileProjectSort,
} from "@/domains/room/mobileProjectSort";
import { filterProjects } from "@/domains/room/projectDisplay";
import { appCacheKey } from "@/services/cacheKeys";
import {
  enableRemoteMode,
  resetRemoteContextForTest,
  selectDesktopPeer,
  selectInstance,
} from "@/services/remoteContext";
import type { Room } from "@/services/roomApi";
import { desktopPeer } from "../../fixtures/desktopPeer";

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

function makeRoom(
  id: string,
  name: string,
  path = `/workspace/${id}`,
  createdAt?: string | null,
): Room {
  return {
    id,
    name,
    workspacePath: path,
    rawWorkspacePath: path,
    description: "",
    ...(createdAt !== undefined ? { createdAt } : {}),
  };
}

describe("mobileProjectSort", () => {
  it("normalizes persisted sort preferences and falls back safely for invalid shapes", () => {
    expect(parseMobileProjectSortPreference({ mode: "name-asc", unreadFirst: true })).toEqual({
      mode: "name-asc",
      unreadFirst: true,
    });
    expect(parseMobileProjectSortPreference({ mode: "name-desc" })).toEqual({
      mode: "name-desc",
      unreadFirst: false,
    });
    expect(parseMobileProjectSortPreference({ mode: "created-asc", unreadFirst: true })).toEqual({
      mode: "created-asc",
      unreadFirst: true,
    });
    expect(parseMobileProjectSortPreference({ mode: "created-desc" })).toEqual({
      mode: "created-desc",
      unreadFirst: false,
    });
    expect(parseMobileProjectSortPreference({ mode: "recent", unreadFirst: true })).toEqual({
      mode: "default",
      unreadFirst: true,
    });
    expect(parseMobileProjectSortPreference({ mode: "name-asc", unreadFirst: "yes" })).toEqual({
      mode: "name-asc",
      unreadFirst: false,
    });
    expect(parseMobileProjectSortPreference(null)).toEqual(DEFAULT_MOBILE_PROJECT_SORT);
    expect(parseMobileProjectSortPreference(["name-asc"])).toEqual(DEFAULT_MOBILE_PROJECT_SORT);
    expect(parseMobileProjectSortPreference("name-asc")).toEqual(DEFAULT_MOBILE_PROJECT_SORT);

    expect(isCustomMobileProjectSort(DEFAULT_MOBILE_PROJECT_SORT)).toBe(false);
    expect(isCustomMobileProjectSort({ mode: "name-asc", unreadFirst: false })).toBe(true);
    expect(isCustomMobileProjectSort({ mode: "created-asc", unreadFirst: false })).toBe(true);
    expect(isCustomMobileProjectSort({ mode: "created-desc", unreadFirst: false })).toBe(true);
    expect(isCustomMobileProjectSort({ mode: "default", unreadFirst: true })).toBe(true);
  });

  it("keeps original order in default mode without mutating the input array", () => {
    const rooms = [makeRoom("r1", "Zebra"), makeRoom("r2", "Alpha"), makeRoom("r3", "Middle")];
    const snapshot = [...rooms];

    const sorted = sortProjects(rooms, DEFAULT_MOBILE_PROJECT_SORT, { locale: "en" });

    expect(sorted).toEqual(snapshot);
    expect(sorted).not.toBe(rooms);
    expect(rooms).toEqual(snapshot);
  });

  it("sorts English and numeric names naturally in ascending and descending order", () => {
    const rooms = [
      makeRoom("r1", "app-10"),
      makeRoom("r2", "Beta"),
      makeRoom("r3", "app-2"),
      makeRoom("r4", "alpha"),
    ];

    expect(
      sortProjects(rooms, { mode: "name-asc", unreadFirst: false }, { locale: "en" }).map(
        (room) => room.name,
      ),
    ).toEqual(["alpha", "app-2", "app-10", "Beta"]);

    expect(
      sortProjects(rooms, { mode: "name-desc", unreadFirst: false }, { locale: "en" }).map(
        (room) => room.name,
      ),
    ).toEqual(["Beta", "app-10", "app-2", "alpha"]);
  });

  it("sorts Chinese names by pinyin with natural numbers under zh-CN locale", () => {
    const rooms = [
      makeRoom("r1", "项目10"),
      makeRoom("r2", "测试"),
      makeRoom("r3", "项目2"),
      makeRoom("r4", "部署"),
    ];

    expect(
      sortProjects(rooms, { mode: "name-asc", unreadFirst: false }, { locale: "zh-CN" }).map(
        (room) => room.name,
      ),
    ).toEqual(["部署", "测试", "项目2", "项目10"]);

    expect(
      sortProjects(rooms, { mode: "name-desc", unreadFirst: false }, { locale: "zh-CN" }).map(
        (room) => room.name,
      ),
    ).toEqual(["项目10", "项目2", "测试", "部署"]);
  });

  it("preserves original relative order when names compare equal", () => {
    const rooms = [makeRoom("r1", "Conflua"), makeRoom("r2", "conflua"), makeRoom("r3", "CONFLUA")];

    expect(
      sortProjects(rooms, { mode: "name-asc", unreadFirst: false }, { locale: "en" }).map(
        (room) => room.id,
      ),
    ).toEqual(["r1", "r2", "r3"]);

    expect(
      sortProjects(rooms, { mode: "name-desc", unreadFirst: false }, { locale: "en" }).map(
        (room) => room.id,
      ),
    ).toEqual(["r1", "r2", "r3"]);
  });

  it("prioritizes unread projects while keeping the chosen sort within each group and after search", () => {
    const rooms = [
      makeRoom("r1", "Charlie", "/work/app-charlie"),
      makeRoom("r2", "Alpha", "/work/app-alpha"),
      makeRoom("r3", "Delta", "/work/app-delta"),
      makeRoom("r4", "Bravo", "/work/other-bravo"),
    ];
    const unread = new Set(["r3", "r4"]);
    const hasActivity = (roomId: string) => unread.has(roomId);

    // Unread first + default order
    expect(
      sortProjects(
        rooms,
        { mode: "default", unreadFirst: true },
        { locale: "en", hasActivity },
      ).map((room) => room.id),
    ).toEqual(["r3", "r4", "r1", "r2"]);

    // Unread first + A -> Z
    expect(
      sortProjects(
        rooms,
        { mode: "name-asc", unreadFirst: true },
        { locale: "en", hasActivity },
      ).map((room) => room.id),
    ).toEqual(["r4", "r3", "r2", "r1"]);

    // Unread first + Z -> A
    expect(
      sortProjects(
        rooms,
        { mode: "name-desc", unreadFirst: true },
        { locale: "en", hasActivity },
      ).map((room) => room.id),
    ).toEqual(["r3", "r4", "r1", "r2"]);

    // Composed with search filter
    const filtered = filterProjects(rooms, "app-");
    expect(
      sortProjects(
        filtered,
        { mode: "name-asc", unreadFirst: true },
        { locale: "en", hasActivity },
      ).map((room) => room.id),
    ).toEqual(["r3", "r2", "r1"]);
  });

  it("sorts by createdAt ascending and descending with unread priority and TSID/index fallback", () => {
    const rooms = [
      makeRoom("r1", "Middle", "/work/mid", "2026-06-15T10:00:00Z"),
      makeRoom("r2", "Newest", "/work/new", "2026-12-01T08:00:00Z"),
      makeRoom("r3", "Oldest", "/work/old", "2026-01-05T12:00:00Z"),
      makeRoom("r4", "SameAsMiddle", "/work/mid2", "2026-06-15T10:00:00Z"),
    ];

    expect(
      sortProjects(rooms, { mode: "created-asc", unreadFirst: false }).map((room) => room.id),
    ).toEqual(["r3", "r1", "r4", "r2"]);

    expect(
      sortProjects(rooms, { mode: "created-desc", unreadFirst: false }).map((room) => room.id),
    ).toEqual(["r2", "r1", "r4", "r3"]);

    const unread = new Set(["r3", "r2"]);
    const hasActivity = (roomId: string) => unread.has(roomId);
    expect(
      sortProjects(rooms, { mode: "created-desc", unreadFirst: true }, { hasActivity }).map(
        (room) => room.id,
      ),
    ).toEqual(["r2", "r3", "r1", "r4"]);

    // Legacy server without createdAt falls back to chronological TSID order
    const tsidRooms = [
      makeRoom("0M00000000020", "Second"),
      makeRoom("0M00000000030", "Third"),
      makeRoom("0M00000000010", "First"),
    ];
    expect(
      sortProjects(tsidRooms, { mode: "created-asc", unreadFirst: false }).map((room) => room.name),
    ).toEqual(["First", "Second", "Third"]);
    expect(
      sortProjects(tsidRooms, { mode: "created-desc", unreadFirst: false }).map(
        (room) => room.name,
      ),
    ).toEqual(["Third", "Second", "First"]);
  });
});

describe("useMobileProjectSort", () => {
  let local: Storage;
  let scope: EffectScope;

  beforeEach(() => {
    resetRemoteContextForTest();
    local = memoryStorage();
    vi.stubGlobal("window", { localStorage: local });
    scope = effectScope();
  });

  afterEach(() => {
    scope.stop();
    resetRemoteContextForTest();
    vi.unstubAllGlobals();
  });

  it("persists sort preference independently of rooms-order and recovers from corrupt values", () => {
    local.setItem(appCacheKey("rooms-order"), JSON.stringify(["r3", "r1", "r2"]));
    local.setItem(appCacheKey("mobile-projects-sort"), "{bad-json");

    const state = scope.run(() => useMobileProjectSort())!;
    expect(state.sortPreference.value).toEqual(DEFAULT_MOBILE_PROJECT_SORT);
    expect(state.isCustomSort.value).toBe(false);

    state.setSortMode("name-asc");
    state.toggleUnreadFirst();
    expect(state.sortPreference.value).toEqual({ mode: "name-asc", unreadFirst: true });
    expect(state.isCustomSort.value).toBe(true);
    expect(local.getItem(appCacheKey("rooms-order"))).toBe(JSON.stringify(["r3", "r1", "r2"]));

    const reopened = scope.run(() => useMobileProjectSort())!;
    expect(reopened.sortPreference.value).toEqual({ mode: "name-asc", unreadFirst: true });
  });

  it("isolates sort preference across local, desktop peers, and Gate instances", () => {
    const state = scope.run(() => useMobileProjectSort())!;

    // Local scope
    state.setSortMode("name-desc");
    expect(state.sortPreference.value).toEqual({ mode: "name-desc", unreadFirst: false });

    // Switch to peer A
    selectDesktopPeer(desktopPeer({ targetId: "peer-a" }));
    expect(state.sortPreference.value).toEqual(DEFAULT_MOBILE_PROJECT_SORT);
    state.setUnreadFirst(true);
    expect(state.sortPreference.value).toEqual({ mode: "default", unreadFirst: true });

    // Back to local -> restores name-desc
    selectDesktopPeer(undefined);
    expect(state.sortPreference.value).toEqual({ mode: "name-desc", unreadFirst: false });

    // Gate multi-instance isolation
    resetRemoteContextForTest();
    enableRemoteMode("pc-home-01");
    expect(state.sortPreference.value).toEqual(DEFAULT_MOBILE_PROJECT_SORT);
    state.setSortMode("name-asc");

    selectInstance("pc-work-02");
    expect(state.sortPreference.value).toEqual(DEFAULT_MOBILE_PROJECT_SORT);
    state.setSortMode("name-desc");

    selectInstance("pc-home-01");
    expect(state.sortPreference.value).toEqual({ mode: "name-asc", unreadFirst: false });
  });
});
