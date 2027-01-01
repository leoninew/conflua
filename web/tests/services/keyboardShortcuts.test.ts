import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { effectScope } from "vue";

import { clientCacheKey } from "@/services/cacheKeys";
import {
  PC_SHORTCUTS,
  captureShortcutFromEvent,
  clearShortcutBinding,
  findShortcutConflict,
  formatAriaKeyshortcuts,
  formatShortcutComboKeys,
  formatShortcutComboText,
  formatShortcutKeys,
  formatShortcutText,
  getDefaultShortcutBinding,
  getEffectiveShortcutBinding,
  hasAnyShortcutOverrides,
  hasBlockingModalOpen,
  isShortcutCustomized,
  isShortcutRecording,
  loadStoredShortcutOverrides,
  matchesShortcutEvent,
  registerKeyboardShortcut,
  reloadKeyboardShortcutsFromStorage,
  resetAllShortcuts,
  resetKeyboardShortcutsForTest,
  resetShortcutBinding,
  setShortcutBinding,
  setShortcutRecording,
  useKeyboardShortcut,
  type ShortcutId,
} from "@/services/keyboardShortcuts";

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

function makeKeyEvent(
  overrides: Partial<{
    code: string;
    key: string;
    ctrlKey: boolean;
    metaKey: boolean;
    shiftKey: boolean;
    altKey: boolean;
    repeat: boolean;
    isComposing: boolean;
    keyCode: number;
  }> = {},
): KeyboardEvent & { defaultPrevented: boolean; propagationStopped: boolean } {
  const event = {
    code: "",
    key: "",
    ctrlKey: false,
    metaKey: false,
    shiftKey: false,
    altKey: false,
    repeat: false,
    isComposing: false,
    keyCode: 0,
    defaultPrevented: false,
    propagationStopped: false,
    preventDefault() {
      event.defaultPrevented = true;
    },
    stopPropagation() {
      event.propagationStopped = true;
    },
    ...overrides,
  };
  return event as unknown as KeyboardEvent & {
    defaultPrevented: boolean;
    propagationStopped: boolean;
  };
}

