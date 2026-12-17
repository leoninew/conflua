import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { clientCacheKey } from "@/services/cacheKeys";
import { setShortcutRecording } from "@/services/keyboardShortcuts";
import {
  UI_ZOOM_DEFAULT,
  UI_ZOOM_MAX,
  UI_ZOOM_MIN,
  UI_ZOOM_STEPS,
  applyUiZoomToDocument,
  initUiZoom,
  normalizeUiZoom,
  resetUiZoomForTest,
  useUiZoom,
} from "@/services/uiZoom";

let androidShellMock = false;

vi.mock("@/services/capacitorShell", () => ({
  isAndroidShell: () => androidShellMock,
}));

function memoryStorage(): Storage {
  const values = new Map<string, string>();
  return {
    get length() {
      return values.size;
    },
    key: (index) => [...values.keys()][index] ?? null,
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => void values.set(key, value),
    removeItem: (key) => void values.delete(key),
    clear: () => values.clear(),
  };
}

function createFakeWindow(options: { mobileViewport?: boolean; localStorage?: Storage } = {}) {
  const listeners = new Map<string, Set<(event: KeyboardEvent) => void>>();
  return {
    localStorage: options.localStorage ?? memoryStorage(),
    matchMedia: (query: string) => ({
      matches: query.includes("720px") ? Boolean(options.mobileViewport) : false,
    }),
    addEventListener(type: string, fn: (event: KeyboardEvent) => void) {
      let set = listeners.get(type);
      if (!set) {
        set = new Set();
        listeners.set(type, set);
      }
      set.add(fn);
    },
    removeEventListener(type: string, fn: (event: KeyboardEvent) => void) {
      listeners.get(type)?.delete(fn);
    },
    dispatchKeydown(init: Partial<KeyboardEvent>) {
      const preventDefault = vi.fn();
      const event = {
        ctrlKey: false,
        metaKey: false,
        altKey: false,
        shiftKey: false,
        isComposing: false,
        keyCode: 0,
        key: "",
        code: "",
        preventDefault,
        ...init,
      } as unknown as KeyboardEvent;
      for (const fn of listeners.get("keydown") ?? []) {
        fn(event);
      }
      return { preventDefault };
    },
  };
}

function createFakeDocument() {
  const properties = new Map<string, string>();
  const style = {
    zoom: "",
    setProperty(name: string, value: string) {
      properties.set(name, value);
    },
    getPropertyValue(name: string) {
      return properties.get(name) ?? "";
    },
  };
  return {
    documentElement: { style },
    properties,
  };
}

