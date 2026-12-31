import { computed, ref, watch } from "vue";

import { findLastConfirmedMessage } from "@/domains/room/optimisticMessage";
import { roomCacheKey } from "@/services/cacheKeys";
import type { MemberGroup, MessageQueueScope, RoomMessage } from "@/services/roomApi";
import type { JSONStorage } from "@/services/storage";
import { browserStorage, readJSON, writeJSON } from "@/services/storage";
import type { Task } from "@/services/taskApi";

export type RoomMainTab = "channels" | "members" | "chat" | "tasks" | "files";
export type RoomSidebarView = "channels" | "files";

export function isRoomSidebarView(value: unknown): value is RoomSidebarView {
  return value === "channels" || value === "files";
}

export function resolveRoomSidebarView(stored: unknown, mobile: boolean): RoomSidebarView {
  if (mobile) {
    return "channels";
  }
  return isRoomSidebarView(stored) ? stored : "channels";
}

export function createRoomSidebarViewStorage(storage?: JSONStorage | null) {
  function resolveStorage(): JSONStorage | null {
    try {
      return storage === undefined ? browserStorage() : storage;
    } catch {
      return null;
    }
  }

  return {
    load(roomId: string): RoomSidebarView | undefined {
      const target = resolveStorage();
      if (!target || !roomId) {
        return undefined;
      }
      const key = roomCacheKey(roomId, "sidebar-view");
      try {
        const saved = readJSON<unknown>(target, key, undefined);
        if (isRoomSidebarView(saved)) {
          return saved;
        }
        if (saved !== undefined || target.getItem(key) !== null) {
          target.removeItem(key);
        }
        return undefined;
      } catch {
        return undefined;
      }
    },
    save(roomId: string, view: RoomSidebarView): void {
      const target = resolveStorage();
      if (!target || !roomId || !isRoomSidebarView(view)) {
        return;
      }
      try {
        writeJSON(target, roomCacheKey(roomId, "sidebar-view"), view);
      } catch {
        // Keep the current session usable when browser storage is unavailable.
      }
    },
    remove(roomId: string): void {
      const target = resolveStorage();
      if (!target || !roomId) {
        return;
      }
      try {
        target.removeItem(roomCacheKey(roomId, "sidebar-view"));
      } catch {
        // Keep the current session usable when browser storage is unavailable.
      }
    },
  };
}

export function isRoomMainTab(value: unknown): value is RoomMainTab {
  return (
    value === "channels" ||
    value === "members" ||
    value === "chat" ||
    value === "tasks" ||
    value === "files"
  );
}

export function isMobileOnlyMainTab(tab: RoomMainTab): boolean {
  return tab === "channels" || tab === "members" || tab === "files";
}

export function normalizeMainTabForViewport(tab: RoomMainTab, mobile: boolean): RoomMainTab {
  if (!mobile && isMobileOnlyMainTab(tab)) {
    return "chat";
  }
  return tab;
}

export function defaultMainTabForViewport(mobile: boolean): RoomMainTab {
  return mobile ? "channels" : "chat";
}

export function resolveRoomMainTab(stored: unknown, mobile: boolean): RoomMainTab {
  if (isRoomMainTab(stored)) {
    return normalizeMainTabForViewport(stored, mobile);
  }
  return defaultMainTabForViewport(mobile);
}

export function createRoomMainTabStorage(storage?: JSONStorage | null) {
  function resolveStorage(): JSONStorage | null {
    try {
      return storage === undefined ? browserStorage() : storage;
    } catch {
      return null;
    }
  }

  return {
    load(roomId: string): RoomMainTab | undefined {
      const target = resolveStorage();
      if (!target || !roomId) {
        return undefined;
      }
      const key = roomCacheKey(roomId, "main-tab");
      try {
        const saved = readJSON<unknown>(target, key, undefined);
        if (isRoomMainTab(saved)) {
          return saved;
        }
        if (saved !== undefined || target.getItem(key) !== null) {
          target.removeItem(key);
        }
        return undefined;
      } catch {
        return undefined;
      }
    },
    save(roomId: string, tab: RoomMainTab): void {
      const target = resolveStorage();
      if (!target || !roomId || !isRoomMainTab(tab)) {
        return;
      }
      try {
        writeJSON(target, roomCacheKey(roomId, "main-tab"), tab);
      } catch {
        // Keep the current session usable when browser storage is unavailable.
      }
    },
    remove(roomId: string): void {
      const target = resolveStorage();
      if (!target || !roomId) {
        return;
      }
      try {
        target.removeItem(roomCacheKey(roomId, "main-tab"));
      } catch {
        // Keep the current session usable when browser storage is unavailable.
      }
    },
  };
}

export function createdChannelMainTab(current: RoomMainTab, mobile: boolean): RoomMainTab {
  return mobile ? "members" : current;
}

