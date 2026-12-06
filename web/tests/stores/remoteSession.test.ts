import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { appCacheKey, channelCacheKey } from "@/services/cacheKeys";
import {
  enableRemoteMode,
  resetRemoteContextForTest,
  selectInstance,
} from "@/services/remoteContext";
import { fetchMemberModels } from "@/services/roomApi";
import type * as roomApi from "@/services/roomApi";
import { useChannelsStore } from "@/stores/channels";
import { useNavigationActivity } from "@/stores/navigationActivity";
import { usePanelPreferencesStore } from "@/stores/panelPreferences";
import { usePreferencesStore } from "@/stores/preferences";
import { bindRemoteStoreLifecycle } from "@/stores/remoteSession";
import { useRoomsStore } from "@/stores/rooms";
import { useSessionModelsStore } from "@/stores/sessionModels";

import { roomFixture } from "../fixtures/room";

vi.mock("@/services/roomApi", async (importOriginal) => ({
  ...(await importOriginal<typeof roomApi>()),
  fetchMemberModels: vi.fn(),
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

describe("remote instance store isolation & reset", () => {
  let local: Storage;
  let unbind: (() => void) | undefined;

  beforeEach(() => {
    resetRemoteContextForTest();
    local = memoryStorage();
    vi.stubGlobal("window", {
      localStorage: local,
      sessionStorage: memoryStorage(),
      location: { pathname: "/", search: "?instance=pc-home-01" },
    });
    const pinia = createPinia();
    setActivePinia(pinia);
    unbind = bindRemoteStoreLifecycle(pinia);
  });

  afterEach(() => {
    unbind?.();
    resetRemoteContextForTest();
    vi.unstubAllGlobals();
    vi.resetAllMocks();
  });

  it("resets all instance-scoped Pinia stores when switching remote instances", async () => {
    enableRemoteMode("pc-home-01");
    local.setItem(
      appCacheKey("appearance"),
      JSON.stringify({ theme: "dark", resolvedLanguage: "zh-CN" }),
    );
    local.setItem(
      appCacheKey("panels"),
      JSON.stringify({ navigation: true, details: true, taskView: "dag" }),
    );

    const rooms = useRoomsStore();
    const channels = useChannelsStore();
    const activity = useNavigationActivity();
    const panels = usePanelPreferencesStore();
    const prefs = usePreferencesStore();
    const models = useSessionModelsStore();

    const snapshot = roomFixture();
    rooms.rooms = [snapshot.room];
    rooms.sync(snapshot, "channel-default");
    channels.loadedRooms[channelCacheKey(snapshot.room.id, "channel-default")] = true;
    activity.apply([{ roomId: snapshot.room.id, channelId: "channel-default", latestSeq: 5 }]);
    activity.apply([{ roomId: snapshot.room.id, channelId: "channel-default", latestSeq: 8 }]);
    panels.reset();
    prefs.reset();

    vi.mocked(fetchMemberModels).mockResolvedValue({
      sessionId: "s1",
      provider: "codex",
      currentModel: "gpt-5.4",
      models: [{ id: "m1", model: "gpt-5.4", displayName: "GPT-5.4", description: "" }],
    });
    const modelKey = models.subscribe({
      roomId: snapshot.room.id,
      channelId: "channel-default",
      memberId: "m1",
      sessionId: "s1",
    });
    await Promise.resolve();
    await Promise.resolve();

    expect(activity.unread.size).toBe(1);
    expect(panels.taskView).toBe("dag");
    expect(prefs.theme).toBe("dark");
    expect(models.entries[modelKey]?.catalog?.currentModel).toBe("gpt-5.4");

    // Switch to pc-work-02 -> lifecycle hook must wipe all in-memory state and reload new instance cache
    selectInstance("pc-work-02");

    expect(rooms.rooms).toEqual([]);
    expect(rooms.snapshots).toEqual({});
    expect(channels.loadedRooms).toEqual({});
    expect(activity.unread.size).toBe(0);
    expect(panels.collapsed).toEqual({ navigation: false, details: false });
    expect(panels.taskView).toBe("list");
    expect(prefs.theme).toBe("system");
    expect(prefs.resolvedLanguage).toBe("en");
    expect(models.entries).toEqual({});
  });

  it("hydrates preferences when enableRemoteMode restores a stored instance", () => {
    local.setItem("conflua:remote:current-instance", "pc-home-01");
    local.setItem(
      "conflua:i:pc-home-01:app:appearance",
      JSON.stringify({ theme: "dark", resolvedLanguage: "zh-CN" }),
    );
    const prefs = usePreferencesStore();

    enableRemoteMode();

    expect(prefs.theme).toBe("dark");
    expect(prefs.resolvedLanguage).toBe("zh-CN");
  });
});
