import { ref, watch } from "vue";

import type { MessageDescriptor } from "@/i18n";
import { describeApiError } from "@/services/api";
import { fetchTasks } from "@/services/taskApi";
import type { Task } from "@/services/taskApi";

export interface UseChannelTasksOptions {
  enabled?: () => boolean;
}

export function useChannelTasks(
  channel: string | (() => string | undefined),
  options: UseChannelTasksOptions = {},
) {
  const tasks = ref<Task[]>([]);
  const loading = ref(false);
  const saving = ref(false);
  const loadError = ref<MessageDescriptor>();
  const writeError = ref<MessageDescriptor>();
  let controller: AbortController | undefined;
  let disposed = false;
  let channelVersion = 0;
  let loaded = false;
  let stale = false;
  const channelId = typeof channel === "function" ? channel : () => channel;
  const isEnabled = options.enabled ?? (() => true);

  async function refresh(): Promise<void> {
    if (disposed) {
      return;
    }
    controller?.abort();
    const id = channelId();
    if (!id) {
      return;
    }
    controller = new AbortController();
    const { signal } = controller;
    loading.value = true;
    loadError.value = undefined;
    try {
      const result = await fetchTasks(id, {}, signal);
      if (!signal.aborted) {
        tasks.value = result;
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
      void refresh();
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
            controller?.abort();
            tasks.value = [];
            loading.value = false;
            saving.value = false;
            loadError.value = undefined;
            writeError.value = undefined;
            loaded = false;
            stale = false;
            if (isEnabled() && channelId()) {
              void refresh();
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
            void refresh();
          }
        },
        { flush: "sync" },
      )
    : undefined;

  function dispose(): void {
    disposed = true;
    stopChannel?.();
    stopEnabled?.();
    controller?.abort();
  }

  return { tasks, loading, saving, loadError, writeError, refresh, markStale, mutate, dispose };
}
