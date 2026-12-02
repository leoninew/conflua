import { ref } from "vue";

import type { MessageDescriptor } from "@/i18n";
import { describeApiError } from "@/services/api";
import { fetchTasks } from "@/services/taskApi";
import type { Task } from "@/services/taskApi";

export function useChannelTasks(channelId: string) {
  const tasks = ref<Task[]>([]);
  const loading = ref(false);
  const saving = ref(false);
  const loadError = ref<MessageDescriptor>();
  const writeError = ref<MessageDescriptor>();
  let controller: AbortController | undefined;
  let disposed = false;

  async function refresh(): Promise<void> {
    if (disposed) {
      return;
    }
    controller?.abort();
    controller = new AbortController();
    const { signal } = controller;
    loading.value = true;
    loadError.value = undefined;
    try {
      const result = await fetchTasks(channelId, {}, signal);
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
    if (disposed || saving.value) {
      return false;
    }
    saving.value = true;
    writeError.value = undefined;
    try {
      await operation(channelId);
      await refresh();
      return !disposed;
    } catch (caught) {
      if (!disposed) {
        writeError.value = describeApiError(caught, "tasks.writeError");
      }
      return false;
    } finally {
      if (!disposed) {
        saving.value = false;
      }
    }
  }

  function dispose(): void {
    disposed = true;
    controller?.abort();
  }

  return { tasks, loading, saving, loadError, writeError, refresh, mutate, dispose };
}
