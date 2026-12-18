import { computed, ref } from "vue";

import type { MessageDescriptor } from "@/i18n";
import { describeApiError, isSessionCloseFailure } from "@/services/api";
import type { SessionCloseFailure } from "@/services/api";

export const DEFAULT_EXIT_FORCE_TIMEOUT_MS = 3000;

export type DesktopExitRequest = {
  activeSessionCount: number;
};

export type DesktopExitResult = {
  status: "closing" | "partial";
  failures: SessionCloseFailure[];
};

export type DesktopExitDialogOptions = {
  forceTimeoutMs?: number;
};

export type PyWebViewExitApi = {
  confirm_exit?: (closeSessions: boolean) => Promise<unknown> | unknown;
  force_exit?: () => Promise<unknown> | unknown;
  cancel_exit?: () => Promise<unknown> | unknown;
};

declare global {
  interface PyWebViewApi {
    confirm_exit?: (closeSessions: boolean) => Promise<unknown> | unknown;
    force_exit?: () => Promise<unknown> | unknown;
    cancel_exit?: () => Promise<unknown> | unknown;
  }

  interface Window {
    __confluaRequestDesktopExit?: (payload: DesktopExitRequest) => boolean;
    pywebview?: {
      api?: PyWebViewApi;
    };
  }
}

function normalizeActiveSessionCount(value: unknown): number {
  return typeof value === "number" && Number.isFinite(value) && value >= 0 ? Math.trunc(value) : 0;
}

function parseDesktopExitResult(value: unknown): DesktopExitResult {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    throw new Error("Invalid desktop exit response.");
  }
  const record = value as Record<string, unknown>;
  if (record.status !== "closing" && record.status !== "partial") {
    throw new Error("Invalid desktop exit status.");
  }
  if (!Array.isArray(record.failures) || !record.failures.every(isSessionCloseFailure)) {
    throw new Error("Invalid desktop exit failures.");
  }
  if (record.status === "partial" && record.failures.length === 0) {
    throw new Error("Partial desktop exit response requires failure details.");
  }
  return {
    status: record.status,
    failures: record.failures,
  };
}

function getPyWebViewApi(): PyWebViewExitApi | undefined {
  return typeof window !== "undefined" ? window.pywebview?.api : undefined;
}

export function registerDesktopExitHandler(
  handler: (payload: DesktopExitRequest) => boolean | void,
): () => void {
  if (typeof window === "undefined") {
    return () => {};
  }
  const listener = (payload: DesktopExitRequest): boolean => {
    const count = normalizeActiveSessionCount(payload?.activeSessionCount);
    return handler({ activeSessionCount: count }) !== false;
  };
  window.__confluaRequestDesktopExit = listener;
  return () => {
    if (window.__confluaRequestDesktopExit === listener) {
      delete window.__confluaRequestDesktopExit;
    }
  };
}

export async function confirmDesktopExit(closeSessions: boolean): Promise<DesktopExitResult> {
  const api = getPyWebViewApi();
  if (typeof api?.confirm_exit !== "function") {
    throw new Error("Desktop exit bridge is unavailable.");
  }
  return parseDesktopExitResult(await api.confirm_exit(closeSessions));
}

export async function forceDesktopExit(): Promise<DesktopExitResult> {
  const api = getPyWebViewApi();
  if (typeof api?.force_exit !== "function") {
    throw new Error("Desktop exit bridge is unavailable.");
  }
  return parseDesktopExitResult(await api.force_exit());
}

export async function cancelDesktopExit(): Promise<void> {
  const api = getPyWebViewApi();
  if (typeof api?.cancel_exit !== "function") {
    return;
  }
  const result = await api.cancel_exit();
  if (result !== undefined) {
    if (
      !result ||
      typeof result !== "object" ||
      Array.isArray(result) ||
      (result as Record<string, unknown>).status !== "cancelled"
    ) {
      throw new Error("Invalid desktop exit cancel response.");
    }
  }
}

export function useDesktopExitDialog(options: DesktopExitDialogOptions = {}) {
  const forceTimeoutMs = options.forceTimeoutMs ?? DEFAULT_EXIT_FORCE_TIMEOUT_MS;
  const open = ref(false);
  const activeSessionCount = ref(0);
  const closeSessions = ref(false);
  const confirming = ref(false);
  const forcing = ref(false);
  const busy = computed(() => confirming.value || forcing.value);
  const error = ref<MessageDescriptor | null>(null);
  const failures = ref<SessionCloseFailure[]>([]);
  const allowForceExit = ref(false);
  let unregister: (() => void) | undefined;
  let forceTimer: ReturnType<typeof setTimeout> | undefined;

  function clearForceTimer(): void {
    if (forceTimer !== undefined) {
      clearTimeout(forceTimer);
      forceTimer = undefined;
    }
  }

  function requestExit(payload: DesktopExitRequest): boolean {
    const count = normalizeActiveSessionCount(payload?.activeSessionCount);
    if (open.value) {
      if (!busy.value && !allowForceExit.value) {
        activeSessionCount.value = count;
      }
      return true;
    }
    clearForceTimer();
    activeSessionCount.value = count;
    closeSessions.value = false;
    confirming.value = false;
    forcing.value = false;
    error.value = null;
    failures.value = [];
    allowForceExit.value = false;
    open.value = true;
    return true;
  }

  function mount(): () => void {
    unregister?.();
    unregister = registerDesktopExitHandler(requestExit);
    return unmount;
  }

  function unmount(): void {
    clearForceTimer();
    unregister?.();
    unregister = undefined;
  }

  async function confirmExit(): Promise<void> {
    if (!open.value || confirming.value || forcing.value || allowForceExit.value) {
      return;
    }
    clearForceTimer();
    confirming.value = true;
    error.value = null;
    forceTimer = setTimeout(() => {
      forceTimer = undefined;
      if (open.value && confirming.value && !forcing.value) {
        allowForceExit.value = true;
      }
    }, forceTimeoutMs);
    try {
      const result = await confirmDesktopExit(closeSessions.value);
      clearForceTimer();
      if (!open.value || forcing.value) {
        return;
      }
      if (result.status === "partial") {
        failures.value = result.failures;
        allowForceExit.value = true;
        confirming.value = false;
      }
    } catch (caught) {
      clearForceTimer();
      if (!open.value || forcing.value) {
        return;
      }
      failures.value = [];
      allowForceExit.value = true;
      confirming.value = false;
      error.value = describeApiError(caught, "desktopExit.exitFailed");
    }
  }

  async function forceExit(): Promise<void> {
    if (!open.value || forcing.value) {
      return;
    }
    clearForceTimer();
    forcing.value = true;
    error.value = null;
    try {
      const result = await forceDesktopExit();
      if (!open.value) {
        return;
      }
      if (result.status !== "closing") {
        failures.value = result.failures;
        allowForceExit.value = true;
        forcing.value = false;
        error.value = { key: "desktopExit.exitFailed" };
      }
    } catch (caught) {
      if (!open.value) {
        return;
      }
      allowForceExit.value = true;
      forcing.value = false;
      error.value = describeApiError(caught, "desktopExit.exitFailed");
    }
  }

  function cancel(): void {
    if (busy.value) {
      return;
    }
    clearForceTimer();
    open.value = false;
    error.value = null;
    failures.value = [];
    allowForceExit.value = false;
    void cancelDesktopExit().catch(() => {});
  }

  return {
    open,
    activeSessionCount,
    closeSessions,
    confirming,
    forcing,
    busy,
    error,
    failures,
    allowForceExit,
    requestExit,
    mount,
    unmount,
    confirmExit,
    forceExit,
    cancel,
  };
}
