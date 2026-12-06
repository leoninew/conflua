import { computed, ref } from "vue";
import { defineStore } from "pinia";
import { appCacheKey, channelCacheKey, roomCacheKey } from "@/services/cacheKeys";
import { fetchChannelMessageHeadsSummary, type ChannelMessageHead } from "@/services/channelApi";
import {
  getActiveInstanceId,
  getRemoteSessionGeneration,
  isRemoteRevocationError,
  notifyRemoteRevoked,
  onRemoteRevoked,
  type RemoteRevocationTarget,
} from "@/services/remoteContext";
import { browserStorage } from "@/services/storage";
import { useChannelsStore } from "@/stores/channels";
import { useRoomsStore } from "@/stores/rooms";

const fastPollMs = 5000;
const maxPollMs = 30000;

interface WakeOptions {
  minIntervalMs?: number;
}

function sameIds(entries: { id: string }[], expected: ReadonlySet<string>): boolean {
  return entries.length === expected.size && entries.every(({ id }) => expected.has(id));
}

export const useNavigationActivity = defineStore("navigationActivity", () => {
  const initializedFallback = new Set<string>();
  const heads = ref<ChannelMessageHead[]>([]);
  const seen = ref<Record<string, number>>({});
  const visible = ref(false);
  let activeGeneration = 0;
  let wakeCallback: ((options?: WakeOptions) => void) | undefined;
  let stopActiveSubscription: (() => void) | undefined;

  function isInitialized(): boolean {
    const key = appCacheKey("message-dots-initialized");
    const storage = browserStorage();
    return storage ? storage.getItem(key) === "1" : initializedFallback.has(key);
  }

  function markInitialized(): void {
    const key = appCacheKey("message-dots-initialized");
    const storage = browserStorage();
    if (storage) {
      storage.setItem(key, "1");
    } else {
      initializedFallback.add(key);
    }
  }

  function advance(key: string, seq: number) {
    const storage = browserStorage();
    const stored = Number(storage?.getItem(key)) || 0;
    const next = Math.max(stored, seen.value[key] ?? 0, seq);
    if (next !== seen.value[key]) {
      seen.value[key] = next;
    }
    if (next > stored) {
      storage?.setItem(key, String(next));
    }
  }

  function apply(rows: ChannelMessageHead[]) {
    const initialized = isInitialized();
    for (const row of rows) {
      advance(
        channelCacheKey(row.roomId, row.channelId, "seen-seq"),
        initialized ? 0 : row.latestSeq,
      );
    }
    if (!initialized) {
      markInitialized();
    }
    heads.value = rows;
  }

  const unread = computed(() => {
    const rooms = new Map<string, Set<string>>();
    for (const { roomId, channelId, latestSeq } of heads.value) {
      if (latestSeq <= (seen.value[channelCacheKey(roomId, channelId, "seen-seq")] ?? 0)) {
        continue;
      }
      const channels = rooms.get(roomId) ?? new Set<string>();
      channels.add(channelId);
      rooms.set(roomId, channels);
    }
    return rooms;
  });

  function presented(roomId: string, channelId: string, seq: number) {
    if (visible.value) {
      advance(channelCacheKey(roomId, channelId, "seen-seq"), seq);
    }
  }

  function wake(options?: WakeOptions) {
    wakeCallback?.(options);
  }

  function reset(): void {
    activeGeneration++;
    stopActiveSubscription?.();
    heads.value = [];
    seen.value = {};
    initializedFallback.clear();
  }

  function subscribe() {
    const rooms = useRoomsStore();
    const channels = useChannelsStore();
    const subscriptionGeneration = activeGeneration;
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
      stop();
    }
    const unsubscribeRevoked = onRemoteRevoked(() => {
      terminate();
    });
    stopActiveSubscription = stop;
    async function refresh(reset = false) {
      if (terminated || subscriptionGeneration !== activeGeneration) {
        return;
      }
      clearTimeout(timer);
      timer = undefined;
      if (reset) {
        pollMs = fastPollMs;
      }
      const remoteTarget: RemoteRevocationTarget = {
        instanceId: getActiveInstanceId(),
        generation: getRemoteSessionGeneration(),
      };
      const controller = new AbortController();
      request = controller;
      inFlight = true;
      try {
        const summary = await fetchChannelMessageHeadsSummary(controller.signal);
        if (
          !terminated &&
          subscriptionGeneration === activeGeneration &&
          !controller.signal.aborted
        ) {
          lastSuccessAt = Date.now();
          const stable =
            !reset &&
            summary.heads.length === heads.value.length &&
            summary.heads.every((row, index) => {
              const previous = heads.value[index];
              return (
                previous?.roomId === row.roomId &&
                previous.channelId === row.channelId &&
                previous.latestSeq === row.latestSeq
              );
            });
          pollMs = stable ? Math.min(maxPollMs, pollMs * 2) : fastPollMs;
          shouldPoll = summary.hasActiveAgents;
          apply(summary.heads);
          void reconcileDirectory(summary.heads);
        }
      } catch (caught) {
        if (
          !terminated &&
          subscriptionGeneration === activeGeneration &&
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
          subscriptionGeneration === activeGeneration &&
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
      if (terminated || subscriptionGeneration !== activeGeneration || !visible.value) {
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
  return { unread, visible, presented, subscribe, apply, wake, reset };
});
