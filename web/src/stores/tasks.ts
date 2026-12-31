import { ref, watch } from "vue";

import type { MessageDescriptor } from "@/i18n";
import { describeApiError } from "@/services/api";
import { fetchTasks } from "@/services/taskApi";
import type { Task } from "@/services/taskApi";

export interface UseChannelTasksOptions {
  enabled?: () => boolean;
  staleDebounceMs?: number;
}

const MAX_CACHED_CHANNELS = 20;
const DEFAULT_STALE_DEBOUNCE_MS = 80;

export function useChannelTasks(
  channel: string | (() => string | undefined),
  options: UseChannelTasksOptions = {},
) {
  const tasks = ref<Task[]>([]);
  const loading = ref(false);
  const saving = ref(false);
  const loadError = ref<MessageDescriptor>();
  const writeError = ref<MessageDescriptor>();
  const channelCache = new Map<string, Task[]>();
  const staleDebounceMs = options.staleDebounceMs ?? DEFAULT_STALE_DEBOUNCE_MS;
  let controller: AbortController | undefined;
  let staleTimer: ReturnType<typeof setTimeout> | undefined;
  let disposed = false;
  let channelVersion = 0;
  let loaded = false;
  let stale = false;
  const channelId = typeof channel === "function" ? channel : () => channel;
  const isEnabled = options.enabled ?? (() => true);

  function clearStaleTimer(): void {
    if (staleTimer !== undefined) {
      clearTimeout(staleTimer);
      staleTimer = undefined;
    }
  }

  function rememberChannelTasks(id: string, list: Task[]): void {
    channelCache.delete(id);
    channelCache.set(id, list);
    if (channelCache.size > MAX_CACHED_CHANNELS) {
      const oldest = channelCache.keys().next().value;
      if (oldest !== undefined) {
        channelCache.delete(oldest);
      }
    }
  }

  async function refresh(refreshOptions: { background?: boolean } = {}): Promise<void> {
    if (disposed) {
      return;
    }
    clearStaleTimer();
    controller?.abort();
    const id = channelId();
    if (!id) {
      return;
    }
    controller = new AbortController();
    const { signal } = controller;
    const isBackground = Boolean(refreshOptions.background);
    if (!isBackground) {
      loading.value = true;
    }
    loadError.value = undefined;
    try {
      const result = await fetchTasks(id, {}, signal);
      if (!signal.aborted) {
        tasks.value = result;
        rememberChannelTasks(id, result);
        loaded = true;
        stale = false;
      }
    } catch (caught) {
      if (!signal.aborted) {
        loadError.value = describeApiError(caught, "tasks.loadError");
      }
    } finally {
      if (!signal.aborted) {
        loading.value = false;
      }
    }
  }

  function markStale(): void {
    if (disposed || !channelId()) {
      return;
    }
    if (isEnabled()) {
      stale = false;
      if (staleDebounceMs <= 0) {
        void refresh({ background: loaded });
        return;
      }
      clearStaleTimer();
      staleTimer = setTimeout(() => {
        staleTimer = undefined;
        if (!disposed && isEnabled() && channelId()) {
          void refresh({ background: loaded });
        }
      }, staleDebounceMs);
    } else {
      stale = true;
    }
  }

  async function mutate(operation: (channelId: string) => Promise<unknown>): Promise<boolean> {
    const id = channelId();
    if (disposed || saving.value || !id) {
      return false;
    }
    const version = channelVersion;
    const isCurrent = () => !disposed && version === channelVersion;
    saving.value = true;
    writeError.value = undefined;
    try {
      await operation(id);
      if (!isCurrent()) {
        return false;
      }
      await refresh();
      return isCurrent();
    } catch (caught) {
      if (isCurrent()) {
        writeError.value = describeApiError(caught, "tasks.writeError");
      }
      return false;
    } finally {
      if (isCurrent()) {
        saving.value = false;
      }
    }
  }

  const stopChannel =
    typeof channel === "function"
      ? watch(
          channel,
          () => {
            channelVersion++;
            clearStaleTimer();
            controller?.abort();
            const nextId = channelId();
            const cached = nextId ? channelCache.get(nextId) : undefined;
            loading.value = false;
            saving.value = false;
            loadError.value = undefined;
            writeError.value = undefined;
            if (cached !== undefined) {
              tasks.value = cached;
              loaded = true;
              stale = true;
              if (isEnabled() && nextId) {
                void refresh({ background: true });
              }
            } else {
              tasks.value = [];
              loaded = false;
              stale = false;
              if (isEnabled() && nextId) {
                void refresh();
              }
            }
          },
          { immediate: true, flush: "sync" },
        )
      : undefined;

  const stopEnabled = options.enabled
    ? watch(
        isEnabled,
        (active) => {
          if (active && !disposed && channelId() && (!loaded || stale)) {
            void refresh({ background: loaded });
          }
        },
        { flush: "sync" },
      )
    : undefined;

  function dispose(): void {
    disposed = true;
    clearStaleTimer();
    stopChannel?.();
    stopEnabled?.();
    controller?.abort();
  }

  return { tasks, loading, saving, loadError, writeError, refresh, markStale, mutate, dispose };
}
