import { ref } from "vue";

import { usePullToRefresh, type PullToRefreshPhase } from "@/composables/usePullToRefresh";
import type { RoomMainTab } from "@/domains/room/useRoomPanel";

export function resolveTabElement(target: unknown): HTMLElement | null {
  if (!target) {
    return null;
  }
  if (typeof HTMLElement !== "undefined" && target instanceof HTMLElement) {
    return target;
  }
  const el = (target as { $el?: unknown }).$el;
  return typeof HTMLElement !== "undefined" && el instanceof HTMLElement ? el : null;
}

export function pullRefreshLabelKey(phase: PullToRefreshPhase): string {
  if (phase === "refreshing") {
    return "pullRefresh.refreshing";
  }
  if (phase === "ready") {
    return "pullRefresh.release";
  }
  return "pullRefresh.pull";
}

export function pullRefreshIndicatorAttrs(ptr: ReturnType<typeof usePullToRefresh>) {
  const phase = ptr.phase.value;
  const height = phase === "refreshing" ? 32 : Math.max(28, Math.round(ptr.pullDistance.value));
  return {
    "data-phase": phase,
    style: { height: `${height}px` },
  };
}

export function pullRefreshListeners(
  ptr: ReturnType<typeof usePullToRefresh>,
  ignoreSelector?: string,
) {
  return {
    touchstart: (event: TouchEvent) => {
      if (
        ignoreSelector &&
        typeof Element !== "undefined" &&
        event.target instanceof Element &&
        event.target.closest(ignoreSelector)
      ) {
        return;
      }
      ptr.onTouchStart(event);
    },
    touchmove: ptr.onTouchMove,
    touchend: ptr.onTouchEnd,
    touchcancel: ptr.onTouchCancel,
  };
}

export interface RoomPullRefreshOptions {
  mobile: () => boolean;
  activeMainTab: () => RoomMainTab;
  roomLoading: () => boolean;
  taskLoading: () => boolean;
  searchResultsOpen: () => boolean;
  refreshRoom: () => Promise<void>;
  refreshTasks: () => Promise<void>;
}

export function useRoomPullRefresh(options: RoomPullRefreshOptions) {
  const channelsPullRef = ref<unknown>(null);
  const chatPullRef = ref<unknown>(null);
  const tasksPullRef = ref<unknown>(null);

  const channelsPull = usePullToRefresh({
    enabled: () => options.mobile() && options.activeMainTab() === "channels",
    refreshing: options.roomLoading,
    canPull: () => (resolveTabElement(channelsPullRef.value)?.scrollTop ?? 0) <= 1,
    onRefresh: options.refreshRoom,
  });

  const chatPull = usePullToRefresh({
    enabled: () => options.mobile() && options.activeMainTab() === "chat",
    refreshing: options.roomLoading,
    canPull: () => {
      if (options.searchResultsOpen()) {
        return false;
      }
      const timelineEl = resolveTabElement(chatPullRef.value)?.querySelector<HTMLElement>(
        ".message-timeline",
      );
      return (timelineEl?.scrollTop ?? 0) <= 1;
    },
    onRefresh: options.refreshRoom,
  });

  const tasksPull = usePullToRefresh({
    enabled: () => options.mobile() && options.activeMainTab() === "tasks",
    refreshing: options.taskLoading,
    canPull: () => {
      const tabEl = resolveTabElement(tasksPullRef.value);
      if (!tabEl) {
        return true;
      }
      if (tabEl.querySelector(".task-dag-container")) {
        return false;
      }
      const taskListEl = tabEl.querySelector<HTMLElement>(".task-list");
      return taskListEl ? taskListEl.scrollTop <= 1 : true;
    },
    onRefresh: options.refreshTasks,
  });

  return {
    channelsPullRef,
    chatPullRef,
    tasksPullRef,
    channelsPull,
    chatPull,
    tasksPull,
  };
}
