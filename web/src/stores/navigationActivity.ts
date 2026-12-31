import { computed, readonly, ref } from "vue";
import { defineStore } from "pinia";
import {
  appCacheKey,
  channelCacheKey,
  roomCacheKey,
  type DeviceCacheScope,
} from "@/services/cacheKeys";
import {
  fetchChannelMessageHeadsSummary,
  patchChannelReadCursors,
  type ChannelMessageHead,
  type ReadCursorUpdate,
} from "@/services/channelApi";
import {
  activePeer,
  captureRemoteTarget,
  isRemoteRevocationError,
  notifyRemoteRevoked,
  onRemoteRevoked,
} from "@/services/remoteContext";
import { browserStorage } from "@/services/storage";
import { useChannelsStore } from "@/stores/channels";
import { useRoomsStore } from "@/stores/rooms";

const fastPollMs = 5000;
const maxPollMs = 30000;
const readCursorDebounceMs = 250;

interface WakeOptions {
  minIntervalMs?: number;
}

function sameIds(entries: { id: string }[], expected: ReadonlySet<string>): boolean {
  return entries.length === expected.size && entries.every(({ id }) => expected.has(id));
}

function cursorKey(roomId: string, channelId: string): string {
  return `${encodeURIComponent(roomId)}:${encodeURIComponent(channelId)}`;
}

function readCursorStorageScope(): DeviceCacheScope | undefined {
  const peerServerDeviceId = activePeer.value?.serverDeviceId?.trim();
  return peerServerDeviceId ? { kind: "instance", id: peerServerDeviceId } : undefined;
}

