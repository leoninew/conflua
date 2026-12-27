import { ref } from "vue";

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  createdChannelMainTab,
  createRoomMainTabStorage,
  createRoomSidebarViewStorage,
  defaultMainTabForViewport,
  isMobileOnlyMainTab,
  isRoomMainTab,
  isRoomSidebarView,
  normalizeMainTabForViewport,
  resolveRoomMainTab,
  resolveRoomSidebarView,
  useRoomPanel,
} from "@/domains/room/useRoomPanel";
import { roomCacheKey } from "@/services/cacheKeys";
import { removeDeviceCacheStorage, removeRoomCacheStorage } from "@/services/cacheStorage";
import {
  enableRemoteMode,
  resetRemoteContextForTest,
  selectDesktopPeer,
  selectInstance,
} from "@/services/remoteContext";
import type { RoomMessage } from "@/services/roomApi";
import type { JSONStorage } from "@/services/storage";

import { desktopPeer } from "../../fixtures/desktopPeer";
import { roomFixture } from "../../fixtures/room";
import { taskFixture } from "../../fixtures/task";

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

describe("room panel", () => {
  it("selects a default task and falls back when the current task is removed", () => {
    const panel = useRoomPanel(() => roomFixture().messages);
    const first = taskFixture(1);
    const next = taskFixture(2);
    panel.mainTab.value = "tasks";

    panel.syncTasks([first, next], first.id);
    expect(panel.target.value).toEqual({ kind: "task", id: first.id });
    panel.selectTask(next.id);
    panel.syncTasks([first, next], first.id);
    expect(panel.target.value).toEqual({ kind: "task", id: next.id });
    panel.syncTasks([first], first.id);
    expect(panel.target.value).toEqual({ kind: "task", id: first.id });
    panel.syncTasks([]);
    expect(panel.target.value).toBeUndefined();
  });

  it("preserves explicit details during task refresh and clears the task when returning to chat", () => {
    const messages = roomFixture().messages;
    const panel = useRoomPanel(() => messages);
    const task = taskFixture();
    panel.mainTab.value = "tasks";
    panel.selectChannel("channel");

    panel.syncTasks([task], task.id);
    expect(panel.target.value).toEqual({ kind: "channel", id: "channel" });
    panel.selectTask(task.id);
    expect(panel.target.value).toEqual({ kind: "task", id: task.id });
    panel.mainTab.value = "chat";
    expect(panel.target.value).toBeUndefined();
    expect(panel.message.value).toEqual(messages.at(-1));
  });

  it("preserves the selected main tab when switching channels and clears channel details", () => {
    const panel = useRoomPanel(() => roomFixture().messages);
    panel.selectMember("worker");
    panel.mainTab.value = "tasks";

    panel.changeChannel();

    expect(panel.mainTab.value).toBe("tasks");
    expect(panel.target.value).toBeUndefined();
    expect(panel.selectedMemberId.value).toBeUndefined();
  });

  it("restores the task selection for the channel after switching rooms", () => {
    const channel = ref("first-channel");
    const panel = useRoomPanel(
      () => [],
      () => channel.value,
    );
    const first = taskFixture(1);
    const selected = taskFixture(2);
    const other = taskFixture(3);
    panel.mainTab.value = "tasks";
    panel.syncTasks([first, selected], first.id);
    panel.selectTask(selected.id);

    panel.reset();
    channel.value = "other-channel";
    panel.mainTab.value = "tasks";
    panel.syncTasks([other], other.id);
    expect(panel.target.value).toEqual({ kind: "task", id: other.id });

    panel.reset();
    channel.value = "first-channel";
    panel.mainTab.value = "tasks";
    panel.syncTasks([]);
    panel.syncTasks([first, selected], first.id);
    expect(panel.target.value).toEqual({ kind: "task", id: selected.id });
  });

  it("derives the last message from the current results when nothing is selected", () => {
    const messages = ref<RoomMessage[]>([]);
    const panel = useRoomPanel(() => messages.value);
    expect(panel.target.value).toBeUndefined();
    expect(panel.message.value).toBeUndefined();
    expect(panel.drawerOpen.value).toBe(false);
    messages.value = roomFixture().messages;
    expect(panel.message.value?.id).toBe(messages.value.at(-1)?.id);
    messages.value = [messages.value[0]];
    expect(panel.message.value?.id).toBe(messages.value[0].id);
    messages.value = [];
    expect(panel.message.value).toBeUndefined();
  });

  it("opens the drawer without changing selection and clears selection on close or room reset", () => {
    const messages = roomFixture().messages;
    const panel = useRoomPanel(() => messages);
    panel.selectMember("test-worker");
    panel.drawerOpen.value = false;
    panel.openDrawer();
    expect(panel.drawerOpen.value).toBe(true);
    expect(panel.target.value).toEqual({ kind: "member", id: "test-worker" });
    panel.closeDetails();
    panel.openDrawer();
    expect(panel.target.value).toBeUndefined();
    expect(panel.message.value?.id).toBe(messages.at(-1)?.id);
    expect(panel.drawerOpen.value).toBe(true);
    panel.reset();
    expect(panel.target.value).toBeUndefined();
    expect(panel.selectedMemberId.value).toBeUndefined();
    expect(panel.drawerOpen.value).toBe(false);
    expect(panel.message.value?.id).toBe(messages.at(-1)?.id);
  });

  it("keeps explicit selection across result changes and updates only matching receipts", () => {
    const [selected, newer] = roomFixture().messages;
    const messages = ref([selected]);
    const panel = useRoomPanel(() => messages.value);
    panel.selectMessage(selected);
    messages.value = [newer];
    panel.syncMessages([newer]);
    expect(panel.message.value?.id).toBe(selected.id);
    const completed = {
      ...selected,
      deliveries: selected.deliveries.map((delivery) => ({
        ...delivery,
        status: "received" as const,
      })),
    };
    panel.syncMessages([completed, newer]);
    expect(panel.message.value).toEqual(completed);
    messages.value = [];
    expect(panel.message.value?.id).toBe(selected.id);
    panel.closeDetails();
    panel.syncMessages([newer]);
    expect(panel.target.value).toBeUndefined();
    expect(panel.message.value).toBeUndefined();
    messages.value = [newer];
    expect(panel.message.value?.id).toBe(newer.id);
  });

  it("preserves the drawer state when selecting and clearing a member", () => {
    const id = "test-worker";
    const panel = useRoomPanel(() => roomFixture().messages);

    panel.openDrawer();
    panel.drawerOpen.value = false;

    expect(panel.selectMember(id)).toBe(true);
    expect(panel.target.value).toEqual({ kind: "member", id });
    expect(panel.queueScope.value).toEqual({ memberId: id });
    expect(panel.drawerOpen.value).toBe(false);

    expect(panel.selectMember(id)).toBe(false);
    expect(panel.drawerOpen.value).toBe(false);

    expect(panel.selectMember(undefined)).toBe(true);
    expect(panel.target.value).toBeUndefined();
    expect(panel.queueScope.value).toEqual({});
    expect(panel.drawerOpen.value).toBe(false);

    panel.openDrawer();
    panel.selectMember(id);
    expect(panel.drawerOpen.value).toBe(true);
    expect(panel.target.value).toEqual({ kind: "member", id });
  });

  it("opens a collapsed drawer only through its explicit control", () => {
    const [first, next] = roomFixture().messages;
    const messages = ref([first]);
    const panel = useRoomPanel(() => messages.value);
    panel.selectMessage(first);
    panel.openDrawer();
    panel.drawerOpen.value = false;

    messages.value = [first, next];
    panel.syncMessages([first, next]);
    expect(panel.drawerOpen.value).toBe(false);

    panel.selectMessage(next);
    expect(panel.message.value?.id).toBe(next.id);
    expect(panel.drawerOpen.value).toBe(false);

    panel.selectMessage(first);
    expect(panel.drawerOpen.value).toBe(false);
    panel.openDrawer();
    expect(panel.drawerOpen.value).toBe(true);
  });

  it.each([false, true])(
    "selects channel details without changing filters or the drawer state (%s)",
    (drawerOpen) => {
      const messages = roomFixture().messages;
      const panel = useRoomPanel(() => messages);
      panel.drawerOpen.value = drawerOpen;
      panel.selectMember("test-worker");

      panel.selectChannel("channel-default");
      panel.syncMessages(messages);

      expect(panel.target.value).toEqual({ kind: "channel", id: "channel-default" });
      expect(panel.message.value).toBeUndefined();
      expect(panel.queueScope.value).toEqual({});
      expect(panel.selectedMemberId.value).toBe("test-worker");
      expect(panel.drawerOpen.value).toBe(drawerOpen);

      panel.selectMessage(messages[0]);
      panel.selectChannel("channel-default");
      expect(panel.target.value).toEqual({ kind: "channel", id: "channel-default" });
      expect(panel.drawerOpen.value).toBe(drawerOpen);
    },
  );

  it.each([false, true])(
    "returns to the latest message on channel initialization without opening the drawer (%s)",
    (drawerOpen) => {
      const messages = ref(roomFixture().messages);
      const panel = useRoomPanel(() => messages.value);
      panel.drawerOpen.value = drawerOpen;
      panel.selectMember("test-worker");

      panel.changeChannel();
      messages.value = [];

      expect(panel.target.value).toBeUndefined();
      expect(panel.message.value).toBeUndefined();
      expect(panel.selectedMemberId.value).toBeUndefined();
      expect(panel.queueScope.value).toEqual({});
      expect(panel.drawerOpen.value).toBe(drawerOpen);

      messages.value = roomFixture().messages;
      expect(panel.message.value?.id).toBe(messages.value.at(-1)?.id);

      panel.reset();
      expect(panel.target.value).toBeUndefined();
      expect(panel.drawerOpen.value).toBe(false);
    },
  );

  it("treats a clicked channel as an explicit selection until another detail is chosen", () => {
    const [first, next] = roomFixture().messages;
    const messages = ref([first]);
    const panel = useRoomPanel(() => messages.value);
    panel.changeChannel();
    panel.selectChannel("channel-feature");

    messages.value = [first, next];
    panel.syncMessages(messages.value);
    expect(panel.target.value).toEqual({ kind: "channel", id: "channel-feature" });
    expect(panel.message.value).toBeUndefined();

    panel.selectMember("test-worker");
    expect(panel.target.value).toEqual({ kind: "member", id: "test-worker" });
    panel.selectMessage(first);
    expect(panel.message.value?.id).toBe(first.id);

    panel.selectChannel("channel-feature");
    panel.closeDetails();
    expect(panel.message.value?.id).toBe(next.id);
    panel.selectChannel("channel-feature");
    panel.selectMember(undefined);
    expect(panel.target.value).toBeUndefined();
    expect(panel.message.value?.id).toBe(next.id);
  });

  it("selects a group as a detail target and clears it when another member is chosen", () => {
    const panel = useRoomPanel(() => roomFixture().messages);
    expect(panel.selectGroup({ id: "group-core", name: "Core", parentGroupId: null })).toBe(false);

    expect(panel.target.value).toEqual({ kind: "group", id: "group-core" });
    expect(panel.selectedGroupId.value).toBe("group-core");
    expect(panel.selectedMemberId.value).toBeUndefined();

    panel.selectMember("test-worker");
    expect(panel.selectedGroupId.value).toBeUndefined();

    expect(panel.selectGroup({ id: "group-core", name: "Core", parentGroupId: null })).toBe(true);
    expect(panel.selectedMemberId.value).toBeUndefined();
    panel.selectMessage(roomFixture().messages[0]);
    expect(panel.selectedGroupId.value).toBeUndefined();

    panel.selectGroup({ id: "group-core", name: "Core", parentGroupId: null });
    panel.closeDetails();
    expect(panel.selectedGroupId.value).toBeUndefined();
    expect(panel.target.value).toBeUndefined();
  });

  it("selects the root folder as a group and clears the member filter", () => {
    const panel = useRoomPanel(() => roomFixture().messages);
    panel.selectMember("test-worker");

    expect(panel.selectGroup(null)).toBe(true);
    expect(panel.target.value).toEqual({ kind: "group", id: null });
    expect(panel.selectedGroupId.value).toBeNull();
    expect(panel.selectedMemberId.value).toBeUndefined();

    panel.closeDetails();
    expect(panel.selectedGroupId.value).toBeUndefined();
  });

  it("advances selection to newly arrived messages when the previous latest message was selected", () => {
    const [older, previousLatest] = roomFixture().messages;
    const newest = {
      ...previousLatest,
      id: "msg-newest",
      seq: previousLatest.seq + 1,
      content: "新回复",
    };
    const messages = ref([older, previousLatest]);
    const panel = useRoomPanel(() => messages.value);

    // Selecting the previous latest message follows subsequent new messages
    panel.selectMessage(previousLatest);
    messages.value = [older, previousLatest, newest];
    panel.followLatestMessage(newest, previousLatest.id);
    expect(panel.message.value?.id).toBe(newest.id);
    expect(panel.drawerOpen.value).toBe(false);

    // Selecting an older message stays pinned when another newer message arrives
    const evenNewer = { ...newest, id: "msg-even-newer", seq: newest.seq + 1 };
    panel.selectMessage(older);
    messages.value = [older, previousLatest, newest, evenNewer];
    panel.followLatestMessage(evenNewer, newest.id);
    expect(panel.message.value?.id).toBe(older.id);
  });

  it("shows member details without changing the timeline member filter or drawer state", () => {
    const messages = roomFixture().messages;
    const panel = useRoomPanel(() => messages);
    panel.selectMessage(messages[0]);

    panel.inspectMember("backend-worker");

    expect(panel.target.value).toEqual({ kind: "member", id: "backend-worker" });
    expect(panel.queueScope.value).toEqual({ memberId: "backend-worker" });
    expect(panel.message.value).toBeUndefined();
    expect(panel.selectedMemberId.value).toBeUndefined();
    expect(panel.drawerOpen.value).toBe(false);
  });

  it("switches main tabs independently of the details drawer and resets to chat", () => {
    const messages = roomFixture().messages;
    const panel = useRoomPanel(() => messages);
    expect(panel.mainTab.value).toBe("chat");
    panel.selectMessage(messages[0]);

    panel.mainTab.value = "tasks";

    expect(panel.drawerOpen.value).toBe(false);
    expect(panel.message.value).toEqual(messages[0]);

    panel.openDrawer();
    panel.mainTab.value = "chat";
    expect(panel.drawerOpen.value).toBe(true);
    expect(panel.message.value).toEqual(messages[0]);

    panel.mainTab.value = "tasks";
    panel.reset();

    expect(panel.mainTab.value).toBe("chat");
    expect(panel.drawerOpen.value).toBe(false);
    expect(panel.target.value).toBeUndefined();
  });

  it("stays on the tasks tab and keeps the selected task when new messages arrive", () => {
    const [older, previousLatest] = roomFixture().messages;
    const newest = {
      ...previousLatest,
      id: "msg-incoming-on-tasks",
      seq: previousLatest.seq + 1,
      content: "新消息到达",
    };
    const messages = ref([older, previousLatest]);
    const panel = useRoomPanel(() => messages.value);

    panel.mainTab.value = "tasks";
    panel.selectTask("task-7");

    messages.value = [older, previousLatest, newest];
    panel.syncMessages(messages.value);
    panel.followLatestMessage(newest, previousLatest.id);

    expect(panel.mainTab.value).toBe("tasks");
    expect(panel.target.value).toEqual({ kind: "task", id: "task-7" });
  });

  it("manages details and queue tabs and returns to details on target selection or channel reset", () => {
    const messages = roomFixture().messages;
    const panel = useRoomPanel(() => messages);
    expect(panel.detailsTab.value).toBe("details");

    panel.selectDetailsTab("queue");
    expect(panel.detailsTab.value).toBe("queue");
    expect(panel.drawerOpen.value).toBe(false);

    panel.selectMessage(messages[0]);
    expect(panel.detailsTab.value).toBe("details");

    panel.selectDetailsTab("queue");
    panel.openDrawer();
    expect(panel.detailsTab.value).toBe("queue");
    expect(panel.drawerOpen.value).toBe(true);

    panel.selectMember("worker");
    expect(panel.detailsTab.value).toBe("details");

    panel.selectDetailsTab("queue");
    panel.inspectMember("worker-2");
    expect(panel.detailsTab.value).toBe("details");

    panel.selectDetailsTab("queue");
    panel.selectGroup({ id: "group-1", name: "Core", parentGroupId: null });
    expect(panel.detailsTab.value).toBe("details");

    panel.selectDetailsTab("queue");
    panel.selectChannel("channel-1");
    expect(panel.detailsTab.value).toBe("details");

    panel.selectDetailsTab("queue");
    panel.selectTask("task-1");
    expect(panel.detailsTab.value).toBe("details");

    panel.selectDetailsTab("queue");
    panel.changeChannel();
    expect(panel.detailsTab.value).toBe("details");

    panel.selectDetailsTab("queue");
    panel.openDrawer();
    panel.reset();
    expect(panel.detailsTab.value).toBe("details");
    expect(panel.drawerOpen.value).toBe(false);
  });

  it("normalizes mobile-only main tabs back to chat when expanding to desktop viewport", () => {
    for (const tab of ["channels", "members", "files"] as const) {
      expect(isMobileOnlyMainTab(tab)).toBe(true);
      expect(normalizeMainTabForViewport(tab, true)).toBe(tab);
      expect(normalizeMainTabForViewport(tab, false)).toBe("chat");
    }
    for (const tab of ["chat", "tasks"] as const) {
      expect(isMobileOnlyMainTab(tab)).toBe(false);
      expect(normalizeMainTabForViewport(tab, true)).toBe(tab);
      expect(normalizeMainTabForViewport(tab, false)).toBe(tab);
    }
  });

  it("opens the members tab after creating a channel on mobile while preserving desktop tabs", () => {
    for (const tab of ["channels", "members", "chat", "tasks", "files"] as const) {
      expect(createdChannelMainTab(tab, true)).toBe("members");
      expect(createdChannelMainTab(tab, false)).toBe(tab);
    }
  });

  it("supports an optional initial mainTab and reset target tab", () => {
    const panel = useRoomPanel(
      () => roomFixture().messages,
      () => undefined,
      "channels",
    );
    expect(panel.mainTab.value).toBe("channels");

    panel.mainTab.value = "tasks";
    panel.reset("members");
    expect(panel.mainTab.value).toBe("members");

    panel.reset();
    expect(panel.mainTab.value).toBe("chat");
  });

  it("validates main tab names and resolves viewport defaults and normalization", () => {
    for (const tab of ["channels", "members", "chat", "tasks", "files"] as const) {
      expect(isRoomMainTab(tab)).toBe(true);
    }
    for (const invalid of ["", "unknown", "details", 123, null, undefined, {}, ["chat"]]) {
      expect(isRoomMainTab(invalid)).toBe(false);
    }

    expect(defaultMainTabForViewport(true)).toBe("channels");
    expect(defaultMainTabForViewport(false)).toBe("chat");

    // Missing or dirty values fall back to viewport defaults
    expect(resolveRoomMainTab(undefined, true)).toBe("channels");
    expect(resolveRoomMainTab(undefined, false)).toBe("chat");
    expect(resolveRoomMainTab("invalid", true)).toBe("channels");
    expect(resolveRoomMainTab(123, false)).toBe("chat");

    // Mobile-only tabs stay intact on mobile and normalize to chat on desktop
    expect(resolveRoomMainTab("channels", true)).toBe("channels");
    expect(resolveRoomMainTab("members", true)).toBe("members");
    expect(resolveRoomMainTab("files", true)).toBe("files");
    expect(resolveRoomMainTab("channels", false)).toBe("chat");
    expect(resolveRoomMainTab("members", false)).toBe("chat");
    expect(resolveRoomMainTab("files", false)).toBe("chat");

    // Shared tabs restore identically on both viewports
    expect(resolveRoomMainTab("chat", true)).toBe("chat");
    expect(resolveRoomMainTab("chat", false)).toBe("chat");
    expect(resolveRoomMainTab("tasks", true)).toBe("tasks");
    expect(resolveRoomMainTab("tasks", false)).toBe("tasks");
  });
});

