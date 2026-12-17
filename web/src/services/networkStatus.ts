import { ref } from "vue";

const RECONNECTED_BANNER_DURATION_MS = 2500;

function readInitialOnline(): boolean {
  if (typeof navigator === "undefined" || typeof navigator.onLine !== "boolean") {
    return true;
  }
  return navigator.onLine;
}

const isOnline = ref<boolean>(readInitialOnline());
const reconnectedRecently = ref<boolean>(false);
const reconnectListeners = new Set<() => void>();

let reconnectedTimer: ReturnType<typeof setTimeout> | undefined;
let attachedWindow: Window | undefined;
let hasEventState = false;

function clearReconnectedTimer(): void {
  if (reconnectedTimer !== undefined) {
    clearTimeout(reconnectedTimer);
    reconnectedTimer = undefined;
  }
}

function handleOffline(): void {
  hasEventState = true;
  isOnline.value = false;
  clearReconnectedTimer();
  reconnectedRecently.value = false;
}

function handleOnline(): void {
  const wasOffline = !isOnline.value;
  hasEventState = true;
  isOnline.value = true;
  if (!wasOffline) {
    return;
  }
  reconnectedRecently.value = true;
  clearReconnectedTimer();
  reconnectedTimer = setTimeout(() => {
    reconnectedRecently.value = false;
    reconnectedTimer = undefined;
  }, RECONNECTED_BANNER_DURATION_MS);

  for (const listener of Array.from(reconnectListeners)) {
    try {
      listener();
    } catch {
      // Keep remaining reconnect subscribers running even if one fails.
    }
  }
}

function detachListeners(): void {
  if (attachedWindow && typeof attachedWindow.removeEventListener === "function") {
    attachedWindow.removeEventListener("online", handleOnline);
    attachedWindow.removeEventListener("offline", handleOffline);
  }
  attachedWindow = undefined;
}

function ensureListeners(): void {
  if (typeof window === "undefined" || typeof window.addEventListener !== "function") {
    return;
  }
  if (attachedWindow === window) {
    return;
  }
  detachListeners();
  attachedWindow = window;
  attachedWindow.addEventListener("online", handleOnline);
  attachedWindow.addEventListener("offline", handleOffline);
  if (!hasEventState) {
    isOnline.value = readInitialOnline();
  }
}

ensureListeners();

/** Returns singleton reactive network online status and recent-reconnect flag. */
export function useNetworkStatus() {
  ensureListeners();
  return {
    isOnline,
    reconnectedRecently,
  };
}

/** Subscribes to transitions from offline back to online and returns an unsubscribe handle. */
export function onNetworkReconnect(listener: () => void): () => void {
  ensureListeners();
  reconnectListeners.add(listener);
  return () => {
    reconnectListeners.delete(listener);
  };
}

/** Resets singleton network status, timers, and listeners for unit tests. */
export function resetNetworkStatusForTest(): void {
  clearReconnectedTimer();
  detachListeners();
  reconnectListeners.clear();
  hasEventState = false;
  isOnline.value = readInitialOnline();
  reconnectedRecently.value = false;
  ensureListeners();
}
