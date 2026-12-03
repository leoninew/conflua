import { computed, ref } from "vue";
import { defineStore } from "pinia";
import { appCacheKey, channelCacheKey, roomCacheKey } from "@/services/cacheKeys";
import { fetchChannelMessageHeadsSummary, type ChannelMessageHead } from "@/services/channelApi";
import { browserStorage } from "@/services/storage";
import { useChannelsStore } from "@/stores/channels";
import { useRoomsStore } from "@/stores/rooms";

const fastPollMs = 5000;
const maxPollMs = 30000;

function sameIds(entries: { id: string }[], expected: ReadonlySet<string>): boolean {
  return entries.length === expected.size && entries.every(({ id }) => expected.has(id));
}

export const useNavigationActivity = defineStore("navigationActivity", () => {
  const storage = browserStorage();
  const initializedKey = appCacheKey("message-dots-initialized");
  let initialized = storage?.getItem(initializedKey) === "1";
  const heads = ref<ChannelMessageHead[]>([]);
  const seen = ref<Record<string, number>>({});
  const visible = ref(false);
  let wakeCallback: (() => void) | undefined;

  function advance(key: string, seq: number) {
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
    initialized ||= storage?.getItem(initializedKey) === "1";
    for (const row of rows) {
      advance(
        channelCacheKey(row.roomId, row.channelId, "seen-seq"),
        initialized ? 0 : row.latestSeq,
      );
    }
    if (!initialized) {
      initialized = true;
      storage?.setItem(initializedKey, "1");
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

  function wake() {
    wakeCallback?.();
  }

  function subscribe() {
    const rooms = useRoomsStore();
    const channels = useChannelsStore();
    let timer: ReturnType<typeof setTimeout> | undefined;
    let request: AbortController | undefined;
    let shouldPoll = false;
    let inFlight = false;
    let pollMs = fastPollMs;
    let wakePending = false;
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
    async function refresh(reset = false) {
      clearTimeout(timer);
      timer = undefined;
      if (reset) {
        pollMs = fastPollMs;
      }
      const controller = new AbortController();
      request = controller;
      inFlight = true;
      try {
        const summary = await fetchChannelMessageHeadsSummary(controller.signal);
        if (!controller.signal.aborted) {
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
      } catch {
        // Keep the last successful summary and polling state until the next wake/poll.
      } finally {
        if (request === controller) {
          inFlight = false;
          request = undefined;
        }
        if (!controller.signal.aborted && visible.value) {
          if (wakePending) {
            wakePending = false;
            void refresh(true);
          } else if (shouldPoll) {
            timer = setTimeout(() => void refresh(), pollMs);
          }
        }
      }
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
    function visibilityChanged() {
      stop();
      visible.value = document.visibilityState === "visible";
      if (visible.value) {
        void refresh(true);
      }
    }
    wakeCallback = () => {
      if (visible.value) {
        if (inFlight) {
          wakePending = true;
        } else {
          void refresh(true);
        }
      }
    };
    document.addEventListener("visibilitychange", visibilityChanged);
    visibilityChanged();
    return () => {
      wakeCallback = undefined;
      stop();
      document.removeEventListener("visibilitychange", visibilityChanged);
    };
  }
  return { unread, visible, presented, subscribe, apply, wake };
});