describe("room main tab storage", () => {
  let local: Storage;

  beforeEach(() => {
    resetRemoteContextForTest();
    local = memoryStorage();
    vi.stubGlobal("window", {
      localStorage: local,
      sessionStorage: memoryStorage(),
    });
  });

  afterEach(() => {
    resetRemoteContextForTest();
    vi.unstubAllGlobals();
  });

  it("persists and restores main tabs independently per room", () => {
    const storage = createRoomMainTabStorage();
    storage.save("room-a", "tasks");
    storage.save("room-b", "members");

    expect(storage.load("room-a")).toBe("tasks");
    expect(storage.load("room-b")).toBe("members");
    expect(storage.load("room-c")).toBeUndefined();

    // Desktop resolves mobile-only cached tabs to chat without overwriting stored value
    expect(resolveRoomMainTab(storage.load("room-b"), false)).toBe("chat");
    expect(storage.load("room-b")).toBe("members");

    storage.remove("room-a");
    expect(storage.load("room-a")).toBeUndefined();
    expect(storage.load("room-b")).toBe("members");
  });

  it("cleans up corrupt or invalid cached values and tolerates storage failures", () => {
    const storage = createRoomMainTabStorage();
    const keyA = roomCacheKey("room-a", "main-tab");
    const keyB = roomCacheKey("room-b", "main-tab");
    const keyC = roomCacheKey("room-c", "main-tab");
    const keyD = roomCacheKey("room-d", "main-tab");

    local.setItem(keyA, JSON.stringify("invalid-tab"));
    local.setItem(keyB, "{not-valid-json");
    local.setItem(keyC, JSON.stringify(42));
    local.setItem(keyD, "");

    expect(storage.load("room-a")).toBeUndefined();
    expect(local.getItem(keyA)).toBeNull();

    expect(storage.load("room-b")).toBeUndefined();
    expect(local.getItem(keyB)).toBeNull();

    expect(storage.load("room-c")).toBeUndefined();
    expect(local.getItem(keyC)).toBeNull();

    expect(storage.load("room-d")).toBeUndefined();
    expect(local.getItem(keyD)).toBeNull();

    const failingStorage: JSONStorage = {
      getItem: () => {
        throw new Error("denied");
      },
      setItem: () => {
        throw new Error("quota");
      },
      removeItem: () => {
        throw new Error("denied");
      },
    };
    const safe = createRoomMainTabStorage(failingStorage);
    expect(() => safe.save("room-a", "tasks")).not.toThrow();
    expect(safe.load("room-a")).toBeUndefined();
    expect(() => safe.remove("room-a")).not.toThrow();

    const missing = createRoomMainTabStorage(null);
    expect(missing.load("room-a")).toBeUndefined();
    expect(() => missing.save("room-a", "chat")).not.toThrow();
    expect(() => missing.remove("room-a")).not.toThrow();
  });

  it("isolates main-tab cache across devices and cleans up on room or device removal", () => {
    const storage = createRoomMainTabStorage();

    // Local device
    storage.save("shared-room", "tasks");
    expect(storage.load("shared-room")).toBe("tasks");

    // Desktop peer A
    selectDesktopPeer(desktopPeer({ targetId: "peer-a" }));
    expect(storage.load("shared-room")).toBeUndefined();
    storage.save("shared-room", "members");

    // Back to local -> still tasks
    selectDesktopPeer(undefined);
    expect(storage.load("shared-room")).toBe("tasks");

    // Remote Gate instances
    enableRemoteMode("pc-home-01");
    storage.save("shared-room", "chat");
    selectInstance("pc-work-02");
    expect(storage.load("shared-room")).toBeUndefined();
    storage.save("shared-room", "channels");

    // Removing room in pc-home-01 leaves pc-work-02 intact
    selectInstance("pc-home-01");
    removeRoomCacheStorage("shared-room");
    expect(storage.load("shared-room")).toBeUndefined();
    selectInstance("pc-work-02");
    expect(storage.load("shared-room")).toBe("channels");

    // Removing device scope cleans its cached main-tab
    removeDeviceCacheStorage({ kind: "instance", id: "pc-work-02" });
    expect(storage.load("shared-room")).toBeUndefined();
    resetRemoteContextForTest();
    selectDesktopPeer(desktopPeer({ targetId: "peer-a" }));
    expect(storage.load("shared-room")).toBe("members");
    removeDeviceCacheStorage({ kind: "peer", id: "peer-a" });
    expect(storage.load("shared-room")).toBeUndefined();
  });

  it("isolates desktop sidebar-view per room and device and forces channels on mobile", () => {
    const storage = createRoomSidebarViewStorage();
    expect(isRoomSidebarView("channels")).toBe(true);
    expect(isRoomSidebarView("files")).toBe(true);
    expect(isRoomSidebarView("chat")).toBe(false);

    storage.save("room-a", "files");
    expect(storage.load("room-a")).toBe("files");
    expect(storage.load("room-b")).toBeUndefined();

    expect(resolveRoomSidebarView(storage.load("room-a"), false)).toBe("files");
    expect(resolveRoomSidebarView(storage.load("room-b"), false)).toBe("channels");
    expect(resolveRoomSidebarView(storage.load("room-a"), true)).toBe("channels");

    // Corrupt value is purged
    const keyCorrupt = roomCacheKey("room-corrupt", "sidebar-view");
    local.setItem(keyCorrupt, JSON.stringify("invalid"));
    expect(storage.load("room-corrupt")).toBeUndefined();
    expect(local.getItem(keyCorrupt)).toBeNull();

    // Device and room cleanup isolation
    enableRemoteMode("pc-home-01");
    storage.save("room-a", "files");
    selectInstance("pc-work-02");
    expect(storage.load("room-a")).toBeUndefined();
    storage.save("room-a", "channels");

    selectInstance("pc-home-01");
    expect(storage.load("room-a")).toBe("files");
    removeRoomCacheStorage("room-a");
    expect(storage.load("room-a")).toBeUndefined();
    selectInstance("pc-work-02");
    expect(storage.load("room-a")).toBe("channels");
    removeDeviceCacheStorage({ kind: "instance", id: "pc-work-02" });
    expect(storage.load("room-a")).toBeUndefined();
  });
});