describe("keyboardShortcuts", () => {
  let localStorageMock: Storage;
  let keydownListeners: Array<(event: KeyboardEvent) => void>;
  let mobileMatches = false;
  let activeModalCount = 0;

  beforeEach(() => {
    localStorageMock = memoryStorage();
    keydownListeners = [];
    mobileMatches = false;
    activeModalCount = 0;

    vi.stubGlobal("window", {
      localStorage: localStorageMock,
      matchMedia: (query: string) => ({
        matches: query.includes("720px") ? mobileMatches : false,
        media: query,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
      addEventListener: (type: string, handler: (event: KeyboardEvent) => void) => {
        if (type === "keydown") {
          keydownListeners.push(handler);
        }
      },
      removeEventListener: (type: string, handler: (event: KeyboardEvent) => void) => {
        if (type === "keydown") {
          keydownListeners = keydownListeners.filter((item) => item !== handler);
        }
      },
    });

    vi.stubGlobal("navigator", {
      platform: "Win32",
      userAgent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64)",
    });

    vi.stubGlobal("document", {
      querySelector: (selector: string) =>
        selector.includes('[role="dialog"][data-state="open"]') && activeModalCount > 0
          ? ({} as Element)
          : null,
    });

    resetKeyboardShortcutsForTest();
  });

  afterEach(() => {
    resetKeyboardShortcutsForTest();
    vi.unstubAllGlobals();
  });

  function dispatchKeydown(event: KeyboardEvent): void {
    for (const listener of [...keydownListeners]) {
      listener(event);
    }
  }

  it("defines all 14 PC shortcuts aligned with the rev2 default binding table", () => {
    expect(PC_SHORTCUTS).toHaveLength(14);

    const expected: Record<ShortcutId, { win: string; mac: string; code: string }> = {
      "switch-project": { win: "Ctrl + K", mac: "⌘K", code: "KeyK" },
      "switch-device": { win: "Ctrl + J", mac: "⌘J", code: "KeyJ" },
      "shuttle-project-device": { win: "Ctrl + Shift + K", mac: "⌘⇧K", code: "KeyK" },
      "prev-channel": { win: "Ctrl + [", mac: "⌘[", code: "BracketLeft" },
      "next-channel": { win: "Ctrl + ]", mac: "⌘]", code: "BracketRight" },
      "focus-composer": { win: "Ctrl + I", mac: "⌘I", code: "KeyI" },
      "search-messages": { win: "Ctrl + F", mac: "⌘F", code: "KeyF" },
      "switch-tab-chat": { win: "Alt + 1", mac: "⌥1", code: "Digit1" },
      "switch-tab-tasks": { win: "Alt + 2", mac: "⌥2", code: "Digit2" },
      "toggle-left-sidebar": { win: "Ctrl + B", mac: "⌘B", code: "KeyB" },
      "toggle-right-panel": { win: "Ctrl + \\", mac: "⌘\\", code: "Backslash" },
      "toggle-assistant": { win: "Ctrl + Shift + A", mac: "⌘⇧A", code: "KeyA" },
      "open-settings": { win: "Ctrl + ,", mac: "⌘,", code: "Comma" },
      "show-shortcuts": { win: "Ctrl + /", mac: "⌘/", code: "Slash" },
    };

    for (const [id, spec] of Object.entries(expected) as Array<
      [ShortcutId, { win: string; mac: string; code: string }]
    >) {
      const def = getDefaultShortcutBinding(id);
      expect(def.code).toBe(spec.code);
      expect(formatShortcutText(id, false)).toBe(spec.win);
      expect(formatShortcutText(id, true)).toBe(spec.mac);
    }

    expect(
      formatShortcutComboKeys({ code: "KeyK", keyFallback: "k", mod: true, shift: true }, false),
    ).toEqual(["Ctrl", "Shift", "K"]);
    expect(
      formatShortcutComboKeys({ code: "KeyK", keyFallback: "k", mod: true, shift: true }, true),
    ).toEqual(["⌘", "⇧", "K"]);
    expect(formatShortcutComboText({ code: "Digit1", keyFallback: "1", alt: true }, false)).toBe(
      "Alt + 1",
    );
    expect(formatAriaKeyshortcuts("switch-project", false)).toBe("Control+K");
    expect(formatAriaKeyshortcuts("switch-project", true)).toBe("Meta+K");
    expect(formatAriaKeyshortcuts("switch-tab-chat", false)).toBe("Alt+1");
  });

  it("supports custom overrides, null cancellation, conflict detection/replacement, and resets", () => {
    expect(hasAnyShortcutOverrides()).toBe(false);
    expect(isShortcutCustomized("focus-composer")).toBe(false);

    // Conflict with existing binding ("switch-device" uses Ctrl+J)
    expect(
      findShortcutConflict({ code: "KeyJ", keyFallback: "j", mod: true }, "focus-composer"),
    ).toBe("switch-device");
    expect(
      setShortcutBinding("focus-composer", { code: "KeyJ", keyFallback: "j", mod: true }),
    ).toEqual({
      ok: false,
      conflictId: "switch-device",
    });

    // Replace conflict disables the previous owner ("switch-device" -> null)
    expect(
      setShortcutBinding(
        "focus-composer",
        { code: "KeyJ", keyFallback: "j", mod: true },
        { replaceConflict: true },
      ),
    ).toEqual({
      ok: true,
      clearedConflictId: "switch-device",
    });

    expect(getEffectiveShortcutBinding("focus-composer")).toEqual({
      code: "KeyJ",
      keyFallback: "j",
      mod: true,
    });
    expect(getEffectiveShortcutBinding("switch-device")).toBeNull();
    expect(isShortcutCustomized("focus-composer")).toBe(true);
    expect(isShortcutCustomized("switch-device")).toBe(true);
    expect(hasAnyShortcutOverrides()).toBe(true);

    // Cancelled shortcut formats cleanly to empty/undefined
    expect(formatShortcutKeys("switch-device", false)).toEqual([]);
    expect(formatShortcutText("switch-device", false)).toBe("");
    expect(formatAriaKeyshortcuts("switch-device", false)).toBeUndefined();

    // Persisted in clientCacheKey("keyboard-shortcuts") and survives reload
    const stored = JSON.parse(
      localStorageMock.getItem(clientCacheKey("keyboard-shortcuts")) ?? "{}",
    );
    expect(stored["switch-device"]).toBeNull();
    expect(stored["focus-composer"]).toEqual({ code: "KeyJ", keyFallback: "j", mod: true });

    reloadKeyboardShortcutsFromStorage();
    expect(getEffectiveShortcutBinding("switch-device")).toBeNull();
    expect(formatShortcutText("focus-composer", false)).toBe("Ctrl + J");

    // Direct clearShortcutBinding
    clearShortcutBinding("open-settings");
    expect(getEffectiveShortcutBinding("open-settings")).toBeNull();
    expect(formatShortcutText("open-settings", false)).toBe("");

    // Resetting focus-composer back to Ctrl+I deletes its override
    expect(resetShortcutBinding("focus-composer")).toEqual({ ok: true });
    expect(isShortcutCustomized("focus-composer")).toBe(false);

    // Conflict when resetting an item whose default was taken by another custom binding
    expect(
      setShortcutBinding("search-messages", { code: "KeyJ", keyFallback: "j", mod: true }),
    ).toEqual({
      ok: true,
    });
    expect(resetShortcutBinding("switch-device")).toEqual({
      ok: false,
      conflictId: "search-messages",
    });
    expect(resetShortcutBinding("switch-device", { replaceConflict: true })).toEqual({
      ok: true,
      clearedConflictId: "search-messages",
    });
    expect(isShortcutCustomized("switch-device")).toBe(false);
    expect(getEffectiveShortcutBinding("search-messages")).toBeNull();

    // Reset all removes storage key
    resetAllShortcuts();
    expect(hasAnyShortcutOverrides()).toBe(false);
    expect(localStorageMock.getItem(clientCacheKey("keyboard-shortcuts"))).toBeNull();
  });

  it("strictly validates stored overrides on load and discards invalid entries", () => {
    const key = clientCacheKey("keyboard-shortcuts");
    localStorageMock.setItem(
      key,
      JSON.stringify({
        "unknown-action": { code: "KeyP", keyFallback: "p", mod: true },
        "switch-project": { code: "KeyK", keyFallback: "k", mod: true }, // matches default -> omit
        "switch-device": null, // valid cancel
        "focus-composer": { code: "KeyL", keyFallback: "l" }, // missing modifier -> discard
        "search-messages": { code: "KeyW", keyFallback: "w", mod: true }, // reserved browser -> discard
        "open-settings": "not-an-object", // malformed -> discard
        "show-shortcuts": { code: "KeyM", keyFallback: "m", mod: true }, // valid custom
      }),
    );

    const loaded = loadStoredShortcutOverrides();
    expect(loaded).toEqual({
      "switch-device": null,
      "show-shortcuts": { code: "KeyM", keyFallback: "m", mod: true },
    });
  });

  it("validates captured keyboard events for recording", () => {
    expect(
      captureShortcutFromEvent(
        makeKeyEvent({ code: "ControlLeft", key: "Control", ctrlKey: true }),
        false,
      ),
    ).toEqual({
      ok: false,
      reason: "modifier_only",
    });
    expect(captureShortcutFromEvent(makeKeyEvent({ code: "KeyA", key: "a" }), false)).toEqual({
      ok: false,
      reason: "missing_modifier",
    });
    expect(
      captureShortcutFromEvent(
        makeKeyEvent({ code: "ArrowUp", key: "ArrowUp", shiftKey: true }),
        false,
      ),
    ).toEqual({
      ok: false,
      reason: "missing_modifier",
    });
    expect(
      captureShortcutFromEvent(
        makeKeyEvent({ code: "Escape", key: "Escape", ctrlKey: true }),
        false,
      ),
    ).toEqual({
      ok: false,
      reason: "unsupported_key",
    });
    expect(
      captureShortcutFromEvent(makeKeyEvent({ code: "Space", key: " ", ctrlKey: true }), false),
    ).toEqual({
      ok: false,
      reason: "unsupported_key",
    });
    expect(
      captureShortcutFromEvent(makeKeyEvent({ code: "Dead", key: "Dead", ctrlKey: true }), false),
    ).toEqual({
      ok: false,
      reason: "unsupported_key",
    });
    expect(
      captureShortcutFromEvent(makeKeyEvent({ code: "KeyW", key: "w", ctrlKey: true }), false),
    ).toEqual({
      ok: false,
      reason: "reserved_browser",
    });
    expect(
      captureShortcutFromEvent(
        makeKeyEvent({ code: "KeyT", key: "t", metaKey: true, shiftKey: true }),
        true,
      ),
    ).toEqual({
      ok: false,
      reason: "reserved_browser",
    });
    expect(
      captureShortcutFromEvent(makeKeyEvent({ code: "Tab", key: "Tab", ctrlKey: true }), false),
    ).toEqual({
      ok: false,
      reason: "reserved_browser",
    });

    // Valid Windows/Linux & macOS captures
    expect(
      captureShortcutFromEvent(makeKeyEvent({ code: "KeyP", key: "p", ctrlKey: true }), false),
    ).toEqual({
      ok: true,
      combo: { code: "KeyP", keyFallback: "p", mod: true },
    });
    expect(
      captureShortcutFromEvent(makeKeyEvent({ code: "Digit3", key: "£", altKey: true }), true),
    ).toEqual({
      ok: true,
      combo: { code: "Digit3", keyFallback: "3", alt: true },
    });
  });

  it("matches physical code, falls back when code is empty, and ignores IME/repeat/wrong platform modifiers", () => {
    const slashCombo = getDefaultShortcutBinding("show-shortcuts");
    // Physical Slash even when IME / shifted character differs
    expect(
      matchesShortcutEvent(
        makeKeyEvent({ code: "Slash", key: "、", ctrlKey: true }),
        slashCombo,
        false,
      ),
    ).toBe(true);
    // Empty code falls back to keyFallback
    expect(
      matchesShortcutEvent(makeKeyEvent({ code: "", key: "/", ctrlKey: true }), slashCombo, false),
    ).toBe(true);
    // IME composition / keyCode 229 / repeat blocked
    expect(
      matchesShortcutEvent(
        makeKeyEvent({ code: "Slash", key: "/", ctrlKey: true, isComposing: true }),
        slashCombo,
        false,
      ),
    ).toBe(false);
    expect(
      matchesShortcutEvent(
        makeKeyEvent({ code: "Slash", key: "/", ctrlKey: true, keyCode: 229 }),
        slashCombo,
        false,
      ),
    ).toBe(false);
    expect(
      matchesShortcutEvent(
        makeKeyEvent({ code: "Slash", key: "/", ctrlKey: true, repeat: true }),
        slashCombo,
        false,
      ),
    ).toBe(false);
    // macOS requires metaKey, rejects ctrlKey
    expect(
      matchesShortcutEvent(
        makeKeyEvent({ code: "Slash", key: "/", ctrlKey: true }),
        slashCombo,
        true,
      ),
    ).toBe(false);
    expect(
      matchesShortcutEvent(
        makeKeyEvent({ code: "Slash", key: "/", metaKey: true }),
        slashCombo,
        true,
      ),
    ).toBe(true);
  });

  it("dispatches with priority, skips cancelled shortcuts, and enforces recording/mobile/android/modal guards", () => {
    const calls: string[] = [];
    const scope = effectScope();

    scope.run(() => {
      useKeyboardShortcut("open-settings", () => {
        calls.push("open-settings");
      });
      useKeyboardShortcut(
        "show-shortcuts",
        () => {
          calls.push("show-shortcuts");
        },
        { allowWhenModalOpen: () => activeModalCount > 0 },
      );
    });

    expect(keydownListeners).toHaveLength(1);

    // Normal dispatch
    const settingsEvent = makeKeyEvent({ code: "Comma", key: ",", ctrlKey: true });
    dispatchKeydown(settingsEvent);
    expect(calls).toEqual(["open-settings"]);
    expect(settingsEvent.defaultPrevented).toBe(true);
    expect(settingsEvent.propagationStopped).toBe(true);

    // Cancelled shortcut does not fire
    clearShortcutBinding("open-settings");
    const cancelledEvent = makeKeyEvent({ code: "Comma", key: ",", ctrlKey: true });
    dispatchKeydown(cancelledEvent);
    expect(calls).toEqual(["open-settings"]);
    expect(cancelledEvent.defaultPrevented).toBe(false);
    resetAllShortcuts();

    // Recording lock suppresses all shortcuts
    setShortcutRecording(true);
    expect(isShortcutRecording()).toBe(true);
    dispatchKeydown(makeKeyEvent({ code: "Comma", key: ",", ctrlKey: true }));
    expect(calls).toEqual(["open-settings"]);
    setShortcutRecording(false);

    // Mobile viewport suppresses shortcuts
    mobileMatches = true;
    dispatchKeydown(makeKeyEvent({ code: "Comma", key: ",", ctrlKey: true }));
    expect(calls).toEqual(["open-settings"]);
    mobileMatches = false;

    // Android shell suppresses shortcuts
    (window as unknown as Record<string, unknown>).__confluaAndroidShell = {
      getShellInfo: () => JSON.stringify({ platform: "android" }),
    };
    dispatchKeydown(makeKeyEvent({ code: "Comma", key: ",", ctrlKey: true }));
    expect(calls).toEqual(["open-settings"]);
    delete (window as unknown as Record<string, unknown>).__confluaAndroidShell;

    // Blocking modal blocks open-settings, allows show-shortcuts (self-toggle)
    activeModalCount = 1;
    expect(hasBlockingModalOpen()).toBe(true);
    dispatchKeydown(makeKeyEvent({ code: "Comma", key: ",", ctrlKey: true }));
    dispatchKeydown(makeKeyEvent({ code: "Slash", key: "/", ctrlKey: true }));
    expect(calls).toEqual(["open-settings", "show-shortcuts"]);
    activeModalCount = 0;

    // Higher priority wins over lower priority
    const stopLow = registerKeyboardShortcut(
      "switch-project",
      () => {
        calls.push("low");
      },
      { priority: 1 },
    );
    const stopHigh = registerKeyboardShortcut(
      "switch-project",
      () => {
        calls.push("high");
      },
      { priority: 10 },
    );
    dispatchKeydown(makeKeyEvent({ code: "KeyK", key: "k", ctrlKey: true }));
    expect(calls).toEqual(["open-settings", "show-shortcuts", "high"]);

    stopHigh();
    stopLow();
    scope.stop();
    expect(keydownListeners).toHaveLength(0);
  });
});
