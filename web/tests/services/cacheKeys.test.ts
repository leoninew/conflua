import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  appCacheKey,
  channelCacheKey,
  channelResourceKey,
  roomCacheKey,
} from "@/services/cacheKeys";
import { removeRoomCacheStorage } from "@/services/cacheStorage";
import {
  enableRemoteMode,
  resetRemoteContextForTest,
  selectInstance,
} from "@/services/remoteContext";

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
    expect(channelCacheKey("room-1", "ch-1", "draft")).toBe(
      "conflua:room:room-1:channel:ch-1:draft",
    );
    expect(channelResourceKey(channelCacheKey("room-1", "ch-1"), "seen-seq")).toBe(
      "conflua:room:room-1:channel:ch-1:seen-seq",
    );
  });

  it("namespaces app, room, and channel keys by instanceId in remote mode", () => {
    enableRemoteMode("pc-home-01");

    expect(appCacheKey("panels")).toBe("conflua:i:pc-home-01:app:panels");
    expect(appCacheKey("message-dots-initialized")).toBe(
      "conflua:i:pc-home-01:app:message-dots-initialized",
    );
    expect(roomCacheKey("room-1", "selected-channel")).toBe(
      "conflua:i:pc-home-01:room:room-1:selected-channel",
    );
    expect(channelCacheKey("room-1", "ch-1", "draft")).toBe(
      "conflua:i:pc-home-01:room:room-1:channel:ch-1:draft",
    );
  });

  it("isolates identical room and channel IDs across multiple instances", () => {
    enableRemoteMode("pc-home-01");
    const homeOrderKey = roomCacheKey("shared-room", "channels-order");
    const homeDraftKey = channelCacheKey("shared-room", "shared-channel", "draft");
    local.setItem(homeOrderKey, '["a"]');
    session.setItem(homeDraftKey, "home draft");

    selectInstance("pc-work-02");
    const workOrderKey = roomCacheKey("shared-room", "channels-order");
    const workDraftKey = channelCacheKey("shared-room", "shared-channel", "draft");
    local.setItem(workOrderKey, '["b"]');
    session.setItem(workDraftKey, "work draft");

    expect(homeOrderKey).not.toBe(workOrderKey);
    expect(homeDraftKey).not.toBe(workDraftKey);

    selectInstance("pc-home-01");
    removeRoomCacheStorage("shared-room");

    expect(local.getItem(homeOrderKey)).toBeNull();
    expect(session.getItem(homeDraftKey)).toBeNull();
    expect(local.getItem(workOrderKey)).toBe('["b"]');
    expect(session.getItem(workDraftKey)).toBe("work draft");
  });
});
