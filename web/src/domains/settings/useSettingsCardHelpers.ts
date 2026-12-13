import { getCurrentScope, onScopeDispose, ref } from "vue";

import { copyText } from "@/utils/clipboard";

export function useAsyncCardAction(options?: { onFinally?: () => void }) {
  const busy = ref(false);
  const actionError = ref("");

  async function run(action: () => Promise<void>): Promise<void> {
    if (busy.value) {
      return;
    }
    busy.value = true;
    actionError.value = "";
    try {
      await action();
    } catch (caught) {
      actionError.value = caught instanceof Error ? caught.message : String(caught);
    } finally {
      busy.value = false;
      options?.onFinally?.();
    }
  }

  return {
    busy,
    actionError,
    run,
  };
}

export function useTimedCopy(resetMs = 1500) {
  const copiedValue = ref("");
  let timer: ReturnType<typeof setTimeout> | undefined;

  function clearTimer(): void {
    if (timer !== undefined) {
      clearTimeout(timer);
      timer = undefined;
    }
  }

  if (getCurrentScope()) {
    onScopeDispose(clearTimer);
  }

  async function copy(value: string): Promise<void> {
    await copyText(value);
    copiedValue.value = value;
    clearTimer();
    timer = setTimeout(() => {
      copiedValue.value = "";
      timer = undefined;
    }, resetMs);
  }

  return {
    copiedValue,
    copy,
  };
}
