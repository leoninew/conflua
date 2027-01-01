import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { appCacheKey, channelCacheKey, clientCacheKey } from "@/services/cacheKeys";
import {
  enableRemoteMode,
  resetRemoteContextForTest,
  selectInstance,
  selectDesktopPeer,
} from "@/services/remoteContext";
import { fetchMemberModels, fetchSessionModels } from "@/services/roomApi";
import type * as roomApi from "@/services/roomApi";
import { useAssistantDrawerStore } from "@/stores/assistantDrawer";
import { useChannelsStore } from "@/stores/channels";
import { useDirectChatStore } from "@/stores/directChat";
import { useNavigationActivity } from "@/stores/navigationActivity";
import { usePanelPreferencesStore } from "@/stores/panelPreferences";
import { usePreferencesStore } from "@/stores/preferences";
import { bindRemoteStoreLifecycle } from "@/stores/remoteSession";
import { useRoomsStore } from "@/stores/rooms";
import { useRuntimeModelsStore } from "@/stores/runtimeModels";
import { useSessionModelsStore } from "@/stores/sessionModels";
import { useUiOrderStore } from "@/stores/uiOrder";

import { roomFixture } from "../fixtures/room";
import { desktopPeer } from "../fixtures/desktopPeer";

vi.mock("@/services/roomApi", async (importOriginal) => ({
  ...(await importOriginal<typeof roomApi>()),
  fetchMemberModels: vi.fn(),
  fetchSessionModels: vi.fn(),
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
      location: { pathname: "/", search: "?device=pc-home-01" },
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

  it.each(["gate", "peer"])(
    "resets all instance-scoped Pinia stores when switching %s targets",
    async (mode) => {
      if (mode === "peer") {
        local.setItem(
          appCacheKey("appearance", { kind: "local" }),
          JSON.stringify({ theme: "dark", resolvedLanguage: "zh-CN" }),
        );
        selectDesktopPeer(desktopPeer());
      } else {
        enableRemoteMode("pc-home-01");
      }
      local.setItem(
        appCacheKey("appearance"),
        JSON.stringify({ theme: "dark", resolvedLanguage: "zh-CN" }),
      );
      local.setItem(clientCacheKey("theme"), JSON.stringify("light"));
      local.setItem(
        appCacheKey("panels"),
        JSON.stringify({ navigation: true, details: false, taskView: "dag" }),
      );

      const rooms = useRoomsStore();
      const channels = useChannelsStore();
      const assistantDrawer = useAssistantDrawerStore();
      const directChat = useDirectChatStore();
      const activity = useNavigationActivity();
      const panels = usePanelPreferencesStore();
      const prefs = usePreferencesStore();
      const runtimeModels = useRuntimeModelsStore();
      const models = useSessionModelsStore();
      const uiOrder = useUiOrderStore();

      const snapshot = roomFixture();
      rooms.rooms = [snapshot.room];
      rooms.sync(snapshot, "channel-default");
      uiOrder.rooms = [snapshot.room.id];
      uiOrder.collapsedRooms = ["other-room"];
      uiOrder.channels = { [snapshot.room.id]: ["ch-2", "ch-1"] };
      uiOrder.memberTrees = { [`${snapshot.room.id}:ch-1`]: ["member:m1"] };
      uiOrder.loaded = true;
      channels.loadedRooms[channelCacheKey(snapshot.room.id, "channel-default")] = true;
      assistantDrawer.openDrawer("direct-ch-1");
      assistantDrawer.dismissContextScope(`${snapshot.room.id}:channel-default`);
      directChat.applyStreamEvent({
        type: "direct_stream_started",
        channelId: "direct-ch-1",
        sessionId: "s-direct",
        turnId: "t-direct",
        runtime: "claude",
        model: "claude-sonnet-4-6",
        status: "streaming",
        startedAt: "2027-01-02T00:00:00.000Z",
      });
      activity.apply([{ roomId: snapshot.room.id, channelId: "channel-default", latestSeq: 5 }]);
      activity.apply([{ roomId: snapshot.room.id, channelId: "channel-default", latestSeq: 8 }]);
      panels.reset();
      prefs.reset();
      prefs.userName = "Remote Host User";

      vi.mocked(fetchSessionModels).mockResolvedValue([
        { id: "m1", model: "gpt-5.4", displayName: "GPT-5.4", description: "" },
      ]);
      await runtimeModels.load("codex");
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
      expect(prefs.theme).toBe(mode === "peer" ? "dark" : "light");
      expect(prefs.resolvedLanguage).toBe(mode === "peer" ? "zh-CN" : "en");
      expect(prefs.userName).toBe("Remote Host User");
      expect(runtimeModels.getCached("codex")).toHaveLength(1);
      expect(models.entries[modelKey]?.catalog?.currentModel).toBe("gpt-5.4");

      // Switch to pc-work-02 -> lifecycle hook must wipe all in-memory state and preserve local/client appearance
      if (mode === "peer") {
        selectDesktopPeer(undefined);
      } else {
        selectInstance("pc-work-02");
      }

      expect(rooms.rooms).toEqual([]);
      expect(rooms.snapshots).toEqual({});
      expect(channels.loadedRooms).toEqual({});
      expect(assistantDrawer.open).toBe(false);
      expect(assistantDrawer.selectedChannelId).toBeUndefined();
      expect(assistantDrawer.contextAttachmentDismissedScope).toBeNull();
      expect(directChat.entries).toEqual({});
      expect(activity.unread.size).toBe(0);
      expect(panels.collapsed).toEqual({ navigation: false, details: true });
      expect(panels.taskView).toBe("list");
      expect(prefs.userName).toBe("");
      expect(prefs.theme).toBe(mode === "peer" ? "dark" : "light");
      expect(prefs.resolvedLanguage).toBe(mode === "peer" ? "zh-CN" : "en");
      expect(runtimeModels.entries).toEqual({});
      expect(models.entries).toEqual({});
      expect(uiOrder.rooms).toEqual([]);
      expect(uiOrder.collapsedRooms).toEqual([]);
      expect(uiOrder.channels).toEqual({});
      expect(uiOrder.memberTrees).toEqual({});
      expect(uiOrder.loaded).toBe(false);
    },
  );

  it("keeps client appearance when enableRemoteMode restores a stored instance", () => {
    local.setItem("conflua:remote:current-instance", "pc-home-01");
    local.setItem(
      "conflua:i:pc-home-01:app:appearance",
      JSON.stringify({ theme: "dark", resolvedLanguage: "zh-CN" }),
    );
    const prefs = usePreferencesStore();

    enableRemoteMode();

    expect(prefs.theme).toBe("system");
    expect(prefs.resolvedLanguage).toBe("en");

    local.setItem(clientCacheKey("theme"), JSON.stringify("dark"));
    local.setItem(clientCacheKey("language"), JSON.stringify("zh-CN"));
    prefs.reset();
    expect(prefs.theme).toBe("dark");
    expect(prefs.resolvedLanguage).toBe("zh-CN");
  });

  it("restores the correct draft, read cursor and panels for local, LAN and Gate peers", () => {
    const lan = desktopPeer();
    const gate = desktopPeer({ targetId: "gate/2", mode: "gate" });
    const panels = usePanelPreferencesStore();
    const draft = () => channelCacheKey("room", "channel", "draft");
    const seen = () => channelCacheKey("room", "channel", "seen-seq");
    local.setItem(draft(), "local draft");
    local.setItem(seen(), "7");
    selectDesktopPeer(lan);
    expect(local.getItem(draft())).toBeNull();
    local.setItem(draft(), "LAN draft");
    local.setItem(seen(), "15");
    panels.setTaskView("dag");
    selectDesktopPeer(gate);
    expect(local.getItem(draft())).toBeNull();
    expect(local.getItem(seen())).toBeNull();
    expect(panels.taskView).toBe("list");
    selectDesktopPeer(lan);
    expect(local.getItem(draft())).toBe("LAN draft");
    expect(local.getItem(seen())).toBe("15");
    expect(panels.taskView).toBe("dag");
    selectDesktopPeer(undefined);
    expect(local.getItem(draft())).toBe("local draft");
    expect(local.getItem(seen())).toBe("7");
    expect(panels.taskView).toBe("list");
  });
});