describe("uiZoom", () => {
  beforeEach(() => {
    androidShellMock = false;
    setShortcutRecording(false);
    resetUiZoomForTest();
  });

  afterEach(() => {
    setShortcutRecording(false);
    resetUiZoomForTest();
    vi.unstubAllGlobals();
  });

  it("normalizes values into clamped discrete steps and updates document styles", () => {
    expect(UI_ZOOM_STEPS).toEqual([85, 90, 95, 100, 105, 110, 115, 120, 125, 130]);
    expect(normalizeUiZoom(undefined)).toBe(UI_ZOOM_DEFAULT);
    expect(normalizeUiZoom(Number.NaN)).toBe(UI_ZOOM_DEFAULT);
    expect(normalizeUiZoom("110")).toBe(UI_ZOOM_DEFAULT);
    expect(normalizeUiZoom(40)).toBe(UI_ZOOM_MIN);
    expect(normalizeUiZoom(200)).toBe(UI_ZOOM_MAX);
    expect(normalizeUiZoom(112)).toBe(110);
    expect(normalizeUiZoom(113)).toBe(115);

    // Safe no-op without document
    vi.stubGlobal("document", undefined);
    expect(() => applyUiZoomToDocument(115)).not.toThrow();

    const doc = createFakeDocument();
    vi.stubGlobal("document", doc);
    applyUiZoomToDocument(115);
    expect(doc.documentElement.style.zoom).toBe("115%");
    expect(doc.properties.get("--ui-zoom")).toBe("1.15");

    applyUiZoomToDocument(100);
    expect(doc.documentElement.style.zoom).toBe("");
    expect(doc.properties.get("--ui-zoom")).toBe("1");
  });

  it("persists zoom steps and respects bounds in useUiZoom", () => {
    const local = memoryStorage();
    local.setItem(clientCacheKey("ui-zoom"), "115");
    const win = createFakeWindow({ localStorage: local });
    const doc = createFakeDocument();
    vi.stubGlobal("window", win);
    vi.stubGlobal("document", doc);
    resetUiZoomForTest();

    const ctrl = useUiZoom();
    expect(ctrl.zoom.value).toBe(115);
    expect(ctrl.isDefault.value).toBe(false);
    expect(ctrl.canZoomIn.value).toBe(true);
    expect(ctrl.canZoomOut.value).toBe(true);

    expect(ctrl.zoomIn()).toBe(120);
    expect(local.getItem(clientCacheKey("ui-zoom"))).toBe("120");
    expect(doc.documentElement.style.zoom).toBe("120%");

    ctrl.setZoom(130);
    expect(ctrl.canZoomIn.value).toBe(false);
    expect(ctrl.zoomIn()).toBe(130);

    ctrl.resetZoom();
    expect(ctrl.zoom.value).toBe(100);
    expect(ctrl.isDefault.value).toBe(true);
    expect(doc.documentElement.style.zoom).toBe("");

    ctrl.setZoom(85);
    expect(ctrl.canZoomOut.value).toBe(false);
    expect(ctrl.zoomOut()).toBe(85);
  });

  it("handles Ctrl/Cmd + +/-/0 shortcuts and skips recording, IME, altKey, Android, and mobile viewports", () => {
    const local = memoryStorage();
    const win = createFakeWindow({ localStorage: local });
    const doc = createFakeDocument();
    vi.stubGlobal("window", win);
    vi.stubGlobal("document", doc);
    resetUiZoomForTest();

    const cleanup = initUiZoom();
    const ctrl = useUiZoom();
    expect(ctrl.zoom.value).toBe(100);

    // Zoom in via Ctrl+= and Cmd+NumpadAdd
    expect(
      win.dispatchKeydown({ ctrlKey: true, code: "Equal", key: "=" }).preventDefault,
    ).toHaveBeenCalledTimes(1);
    expect(ctrl.zoom.value).toBe(105);
    expect(
      win.dispatchKeydown({ metaKey: true, code: "NumpadAdd", key: "+" }).preventDefault,
    ).toHaveBeenCalledTimes(1);
    expect(ctrl.zoom.value).toBe(110);

    // Zoom out via Ctrl+- and NumpadSubtract
    expect(
      win.dispatchKeydown({ ctrlKey: true, code: "Minus", key: "-" }).preventDefault,
    ).toHaveBeenCalledTimes(1);
    expect(ctrl.zoom.value).toBe(105);

    // Shift+0 does not reset, Ctrl+0 resets
    expect(
      win.dispatchKeydown({ ctrlKey: true, shiftKey: true, code: "Digit0", key: ")" })
        .preventDefault,
    ).not.toHaveBeenCalled();
    expect(ctrl.zoom.value).toBe(105);
    expect(
      win.dispatchKeydown({ ctrlKey: true, code: "Digit0", key: "0" }).preventDefault,
    ).toHaveBeenCalledTimes(1);
    expect(ctrl.zoom.value).toBe(100);

    // Guard against Alt, IME composition, and shortcut recording
    expect(
      win.dispatchKeydown({ ctrlKey: true, altKey: true, code: "Equal", key: "=" }).preventDefault,
    ).not.toHaveBeenCalled();
    expect(
      win.dispatchKeydown({ ctrlKey: true, isComposing: true, code: "Equal", key: "=" })
        .preventDefault,
    ).not.toHaveBeenCalled();
    setShortcutRecording(true);
    expect(
      win.dispatchKeydown({ ctrlKey: true, code: "Equal", key: "=" }).preventDefault,
    ).not.toHaveBeenCalled();
    setShortcutRecording(false);

    // Guard against Android shell
    androidShellMock = true;
    expect(
      win.dispatchKeydown({ ctrlKey: true, code: "Equal", key: "=" }).preventDefault,
    ).not.toHaveBeenCalled();
    androidShellMock = false;
    cleanup();

    // Guard against mobile viewport (<= 720px)
    const mobileWin = createFakeWindow({ mobileViewport: true });
    vi.stubGlobal("window", mobileWin);
    resetUiZoomForTest();
    const cleanupMobile = initUiZoom();
    expect(
      mobileWin.dispatchKeydown({ ctrlKey: true, code: "Equal", key: "=" }).preventDefault,
    ).not.toHaveBeenCalled();
    expect(useUiZoom().zoom.value).toBe(100);
    cleanupMobile();
  });
});