export const useNavigationActivity = defineStore("navigationActivity", () => {
  const initializedFallback = new Set<string>();
  const heads = ref<ChannelMessageHead[]>([]);
  const seen = ref<Record<string, number>>({});
  const visible = ref(false);
  const activeGeneration = ref(0);
  let syncMode: "unknown" | "server" | "legacy" = "unknown";
  let activeChannelKey: string | undefined;
  let flushTimer: ReturnType<typeof setTimeout> | undefined;
  const pendingCursors = new Map<string, ReadCursorUpdate>();
  let flushingCursors = false;
  let flushImmediatePending = false;
  let wakeCallback: ((options?: WakeOptions) => void) | undefined;
  let stopActiveSubscription: (() => void) | undefined;

  function isInitialized(): boolean {
    const key = appCacheKey("message-dots-initialized", readCursorStorageScope());
    const storage = browserStorage();
    return storage ? storage.getItem(key) === "1" : initializedFallback.has(key);
  }

  function markInitialized(): void {
    const key = appCacheKey("message-dots-initialized", readCursorStorageScope());
    const storage = browserStorage();
    if (storage) {
      storage.setItem(key, "1");
    } else {
      initializedFallback.add(key);
    }
  }

  function clearFlushTimer(): void {
    if (flushTimer !== undefined) {
      clearTimeout(flushTimer);
      flushTimer = undefined;
    }
  }

  function advanceMemory(roomId: string, channelId: string, seq: number): boolean {
    const key = cursorKey(roomId, channelId);
    const current = seen.value[key] ?? 0;
    const next = Math.max(current, seq);
    if (next !== current) {
      seen.value[key] = next;
      return true;
    }
    return false;
  }

  function advanceLocal(roomId: string, channelId: string, seq: number): boolean {
    const key = cursorKey(roomId, channelId);
    const storageKey = channelCacheKey(roomId, channelId, "seen-seq", readCursorStorageScope());
    const storage = browserStorage();
    const stored = Number(storage?.getItem(storageKey)) || 0;
    const current = seen.value[key] ?? 0;
    const next = Math.max(stored, current, seq);
    const changed = next !== current;
    if (changed) {
      seen.value[key] = next;
    }
    if (next > stored) {
      storage?.setItem(storageKey, String(next));
    }
    return changed;
  }

  function enqueueCursor(roomId: string, channelId: string, seenSeq: number): void {
    const key = cursorKey(roomId, channelId);
    const existing = pendingCursors.get(key);
    if (!existing || seenSeq > existing.seenSeq) {
      pendingCursors.set(key, { roomId, channelId, seenSeq });
    }
  }

  function scheduleCursorFlush(): void {
    clearFlushTimer();
    flushTimer = setTimeout(() => {
      flushTimer = undefined;
      void flushReadCursors(false);
    }, readCursorDebounceMs);
  }

  async function flushReadCursors(immediate = false): Promise<void> {
    if (syncMode !== "server" || pendingCursors.size === 0) {
      return;
    }
    if (flushingCursors) {
      if (immediate) {
        flushImmediatePending = true;
      }
      return;
    }
    clearFlushTimer();
    const batch = [...pendingCursors.entries()];
    pendingCursors.clear();
    const flushGeneration = activeGeneration.value;
    const remoteTarget = captureRemoteTarget();
    flushingCursors = true;
    let flushSucceeded = false;
    try {
      const updated = await patchChannelReadCursors(batch.map(([, item]) => item));
      if (flushGeneration !== activeGeneration.value) {
        return;
      }
      flushSucceeded = true;
      for (const item of updated) {
        if (typeof item.seenSeq === "number" && Number.isFinite(item.seenSeq)) {
          advanceMemory(item.roomId, item.channelId, item.seenSeq);
        }
      }
    } catch (caught) {
      if (flushGeneration !== activeGeneration.value) {
        return;
      }
      if (isRemoteRevocationError(caught)) {
        clearFlushTimer();
        pendingCursors.clear();
        flushImmediatePending = false;
        notifyRemoteRevoked(caught.code, remoteTarget);
        return;
      }
      for (const [key, item] of batch) {
        const newer = pendingCursors.get(key);
        if (!newer || item.seenSeq > newer.seenSeq) {
          pendingCursors.set(key, item);
        }
      }
    } finally {
      if (flushGeneration === activeGeneration.value) {
        flushingCursors = false;
        const runImmediate = flushImmediatePending;
        flushImmediatePending = false;
        if (syncMode === "server" && pendingCursors.size > 0) {
          if (runImmediate) {
            void flushReadCursors(true);
          } else if (flushSucceeded) {
            scheduleCursorFlush();
          }
        }
      }
    }
  }

  function apply(rows: ChannelMessageHead[]) {
    const hasServerSeen = rows.some(
      (row) => typeof row.seenSeq === "number" && Number.isFinite(row.seenSeq),
    );
    if (hasServerSeen) {
      syncMode = "server";
    }
    if (syncMode === "server") {
      const serverSeenByKey = new Map<string, number>();
      for (const row of rows) {
        const serverSeen =
          typeof row.seenSeq === "number" && Number.isFinite(row.seenSeq) && row.seenSeq > 0
            ? row.seenSeq
            : 0;
        advanceMemory(row.roomId, row.channelId, serverSeen);
        if (typeof row.seenSeq === "number" && Number.isFinite(row.seenSeq)) {
          serverSeenByKey.set(cursorKey(row.roomId, row.channelId), row.seenSeq);
        }
      }
      heads.value = rows;
      if (pendingCursors.size > 0) {
        for (const [key, item] of pendingCursors) {
          const remoteSeen = serverSeenByKey.get(key);
          if (remoteSeen !== undefined && remoteSeen >= item.seenSeq) {
            pendingCursors.delete(key);
          }
        }
        if (pendingCursors.size > 0 && !flushingCursors && flushTimer === undefined) {
          scheduleCursorFlush();
        }
      }
      return;
    }

    if (rows.length === 0) {
      heads.value = rows;
      return;
    }

    syncMode = "legacy";
    const initialized = isInitialized();
    for (const row of rows) {
      advanceLocal(row.roomId, row.channelId, initialized ? 0 : row.latestSeq);
    }
    if (!initialized) {
      markInitialized();
    }
    if (pendingCursors.size > 0) {
      for (const item of pendingCursors.values()) {
        advanceLocal(item.roomId, item.channelId, item.seenSeq);
      }
      pendingCursors.clear();
    }
    heads.value = rows;
  }

  const unread = computed(() => {
    const rooms = new Map<string, Set<string>>();
    for (const { roomId, channelId, latestSeq } of heads.value) {
      if (latestSeq <= (seen.value[cursorKey(roomId, channelId)] ?? 0)) {
        continue;
      }
      const channels = rooms.get(roomId) ?? new Set<string>();
      channels.add(channelId);
      rooms.set(roomId, channels);
    }
    return rooms;
  });

  function presented(roomId: string, channelId: string, seq: number) {
    if (!visible.value || !Number.isFinite(seq) || seq <= 0) {
      return;
    }
    activeChannelKey = cursorKey(roomId, channelId);
    if (syncMode === "server") {
      if (advanceMemory(roomId, channelId, seq)) {
        enqueueCursor(roomId, channelId, seq);
        scheduleCursorFlush();
      }
      return;
    }
    if (syncMode === "legacy") {
      advanceLocal(roomId, channelId, seq);
      return;
    }
    if (advanceMemory(roomId, channelId, seq)) {
      enqueueCursor(roomId, channelId, seq);
    }
  }

  function markHeadsRead(targetHeads: ChannelMessageHead[]): void {
    let enqueued = false;
    for (const row of targetHeads) {
      const currentSeen = seen.value[cursorKey(row.roomId, row.channelId)] ?? 0;
      if (row.latestSeq <= currentSeen) {
        continue;
      }
      if (syncMode === "server") {
        advanceMemory(row.roomId, row.channelId, row.latestSeq);
        enqueueCursor(row.roomId, row.channelId, row.latestSeq);
        enqueued = true;
      } else {
        advanceLocal(row.roomId, row.channelId, row.latestSeq);
      }
    }
    if (syncMode === "server" && enqueued) {
      clearFlushTimer();
      void flushReadCursors(true);
    }
  }

  function markChannelRead(roomId: string, channelId: string): void {
    markHeadsRead(
      heads.value.filter((row) => row.roomId === roomId && row.channelId === channelId),
    );
  }

  function markRoomRead(roomId: string): void {
    markHeadsRead(heads.value.filter((row) => row.roomId === roomId));
  }

  function markAllRead(): void {
    markHeadsRead(heads.value);
  }

  function wake(options?: WakeOptions) {
    wakeCallback?.(options);
  }

  function reset(): void {
    activeGeneration.value += 1;
    stopActiveSubscription?.();
    clearFlushTimer();
    pendingCursors.clear();
    flushingCursors = false;
    flushImmediatePending = false;
    syncMode = "unknown";
    activeChannelKey = undefined;
    heads.value = [];
    seen.value = {};
    initializedFallback.clear();
  }

  function subscribe() {
    const rooms = useRoomsStore();
    const channels = useChannelsStore();
    const subscriptionGeneration = activeGeneration.value;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let request: AbortController | undefined;
    let shouldPoll = false;
    let inFlight = false;
    let pollMs = fastPollMs;
    let wakePending = false;
    let terminated = false;
    let lastSuccessAt: number | undefined;
    function reconcileDirectory(rows: ChannelMessageHead[]) {
      const byRoom = new Map<string, Set<string>>();
      for (const { roomId, channelId } of rows) {
        const ids = byRoom.get(roomId) ?? new Set<string>();
        ids.add(channelId);
        byRoom.set(roomId, ids);
      }
      const loads: Promise<unknown>[] = [];
      if (!sameIds(rooms.rooms, new Set(byRoom.keys()))) {
        loads.push(rooms.load());
      }
      for (const [roomId, ids] of byRoom) {
        if (
          channels.loadedRooms[roomCacheKey(roomId, "channels")] &&
          !sameIds(channels.activeChannels(roomId), ids)
        ) {
          loads.push(channels.load(roomId, true));
        }
      }
      return Promise.allSettled(loads);
    }
    function stop() {
      clearTimeout(timer);
      timer = undefined;
      request?.abort();
      request = undefined;
      inFlight = false;
      wakePending = false;
      visible.value = false;
    }
    function terminate() {
      terminated = true;
      shouldPoll = false;
      clearFlushTimer();
      pendingCursors.clear();
      flushImmediatePending = false;
      stop();
    }
    const unsubscribeRevoked = onRemoteRevoked(() => {
      terminate();
    });
    stopActiveSubscription = stop;
    async function refresh(reset = false) {
      if (terminated || subscriptionGeneration !== activeGeneration.value) {
        return;
      }
      clearTimeout(timer);
      timer = undefined;
      if (reset) {
        pollMs = fastPollMs;
      }
      const remoteTarget = captureRemoteTarget();
      const controller = new AbortController();
      request = controller;
      inFlight = true;
      try {
        const summary = await fetchChannelMessageHeadsSummary(controller.signal);
        if (
          !terminated &&
          subscriptionGeneration === activeGeneration.value &&
          !controller.signal.aborted
        ) {
          lastSuccessAt = Date.now();
          const stable =
            !reset &&
            summary.heads.length === heads.value.length &&
            summary.heads.every((row, index) => {
              const previous = heads.value[index];
              if (
                previous?.roomId !== row.roomId ||
                previous.channelId !== row.channelId ||
                previous.latestSeq !== row.latestSeq
              ) {
                return false;
              }
              if (cursorKey(row.roomId, row.channelId) === activeChannelKey) {
                return true;
              }
              return previous.seenSeq === row.seenSeq;
            });
          pollMs = stable ? Math.min(maxPollMs, pollMs * 2) : fastPollMs;
          shouldPoll = summary.hasActiveAgents;
          apply(summary.heads);
          void reconcileDirectory(summary.heads);
        }
      } catch (caught) {
        if (
          !terminated &&
          subscriptionGeneration === activeGeneration.value &&
          isRemoteRevocationError(caught)
        ) {
          terminate();
          notifyRemoteRevoked(caught.code, remoteTarget);
        }
        // Keep the last successful summary and polling state until the next wake/poll.
      } finally {
        if (request === controller) {
          inFlight = false;
          request = undefined;
        }
        if (
          !terminated &&
          subscriptionGeneration === activeGeneration.value &&
          !controller.signal.aborted &&
          visible.value
        ) {
          if (wakePending) {
            wakePending = false;
            void refresh(true);
          } else if (shouldPoll) {
            timer = setTimeout(() => void refresh(), pollMs);
          }
        }
      }
    }
    function visibilityChanged() {
      if (terminated) {
        return;
      }
      stop();
      visible.value = document.visibilityState === "visible";
      if (visible.value) {
        void refresh(true);
      }
    }
    wakeCallback = ({ minIntervalMs } = {}) => {
      if (terminated || subscriptionGeneration !== activeGeneration.value || !visible.value) {
        return;
      }
      if (inFlight) {
        if (minIntervalMs === undefined) {
          wakePending = true;
        }
        return;
      }
      if (
        minIntervalMs !== undefined &&
        lastSuccessAt !== undefined &&
        Date.now() - lastSuccessAt < minIntervalMs
      ) {
        return;
      }
      void refresh(true);
    };
    document.addEventListener("visibilitychange", visibilityChanged);
    visibilityChanged();
    return () => {
      terminated = true;
      wakeCallback = undefined;
      if (stopActiveSubscription === stop) {
        stopActiveSubscription = undefined;
      }
      unsubscribeRevoked();
      stop();
      document.removeEventListener("visibilitychange", visibilityChanged);
    };
  }
  return {
    unread,
    visible,
    generation: readonly(activeGeneration),
    presented,
    markChannelRead,
    markRoomRead,
    markAllRead,
    subscribe,
    apply,
    wake,
    reset,
  };
});