type PanelTarget =
  | { kind: "message"; message: RoomMessage }
  | { kind: "task"; id: string }
  | { kind: "channel"; id: string }
  | { kind: "member"; id: string }
  | { kind: "group"; id: string | null };

export function useRoomPanel(
  messages: () => RoomMessage[],
  taskChannelId: () => string | undefined = () => undefined,
  initialMainTab: RoomMainTab = "chat",
) {
  const selectedMemberId = ref<string>();
  const target = ref<PanelTarget>();
  const selectedTaskIds = new Map<string, string>();
  const selectedGroupId = computed(() =>
    target.value?.kind === "group" ? target.value.id : undefined,
  );
  const drawerOpen = ref(false);
  const mainTab = ref<RoomMainTab>(initialMainTab);
  const detailsTab = ref<"details" | "queue">("details");
  const queueScope = computed<MessageQueueScope>(() => {
    const selected = target.value;
    if (selected?.kind === "member") {
      return { memberId: selected.id };
    }
    return {};
  });
  const message = computed(() => {
    const selected = target.value;
    if (!selected) {
      return findLastConfirmedMessage(messages());
    }
    return selected.kind === "message" ? selected.message : undefined;
  });

  function selectMember(memberId: string | undefined): boolean {
    const changed = selectedMemberId.value !== memberId;
    selectedMemberId.value = memberId;
    target.value = memberId === undefined ? undefined : { kind: "member", id: memberId };
    detailsTab.value = "details";
    return changed;
  }

  function inspectMember(memberId: string): void {
    target.value = { kind: "member", id: memberId };
    detailsTab.value = "details";
  }

  function selectGroup(group: MemberGroup | null): boolean {
    const memberCleared = selectedMemberId.value !== undefined;
    selectedMemberId.value = undefined;
    target.value = { kind: "group", id: group?.id ?? null };
    detailsTab.value = "details";
    return memberCleared;
  }

  function selectMessage(selected: RoomMessage): void {
    target.value = { kind: "message", message: selected };
    detailsTab.value = "details";
  }

  function selectChannel(channelId: string): void {
    target.value = { kind: "channel", id: channelId };
    detailsTab.value = "details";
  }

  function selectTask(taskId: string): void {
    const channelId = taskChannelId();
    if (channelId !== undefined) {
      selectedTaskIds.set(channelId, taskId);
    }
    target.value = { kind: "task", id: taskId };
    detailsTab.value = "details";
  }

  function selectDetailsTab(tab: "details" | "queue"): void {
    detailsTab.value = tab;
  }

  function syncTasks(tasks: Task[], fallbackId?: string): void {
    const current = target.value;
    if (mainTab.value !== "tasks" || (current && current.kind !== "task")) {
      return;
    }
    if (current && tasks.some((task) => task.id === current.id)) {
      return;
    }
    const channelId = taskChannelId();
    const rememberedId = channelId === undefined ? undefined : selectedTaskIds.get(channelId);
    if (rememberedId && tasks.some((task) => task.id === rememberedId)) {
      selectTask(rememberedId);
    } else if (fallbackId) {
      selectTask(fallbackId);
    } else {
      closeDetails();
    }
  }

  function changeChannel(): void {
    selectedMemberId.value = undefined;
    detailsTab.value = "details";
    closeDetails();
  }

  function openDrawer(): void {
    drawerOpen.value = true;
  }

  function closeDetails(): void {
    target.value = undefined;
  }

  function syncMessages(messages: RoomMessage[]): void {
    const current = target.value;
    if (current?.kind !== "message") {
      return;
    }
    const updated = messages.find((candidate) => candidate.id === current.message.id);
    if (updated) {
      target.value = { kind: "message", message: updated };
    }
  }

  function followLatestMessage(latest: RoomMessage, previousLatestId?: string): void {
    if (mainTab.value === "tasks") {
      return;
    }
    const current = target.value;
    if (
      current?.kind === "message" &&
      previousLatestId !== undefined &&
      current.message.id === previousLatestId
    ) {
      target.value = { kind: "message", message: latest };
    }
  }

  function reset(initialTab: RoomMainTab = "chat"): void {
    selectedMemberId.value = undefined;
    target.value = undefined;
    drawerOpen.value = false;
    mainTab.value = initialTab;
    detailsTab.value = "details";
  }

  watch(
    mainTab,
    (tab) => {
      if (tab === "chat" && target.value?.kind === "task") {
        closeDetails();
      }
    },
    { flush: "sync" },
  );

  return {
    selectedMemberId,
    selectedGroupId,
    target,
    drawerOpen,
    mainTab,
    detailsTab,
    message,
    queueScope,
    selectMember,
    inspectMember,
    selectGroup,
    selectMessage,
    selectChannel,
    selectTask,
    selectDetailsTab,
    syncTasks,
    changeChannel,
    openDrawer,
    closeDetails,
    syncMessages,
    followLatestMessage,
    reset,
  };
}
