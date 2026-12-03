import { ref, watch } from "vue";

import type { MessageDescriptor } from "@/i18n";
import { describeApiError } from "@/services/api";
import { fetchTasks } from "@/services/taskApi";
import type { Task } from "@/services/taskApi";

export function useChannelTasks(channel: string | (() => string | undefined)) {
  const tasks = ref<Task[]>([]);
  const loading = ref(false);
  const saving = ref(false);
  const loadError = ref<MessageDescriptor>();
  const writeError = ref<MessageDescriptor>();
  let controller: AbortController | undefined;
  let disposed = false;
  let channelVersion = 0;
  const channelId = typeof channel === "function" ? channel : () => channel;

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

  const stop =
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
            void refresh();
          },
          { immediate: true, flush: "sync" },
        )
      : undefined;

  function dispose(): void {
    disposed = true;
    stop?.();
    controller?.abort();
  }

  return { tasks, loading, saving, loadError, writeError, refresh, mutate, dispose };
}
