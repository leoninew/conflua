import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  appCacheKey,
  channelCacheKey,
  clientCacheKey,
  remoteCacheKey,
  roomCacheKey,
} from "@/services/cacheKeys";
import { removeDeviceCacheStorage } from "@/services/cacheStorage";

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

describe("cacheStorage", () => {
  let local: Storage;
  let session: Storage;

  beforeEach(() => {
    local = memoryStorage();
    session = memoryStorage();
    vi.stubGlobal("window", {
      localStorage: local,
      sessionStorage: session,
    });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("removes all localStorage and sessionStorage keys for a target Gate instance without touching other scopes", () => {
    const targetScope = { kind: "instance", id: "pc-home-01" } as const;
    const otherScope = { kind: "instance", id: "pc-work-02" } as const;

    const targetSelectedRoom = appCacheKey("selected-room", targetScope);
    const targetRoomOrder = appCacheKey("rooms-order", targetScope);
    const targetMobileSort = appCacheKey("mobile-projects-sort", targetScope);
    const targetDraft = channelCacheKey("r1", "c1", "draft", targetScope);
    const otherSelectedRoom = appCacheKey("selected-room", otherScope);
    const otherMobileSort = appCacheKey("mobile-projects-sort", otherScope);
    const localSelectedRoom = appCacheKey("selected-room", { kind: "local" });
    const clientTheme = clientCacheKey("theme");
    const remoteInstances = remoteCacheKey("instances");
    const projectIndexKey = remoteCacheKey("project-index");

    local.setItem(targetSelectedRoom, JSON.stringify("r1"));
    local.setItem(targetRoomOrder, JSON.stringify(["r1", "r2"]));
    local.setItem(targetMobileSort, JSON.stringify({ mode: "name-asc", unreadFirst: true }));
    session.setItem(targetDraft, "unsent draft");
    local.setItem(otherSelectedRoom, JSON.stringify("r9"));
    local.setItem(otherMobileSort, JSON.stringify({ mode: "name-desc", unreadFirst: false }));
    local.setItem(localSelectedRoom, JSON.stringify("r-local"));
    local.setItem(clientTheme, JSON.stringify("dark"));
    local.setItem(remoteInstances, "[]");
    local.setItem(
      projectIndexKey,
      JSON.stringify({
        "pc-home-01": [{ id: "r1", name: "Conflua", workspacePath: "/a", repositoryKey: "g/r" }],
        "pc-work-02": [{ id: "r2", name: "Conflua", workspacePath: "/b", repositoryKey: "g/r" }],
      }),
    );

    removeDeviceCacheStorage(targetScope);

    expect(local.getItem(targetSelectedRoom)).toBeNull();
    expect(local.getItem(targetRoomOrder)).toBeNull();
    expect(local.getItem(targetMobileSort)).toBeNull();
    expect(session.getItem(targetDraft)).toBeNull();

    expect(local.getItem(otherSelectedRoom)).toBe(JSON.stringify("r9"));
    expect(local.getItem(otherMobileSort)).toBe(
      JSON.stringify({ mode: "name-desc", unreadFirst: false }),
    );
    expect(local.getItem(localSelectedRoom)).toBe(JSON.stringify("r-local"));
    expect(local.getItem(clientTheme)).toBe(JSON.stringify("dark"));
    expect(local.getItem(remoteInstances)).toBe("[]");
    expect(JSON.parse(local.getItem(projectIndexKey) ?? "{}")).toEqual({
      "pc-work-02": [{ id: "r2", name: "Conflua", workspacePath: "/b", repositoryKey: "g/r" }],
    });

    removeDeviceCacheStorage(otherScope);
    expect(local.getItem(projectIndexKey)).toBeNull();
  });

  it("removes all keys for a target desktop peer (with encoded ID) and ignores empty IDs", () => {
    const peerScope = { kind: "peer", id: "peer /2" } as const;
    const otherPeerScope = { kind: "peer", id: "peer-3" } as const;

    const peerSelectedRoom = appCacheKey("selected-room", peerScope);
    const peerChannel = roomCacheKey("r1", "selected-channel", peerScope);
    const peerMainTab = roomCacheKey("r1", "main-tab", peerScope);
    const peerDraft = channelCacheKey("r1", "c1", "draft", peerScope);
    const otherPeerRoom = appCacheKey("selected-room", otherPeerScope);
    const clientLang = clientCacheKey("language");
    const currentPeerKey = remoteCacheKey("current-peer");

    local.setItem(peerSelectedRoom, JSON.stringify("r1"));
    local.setItem(peerChannel, JSON.stringify("c1"));
    local.setItem(peerMainTab, JSON.stringify("channels"));
    session.setItem(peerDraft, "peer draft");
    session.setItem(currentPeerKey, peerScope.id);
    local.setItem(otherPeerRoom, JSON.stringify("r2"));
    local.setItem(clientLang, JSON.stringify("en"));

    removeDeviceCacheStorage({ kind: "peer", id: "   " });
    expect(local.getItem(peerSelectedRoom)).toBe(JSON.stringify("r1"));
    expect(session.getItem(currentPeerKey)).toBe(peerScope.id);

    removeDeviceCacheStorage(peerScope);

    expect(local.getItem(peerSelectedRoom)).toBeNull();
    expect(local.getItem(peerChannel)).toBeNull();
    expect(local.getItem(peerMainTab)).toBeNull();
    expect(session.getItem(peerDraft)).toBeNull();
    expect(session.getItem(currentPeerKey)).toBeNull();
    expect(local.getItem(otherPeerRoom)).toBe(JSON.stringify("r2"));
    expect(local.getItem(clientLang)).toBe(JSON.stringify("en"));

    // Deleting a non-active peer preserves current-peer for another active peer.
    session.setItem(currentPeerKey, otherPeerScope.id);
    removeDeviceCacheStorage(peerScope);
    expect(session.getItem(currentPeerKey)).toBe(otherPeerScope.id);
  });
});
