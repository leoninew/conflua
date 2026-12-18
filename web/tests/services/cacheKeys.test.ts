import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  appCacheKey,
  channelCacheKey,
  channelResourceKey,
  clientCacheKey,
  deviceCachePrefix,
  mobileSessionCacheKey,
  remoteCacheKey,
  roomCacheKey,
} from "@/services/cacheKeys";
import { removeRoomCacheStorage } from "@/services/cacheStorage";
import {
  enableRemoteMode,
  resetRemoteContextForTest,
  selectDesktopPeer,
  selectInstance,
} from "@/services/remoteContext";
import { desktopPeer } from "../fixtures/desktopPeer";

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

describe("cacheKeys", () => {
  let local: Storage;
  let session: Storage;

  beforeEach(() => {
    resetRemoteContextForTest();
    local = memoryStorage();
    session = memoryStorage();
    vi.stubGlobal("window", {
      localStorage: local,
      sessionStorage: session,
      location: { pathname: "/", search: "" },
    });
  });

  afterEach(() => {
    resetRemoteContextForTest();
    vi.unstubAllGlobals();
  });

  it("preserves legacy conflua:* keys in desktop/local mode", () => {
    expect(appCacheKey("panels")).toBe("conflua:app:panels");
    expect(roomCacheKey("room-1", "channels")).toBe("conflua:room:room-1:channels");
    expect(roomCacheKey("room-1", "main-tab")).toBe("conflua:room:room-1:main-tab");
    expect(channelCacheKey("room-1", "ch-1", "draft")).toBe(
      "conflua:room:room-1:channel:ch-1:draft",
    );
    expect(channelResourceKey(channelCacheKey("room-1", "ch-1"), "seen-seq")).toBe(
      "conflua:room:room-1:channel:ch-1:seen-seq",
    );
  });

  it("namespaces app, room, and channel keys by serverDeviceId in remote mode", () => {
    enableRemoteMode("pc-home-01");

    expect(appCacheKey("panels")).toBe("conflua:i:pc-home-01:app:panels");
    expect(appCacheKey("message-dots-initialized")).toBe(
      "conflua:i:pc-home-01:app:message-dots-initialized",
    );
    expect(roomCacheKey("room-1", "selected-channel")).toBe(
      "conflua:i:pc-home-01:room:room-1:selected-channel",
    );
    expect(roomCacheKey("room-1", "main-tab")).toBe("conflua:i:pc-home-01:room:room-1:main-tab");
    expect(channelCacheKey("room-1", "ch-1", "draft")).toBe(
      "conflua:i:pc-home-01:room:room-1:channel:ch-1:draft",
    );
  });

  it("isolates identical room and channel IDs across multiple instances", () => {
    enableRemoteMode("pc-home-01");
    const homeOrderKey = roomCacheKey("shared-room", "channels-order");
    const homeMainTabKey = roomCacheKey("shared-room", "main-tab");
    const homeDraftKey = channelCacheKey("shared-room", "shared-channel", "draft");
    local.setItem(homeOrderKey, '["a"]');
    local.setItem(homeMainTabKey, '"tasks"');
    session.setItem(homeDraftKey, "home draft");

    selectInstance("pc-work-02");
    const workOrderKey = roomCacheKey("shared-room", "channels-order");
    const workMainTabKey = roomCacheKey("shared-room", "main-tab");
    const workDraftKey = channelCacheKey("shared-room", "shared-channel", "draft");
    local.setItem(workOrderKey, '["b"]');
    local.setItem(workMainTabKey, '"channels"');
    session.setItem(workDraftKey, "work draft");

    expect(homeOrderKey).not.toBe(workOrderKey);
    expect(homeMainTabKey).not.toBe(workMainTabKey);
    expect(homeDraftKey).not.toBe(workDraftKey);

    selectInstance("pc-home-01");
    removeRoomCacheStorage("shared-room");

    expect(local.getItem(homeOrderKey)).toBeNull();
    expect(local.getItem(homeMainTabKey)).toBeNull();
    expect(session.getItem(homeDraftKey)).toBeNull();
    expect(local.getItem(workOrderKey)).toBe('["b"]');
    expect(local.getItem(workMainTabKey)).toBe('"channels"');
    expect(session.getItem(workDraftKey)).toBe("work draft");
  });

  it("exposes unified 4-layer storage keys and explicit device scopes", () => {
    expect(clientCacheKey("theme")).toBe("conflua:client:theme");
    expect(clientCacheKey("language")).toBe("conflua:client:language");
    expect(clientCacheKey("device-label")).toBe("conflua:client:device-label");
    expect(clientCacheKey("auto-read-aloud")).toBe("conflua:client:auto-read-aloud");
    expect(clientCacheKey("keyboard-shortcuts")).toBe("conflua:client:keyboard-shortcuts");
    expect(clientCacheKey("message-alerts")).toBe("conflua:client:message-alerts");
    expect(clientCacheKey("ui-zoom")).toBe("conflua:client:ui-zoom");

    expect(remoteCacheKey("instances")).toBe("conflua:remote:instances");
    expect(remoteCacheKey("current-instance")).toBe("conflua:remote:current-instance");
    expect(remoteCacheKey("current-peer")).toBe("conflua:remote:current-peer");
    expect(remoteCacheKey("lan-label")).toBe("conflua:remote:lan-label");
    expect(remoteCacheKey("project-index")).toBe("conflua:remote:project-index");

    expect(mobileSessionCacheKey("splash-shown")).toBe("conflua:mobile:splash-shown");

    expect(deviceCachePrefix({ kind: "local" })).toBe("conflua:");
    expect(deviceCachePrefix({ kind: "peer", id: "peer /2" })).toBe("conflua:p:peer%20%2F2:");
    expect(deviceCachePrefix({ kind: "instance", id: "pc-home-01" })).toBe("conflua:i:pc-home-01:");

    expect(appCacheKey("selected-room")).toBe("conflua:app:selected-room");
    expect(appCacheKey("appearance", { kind: "instance", id: "pc-home-01" })).toBe(
      "conflua:i:pc-home-01:app:appearance",
    );
    expect(appCacheKey("selected-room", { kind: "peer", id: "peer-1" })).toBe(
      "conflua:p:peer-1:app:selected-room",
    );

    // Active peer overrides local prefix dynamically
    selectDesktopPeer(desktopPeer({ targetId: "peer /2" }));
    expect(deviceCachePrefix()).toBe("conflua:p:peer%20%2F2:");
    expect(appCacheKey("selected-room")).toBe("conflua:p:peer%20%2F2:app:selected-room");
    // Explicit scope still overrides active peer
    expect(appCacheKey("selected-room", { kind: "local" })).toBe("conflua:app:selected-room");
  });
});
