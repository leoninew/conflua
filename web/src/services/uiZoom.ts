import { computed, ref } from "vue";

import { clientCacheKey } from "@/services/cacheKeys";
import { isAndroidShell } from "@/services/capacitorShell";
import { isMobileViewport, isShortcutRecording } from "@/services/keyboardShortcuts";
import { browserStorage, readJSON, writeJSON } from "@/services/storage";

export const UI_ZOOM_STEPS = [85, 90, 95, 100, 105, 110, 115, 120, 125, 130] as const;
export const UI_ZOOM_MIN = 85;
export const UI_ZOOM_MAX = 130;
export const UI_ZOOM_DEFAULT = 100;

const zoom = ref<number>(UI_ZOOM_DEFAULT);
let zoomLoaded = false;
let activeKeydownCleanup: (() => void) | undefined;

/** Normalizes any candidate zoom value into [85, 130] snapped to UI_ZOOM_STEPS. */
export function normalizeUiZoom(value: unknown): number {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    return UI_ZOOM_DEFAULT;
  }
  const clamped = Math.min(UI_ZOOM_MAX, Math.max(UI_ZOOM_MIN, value));
  let closest: number = UI_ZOOM_STEPS[0];
  let minDistance = Math.abs(clamped - closest);
  for (const step of UI_ZOOM_STEPS) {
    const distance = Math.abs(clamped - step);
    if (distance < minDistance) {
      minDistance = distance;
      closest = step;
    }
  }
  return closest;
}

/** Applies the zoom percentage to document.documentElement and --ui-zoom cleanly. */
export function applyUiZoomToDocument(percent: number): void {
  if (typeof document === "undefined" || !document.documentElement?.style) {
    return;
  }
  const normalized = normalizeUiZoom(percent);
  document.documentElement.style.zoom = normalized === UI_ZOOM_DEFAULT ? "" : `${normalized}%`;
  document.documentElement.style.setProperty?.("--ui-zoom", String(normalized / 100));
}

function ensureZoomLoaded(): void {
  if (zoomLoaded) {
    return;
  }
  zoomLoaded = true;
  const storage = browserStorage();
  if (!storage) {
    zoom.value = UI_ZOOM_DEFAULT;
    return;
  }
  const stored = readJSON<unknown>(storage, clientCacheKey("ui-zoom"), UI_ZOOM_DEFAULT);
  zoom.value = normalizeUiZoom(stored);
}

function setZoom(percent: number): number {
  ensureZoomLoaded();
  const normalized = normalizeUiZoom(percent);
  zoom.value = normalized;
  zoomLoaded = true;
  const storage = browserStorage();
  if (storage) {
    try {
      writeJSON(storage, clientCacheKey("ui-zoom"), normalized);
    } catch {
      // Ignore storage quota or private-mode restrictions so in-memory zoom still applies.
    }
  }
  applyUiZoomToDocument(normalized);
  return normalized;
}

function stepZoom(delta: -1 | 1): number {
  ensureZoomLoaded();
  const currentIndex = UI_ZOOM_STEPS.indexOf(
    normalizeUiZoom(zoom.value) as (typeof UI_ZOOM_STEPS)[number],
  );
  const safeIndex = currentIndex === -1 ? UI_ZOOM_STEPS.indexOf(UI_ZOOM_DEFAULT) : currentIndex;
  const nextIndex = Math.min(UI_ZOOM_STEPS.length - 1, Math.max(0, safeIndex + delta));
  return setZoom(UI_ZOOM_STEPS[nextIndex]!);
}

/** Reactive client-scoped UI zoom controller persisted in localStorage. */
export function useUiZoom() {
  ensureZoomLoaded();
  return {
    zoom,
    canZoomIn: computed(() => zoom.value < UI_ZOOM_MAX),
    canZoomOut: computed(() => zoom.value > UI_ZOOM_MIN),
    isDefault: computed(() => zoom.value === UI_ZOOM_DEFAULT),
    setZoom,
    zoomIn: () => stepZoom(1),
    zoomOut: () => stepZoom(-1),
    resetZoom: () => setZoom(UI_ZOOM_DEFAULT),
  };
}

/** Initializes document UI zoom from storage and binds desktop Ctrl/Cmd + +/-/0 shortcuts. */
export function initUiZoom(): () => void {
  activeKeydownCleanup?.();
  activeKeydownCleanup = undefined;

  ensureZoomLoaded();
  applyUiZoomToDocument(zoom.value);

  if (typeof window === "undefined" || typeof window.addEventListener !== "function") {
    return () => {};
  }

  const targetWindow = window;
  const onKeydown = (event: KeyboardEvent): void => {
    if (event.isComposing || event.keyCode === 229) {
      return;
    }
    if (isShortcutRecording() || isAndroidShell() || isMobileViewport()) {
      return;
    }
    if (!(event.ctrlKey || event.metaKey) || event.altKey) {
      return;
    }
    if (
      event.code === "Equal" ||
      event.code === "NumpadAdd" ||
      event.key === "+" ||
      event.key === "="
    ) {
      event.preventDefault();
      stepZoom(1);
      return;
    }
    if (event.code === "Minus" || event.code === "NumpadSubtract" || event.key === "-") {
      event.preventDefault();
      stepZoom(-1);
      return;
    }
    if (
      !event.shiftKey &&
      (event.code === "Digit0" || event.code === "Numpad0" || event.key === "0")
    ) {
      event.preventDefault();
      setZoom(UI_ZOOM_DEFAULT);
    }
  };

  targetWindow.addEventListener("keydown", onKeydown);
  const cleanup = () => {
    if (typeof targetWindow.removeEventListener === "function") {
      targetWindow.removeEventListener("keydown", onKeydown);
    }
    if (activeKeydownCleanup === cleanup) {
      activeKeydownCleanup = undefined;
    }
  };
  activeKeydownCleanup = cleanup;
  return cleanup;
}

/** Resets singleton zoom state, document styling, and active keyboard listener for tests. */
export function resetUiZoomForTest(): void {
  activeKeydownCleanup?.();
  activeKeydownCleanup = undefined;
  zoomLoaded = false;
  zoom.value = UI_ZOOM_DEFAULT;
  applyUiZoomToDocument(UI_ZOOM_DEFAULT);
}
