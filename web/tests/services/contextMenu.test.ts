import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { toRaw } from "vue";

import {
  CONTEXT_MENU_TARGET_CLASS,
  closeContextMenu,
  computeContextMenuPosition,
  computeSubmenuPosition,
  isContextMenuDismissEvent,
  isContextMenuEnabled,
  isContextMenuOpen,
  isInteractionInContextMenuHost,
  markContextMenuDismissEvent,
  normalizeContextMenuItems,
  onContextMenuOpen,
  openContextMenu,
  openContextMenuFromEvent,
  openContextMenuFromKeyboard,
  resetContextMenuForTest,
  useContextMenu,
  type ContextMenuItem,
} from "@/services/contextMenu";

function makeMockElement(options?: {
  rect?: { left: number; top: number; width: number; height: number };
  connected?: boolean;
}) {
  const classes = new Set<string>();
  const rect = options?.rect ?? { left: 100, top: 200, width: 120, height: 32 };
  const focus = vi.fn();
  const el = {
    isConnected: options?.connected ?? true,
    classList: {
      add: (name: string) => {
        classes.add(name);
      },
      remove: (name: string) => {
        classes.delete(name);
      },
      contains: (name: string) => classes.has(name),
    },
    getBoundingClientRect: () => ({
      left: rect.left,
      top: rect.top,
      right: rect.left + rect.width,
      bottom: rect.top + rect.height,
      width: rect.width,
      height: rect.height,
    }),
    focus,
  };
  return {
    el: el as unknown as HTMLElement,
    classes,
    focus,
  };
}

class FakePointerEvent {
  type: string;
  bubbles: boolean;
  cancelable: boolean;
  button: number;
  pointerType: string;

  constructor(type: string, init: PointerEventInit = {}) {
    this.type = type;
    this.bubbles = Boolean(init.bubbles);
    this.cancelable = Boolean(init.cancelable);
    this.button = init.button ?? 0;
    this.pointerType = init.pointerType ?? "";
  }
}

describe("contextMenu service", () => {
  let mobileMatches = false;
  let coarseMatches = false;
  let windowDispatchEvent: ReturnType<typeof vi.fn>;
  let bodyDispatchEvent: ReturnType<typeof vi.fn>;
  let openMenuEl: { contains: (node: unknown) => boolean; dispatchEvent: ReturnType<typeof vi.fn> };
  let openDialogs: Array<{
    closest: (selector: string) => unknown;
    dispatchEvent: ReturnType<typeof vi.fn>;
  }>;
  let querySelectorAllMock: ReturnType<typeof vi.fn>;

  beforeEach(() => {
    mobileMatches = false;
    coarseMatches = false;
    windowDispatchEvent = vi.fn();
    bodyDispatchEvent = vi.fn();
    openMenuEl = {
      contains: () => false,
      dispatchEvent: vi.fn(),
    };
    openDialogs = [];
    querySelectorAllMock = vi.fn((selector: string) => {
      if (selector.includes('[role="menu"]')) {
        return [openMenuEl];
      }
      if (selector.includes('[role="dialog"]')) {
        return openDialogs;
      }
      return [];
    });

    vi.stubGlobal("PointerEvent", FakePointerEvent);
    vi.stubGlobal("window", {
      innerWidth: 1280,
      innerHeight: 720,
      dispatchEvent: windowDispatchEvent,
      matchMedia: (query: string) => ({
        matches: query.includes("720px")
          ? mobileMatches
          : query.includes("pointer: coarse")
            ? coarseMatches
            : false,
        media: query,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
    });
    vi.stubGlobal("document", {
      activeElement: null,
      body: { dispatchEvent: bodyDispatchEvent },
      querySelectorAll: querySelectorAllMock,
    });

    resetContextMenuForTest();
  });

  afterEach(() => {
    resetContextMenuForTest();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("normalizes leading, trailing, duplicate separators and empty submenus recursively", () => {
    const noop = vi.fn();
    const raw: ContextMenuItem[] = [
      { kind: "separator" },
      { kind: "separator" },
      { id: "copy", label: "Copy", onSelect: noop },
      { kind: "separator" },
      { kind: "separator" },
      {
        kind: "submenu",
        id: "empty-sub",
        label: "Empty",
        items: [{ kind: "separator" }],
      },
      {
        kind: "submenu",
        id: "status",
        label: "Status",
        items: [
          { kind: "separator" },
          { id: "todo", label: "Todo", checked: true, onSelect: noop },
          { kind: "separator" },
          { kind: "separator" },
          { id: "done", label: "Done", checked: false, onSelect: noop },
          { kind: "separator" },
        ],
      },
      { kind: "separator" },
    ];

    const result = normalizeContextMenuItems(raw);
    expect(result.map((item) => item.kind ?? "action")).toEqual([
      "action",
      "separator",
      "submenu",
      "submenu",
    ]);

    const emptySub = result[2];
    expect(emptySub?.kind).toBe("submenu");
    if (emptySub?.kind === "submenu") {
      expect(emptySub.disabled).toBe(true);
      expect(emptySub.items).toEqual([]);
    }

    const statusSub = result[3];
    expect(statusSub?.kind).toBe("submenu");
    if (statusSub?.kind === "submenu") {
      expect(statusSub.disabled).toBe(false);
      expect(statusSub.items.map((item) => item.kind ?? "action")).toEqual([
        "action",
        "separator",
        "action",
      ]);
    }

    // Original input remains unmutated
    expect(raw).toHaveLength(8);
  });

  it("computes primary menu collision avoidance against all four viewport edges", () => {
    // Normal placement within viewport
    expect(
      computeContextMenuPosition({
        x: 120,
        y: 160,
        menuWidth: 200,
        menuHeight: 180,
        viewportWidth: 1280,
        viewportHeight: 720,
      }),
    ).toEqual({ x: 120, y: 160 });

    // Right and bottom overflow flips left and up
    expect(
      computeContextMenuPosition({
        x: 1250,
        y: 700,
        menuWidth: 200,
        menuHeight: 180,
        viewportWidth: 1280,
        viewportHeight: 720,
      }),
    ).toEqual({ x: 1050, y: 520 });

    // Left and top negative overflow clamps to safe padding
    expect(
      computeContextMenuPosition({
        x: -20,
        y: 2,
        menuWidth: 200,
        menuHeight: 180,
        viewportWidth: 1280,
        viewportHeight: 720,
      }),
    ).toEqual({ x: 8, y: 8 });

    // Oversized menu clamps to padding origin
    expect(
      computeContextMenuPosition({
        x: 50,
        y: 50,
        menuWidth: 600,
        menuHeight: 900,
        viewportWidth: 400,
        viewportHeight: 500,
      }),
    ).toEqual({ x: 8, y: 8 });
  });

  it("computes submenu right placement, left flip, and vertical clamping", () => {
    // Enough space on the right
    expect(
      computeSubmenuPosition({
        parentRect: { left: 100, top: 200, right: 300, bottom: 236 },
        submenuWidth: 180,
        submenuHeight: 160,
        viewportWidth: 1280,
        viewportHeight: 720,
      }),
    ).toEqual({ x: 304, y: 200, side: "right" });

    // Overflow on right flips to left and clamps near bottom edge
    expect(
      computeSubmenuPosition({
        parentRect: { left: 1060, top: 640, right: 1260, bottom: 676 },
        submenuWidth: 180,
        submenuHeight: 160,
        viewportWidth: 1280,
        viewportHeight: 720,
      }),
    ).toEqual({ x: 876, y: 552, side: "left" });
  });

  it("gates custom context menu on narrow viewports, coarse pointers, and Android shell", () => {
    expect(isContextMenuEnabled()).toBe(true);

    mobileMatches = true;
    expect(isContextMenuEnabled()).toBe(false);
    expect(
      openContextMenu({
        x: 10,
        y: 10,
        items: [{ id: "a", label: "A", onSelect: vi.fn() }],
      }),
    ).toBe(false);
    mobileMatches = false;

    coarseMatches = true;
    expect(isContextMenuEnabled()).toBe(false);
    coarseMatches = false;

    (window as unknown as Record<string, unknown>).__confluaAndroidShell = {
      getShellInfo: () => JSON.stringify({ platform: "android" }),
    };
    expect(isContextMenuEnabled()).toBe(false);
    delete (window as unknown as Record<string, unknown>).__confluaAndroidShell;
  });

  it("manages .is-context-target lifecycle, focus restoration, and marked pointerdown mutual exclusion", () => {
    const targetA = makeMockElement();
    const targetB = makeMockElement();
    const onCloseA = vi.fn();
    const onCloseB = vi.fn();
    const openSubscriber = vi.fn();
    const unsubscribe = onContextMenuOpen(openSubscriber);

    expect(
      openContextMenu({
        x: 40,
        y: 50,
        targetEl: targetA.el,
        ariaLabel: "Menu A",
        items: [{ id: "a", label: "Action A", onSelect: vi.fn() }],
        onClose: onCloseA,
      }),
    ).toBe(true);

    expect(isContextMenuOpen()).toBe(true);
    expect(targetA.classes.has(CONTEXT_MENU_TARGET_CLASS)).toBe(true);
    expect(openSubscriber).toHaveBeenCalledTimes(1);
    expect(querySelectorAllMock).toHaveBeenCalledWith(
      '[role="menu"][data-state="open"]:not([data-context-menu-host])',
    );
    expect(bodyDispatchEvent).toHaveBeenCalledTimes(1);
    const bodyDispatched = bodyDispatchEvent.mock.calls[0]?.[0] as FakePointerEvent;
    expect(bodyDispatched.type).toBe("pointerdown");
    expect(bodyDispatched.bubbles).toBe(true);
    expect(bodyDispatched.cancelable).toBe(true);
    expect(bodyDispatched.button).toBe(0);
    expect(bodyDispatched.pointerType).toBe("mouse");
    expect(isContextMenuDismissEvent(bodyDispatched as unknown as Event)).toBe(true);
    expect(
      isContextMenuDismissEvent({
        detail: { originalEvent: bodyDispatched },
      } as unknown as Event),
    ).toBe(true);
    expect(openMenuEl.dispatchEvent).not.toHaveBeenCalled();
    expect(windowDispatchEvent).not.toHaveBeenCalled();

    // When an open dialog exists outside open menus, prefer dispatching pointerdown to that dialog
    const safeDialog = { closest: () => null, dispatchEvent: vi.fn() };
    const dialogInsideMenu = {
      closest: (selector: string) => (selector === '[role="menu"]' ? {} : null),
      dispatchEvent: vi.fn(),
    };
    openDialogs = [safeDialog, dialogInsideMenu];
    bodyDispatchEvent.mockClear();

    // Opening a second menu replaces the first cleanly without restoring focus
    openContextMenu({
      x: 80,
      y: 90,
      targetEl: targetB.el,
      ariaLabel: "Menu B",
      items: [{ id: "b", label: "Action B", onSelect: vi.fn() }],
      onClose: onCloseB,
    });
    expect(safeDialog.dispatchEvent).toHaveBeenCalledTimes(1);
    const dialogDispatched = safeDialog.dispatchEvent.mock.calls[0]?.[0] as FakePointerEvent;
    expect(dialogDispatched.type).toBe("pointerdown");
    expect(dialogDispatched.bubbles).toBe(true);
    expect(isContextMenuDismissEvent(dialogDispatched as unknown as Event)).toBe(true);
    expect(dialogInsideMenu.dispatchEvent).not.toHaveBeenCalled();
    expect(bodyDispatchEvent).not.toHaveBeenCalled();
    expect(windowDispatchEvent).not.toHaveBeenCalled();
    expect(targetA.classes.has(CONTEXT_MENU_TARGET_CLASS)).toBe(false);
    expect(targetB.classes.has(CONTEXT_MENU_TARGET_CLASS)).toBe(true);
    expect(onCloseA).toHaveBeenCalledWith("replace");
    expect(targetA.focus).not.toHaveBeenCalled();

    // Escape close clears highlight and restores focus to targetB
    closeContextMenu({ reason: "escape" });
    expect(isContextMenuOpen()).toBe(false);
    expect(targetB.classes.has(CONTEXT_MENU_TARGET_CLASS)).toBe(false);
    expect(targetB.focus).toHaveBeenCalledWith({ preventScroll: true });
    expect(onCloseB).toHaveBeenCalledWith("escape");

    // Non-escape close does not restore focus
    targetB.focus.mockClear();
    openContextMenu({
      x: 10,
      y: 10,
      targetEl: targetB.el,
      items: [{ id: "b", label: "Action B", onSelect: vi.fn() }],
    });
    closeContextMenu({ reason: "scroll" });
    expect(targetB.classes.has(CONTEXT_MENU_TARGET_CLASS)).toBe(false);
    expect(targetB.focus).not.toHaveBeenCalled();

    // Direct mark/is helper rejects unrelated events and handles null/undefined safely
    const unrelated = new FakePointerEvent("pointerdown", { bubbles: true }) as unknown as Event;
    expect(isContextMenuDismissEvent(unrelated)).toBe(false);
    expect(isContextMenuDismissEvent(null)).toBe(false);
    markContextMenuDismissEvent(unrelated);
    expect(isContextMenuDismissEvent(unrelated)).toBe(true);

    unsubscribe();
  });

  it("supports pointer event and keyboard (ContextMenu / Shift+F10) open helpers", () => {
    const target = makeMockElement({ rect: { left: 200, top: 300, width: 140, height: 36 } });
    const menu = useContextMenu();

    const preventDefault = vi.fn();
    const stopPropagation = vi.fn();
    expect(
      openContextMenuFromEvent(
        {
          clientX: 250,
          clientY: 320,
          currentTarget: target.el,
          preventDefault,
          stopPropagation,
        },
        {
          items: [{ id: "open", label: "Open", onSelect: vi.fn() }],
        },
      ),
    ).toBe(true);
    expect(preventDefault).toHaveBeenCalledTimes(1);
    expect(stopPropagation).toHaveBeenCalledTimes(1);
    expect(menu.state.source).toBe("pointer");
    expect(menu.state.x).toBe(250);
    expect(menu.state.y).toBe(320);

    // Non-trigger key ignored
    const keyPrevent = vi.fn();
    expect(
      openContextMenuFromKeyboard(
        {
          key: "a",
          code: "KeyA",
          shiftKey: false,
          ctrlKey: false,
          metaKey: false,
          altKey: false,
          isComposing: false,
          keyCode: 65,
          currentTarget: target.el,
          target: target.el,
          preventDefault: keyPrevent,
        },
        { items: [{ id: "open", label: "Open", onSelect: vi.fn() }] },
      ),
    ).toBe(false);
    expect(keyPrevent).not.toHaveBeenCalled();

    // Shift+F10 opens from keyboard at target anchor
    expect(
      openContextMenuFromKeyboard(
        {
          key: "F10",
          code: "F10",
          shiftKey: true,
          ctrlKey: false,
          metaKey: false,
          altKey: false,
          isComposing: false,
          keyCode: 121,
          currentTarget: target.el,
          target: target.el,
          preventDefault: keyPrevent,
          stopPropagation: vi.fn(),
        },
        { items: [{ id: "open", label: "Open", onSelect: vi.fn() }] },
      ),
    ).toBe(true);
    expect(keyPrevent).toHaveBeenCalledTimes(1);
    expect(menu.state.source).toBe("keyboard");
    expect(menu.state.x).toBe(224);
    expect(menu.state.y).toBe(328);

    // Detects Reka CustomEvent originalEvent targeting host
    const hostTarget = {
      closest: (selector: string) => (selector === "[data-context-menu-host]" ? {} : null),
    };
    const interactOutsideEvent = {
      target: { closest: () => null },
      detail: { originalEvent: { target: hostTarget } },
    } as unknown as Event;
    expect(isInteractionInContextMenuHost(interactOutsideEvent)).toBe(true);
  });

  it("preserves explicit targetEl: null without falling back to event.currentTarget", () => {
    const classAdd = vi.fn();
    const classRemove = vi.fn();
    const currentTarget = {
      classList: { add: classAdd, remove: classRemove },
      getBoundingClientRect: () => ({
        left: 10,
        top: 20,
        right: 310,
        bottom: 220,
        width: 300,
        height: 200,
      }),
    } as unknown as HTMLElement;
    const menu = useContextMenu();

    // Pointer open with explicit null keeps targetEl null and never highlights currentTarget
    expect(
      openContextMenuFromEvent(
        {
          clientX: 120,
          clientY: 140,
          currentTarget,
          preventDefault: vi.fn(),
          stopPropagation: vi.fn(),
        },
        {
          targetEl: null,
          items: [{ id: "fit", label: "Fit view", onSelect: vi.fn() }],
        },
      ),
    ).toBe(true);
    expect(menu.state.targetEl).toBeNull();
    expect(classAdd).not.toHaveBeenCalled();

    // Keyboard open with explicit null still anchors coordinates to currentTarget without highlighting it
    expect(
      openContextMenuFromKeyboard(
        {
          key: "ContextMenu",
          code: "ContextMenu",
          shiftKey: false,
          ctrlKey: false,
          metaKey: false,
          altKey: false,
          isComposing: false,
          keyCode: 0,
          currentTarget,
          target: currentTarget,
          preventDefault: vi.fn(),
          stopPropagation: vi.fn(),
        },
        {
          targetEl: null,
          items: [{ id: "fit", label: "Fit view", onSelect: vi.fn() }],
        },
      ),
    ).toBe(true);
    expect(menu.state.targetEl).toBeNull();
    expect(menu.state.x).toBe(34);
    expect(menu.state.y).toBe(48);
    expect(classAdd).not.toHaveBeenCalled();

    // Omitting targetEl still falls back to currentTarget and applies highlight
    expect(
      openContextMenuFromEvent(
        {
          clientX: 120,
          clientY: 140,
          currentTarget,
          preventDefault: vi.fn(),
          stopPropagation: vi.fn(),
        },
        {
          items: [{ id: "fit", label: "Fit view", onSelect: vi.fn() }],
        },
      ),
    ).toBe(true);
    expect(toRaw(menu.state.targetEl)).toBe(currentTarget);
    expect(classAdd).toHaveBeenCalledWith(CONTEXT_MENU_TARGET_CLASS);
  });
});
