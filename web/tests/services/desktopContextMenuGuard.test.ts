import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  initDesktopContextMenuGuard,
  shouldAllowNativeContextMenu,
  type DesktopContextMenuGuardOptions,
} from "@/services/desktopContextMenuGuard";

function makeTarget(options?: {
  matchesSelectors?: string[];
  isContentEditable?: boolean;
  containsNode?: Node | null;
}) {
  const matched = new Set(options?.matchesSelectors ?? []);
  return {
    isContentEditable: options?.isContentEditable ?? false,
    closest: (selector: string) => {
      for (const candidate of matched) {
        if (selector.includes(candidate)) {
          return {};
        }
      }
      return null;
    },
    contains: (node: Node) => Boolean(options?.containsNode && node === options.containsNode),
  } as unknown as Element;
}

function makeSelection(options: {
  text: string;
  isCollapsed?: boolean;
  intersects?: boolean;
  contains?: boolean;
  anchorNode?: Node | null;
}): Selection {
  return {
    isCollapsed: options.isCollapsed ?? options.text.length === 0,
    rangeCount: 1,
    anchorNode: options.anchorNode ?? null,
    focusNode: null,
    toString: () => options.text,
    getRangeAt: () =>
      ({
        intersectsNode: () => options.intersects ?? false,
      }) as unknown as Range,
    containsNode: () => options.contains ?? false,
  } as unknown as Selection;
}

const RELEASE_DESKTOP: DesktopContextMenuGuardOptions = {
  isDesktop: true,
  isDev: false,
  isAndroid: false,
  isMobile: false,
  isCoarsePointer: false,
  getSelection: () => null,
};

describe("desktopContextMenuGuard", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  beforeEach(() => {
    vi.stubGlobal("window", {
      matchMedia: () => ({ matches: false }),
      getSelection: () => null,
    });
  });

  it("blocks browser default context menu on blank desktop release shell areas", () => {
    const allowed = shouldAllowNativeContextMenu(
      { target: makeTarget(), defaultPrevented: false, shiftKey: false },
      RELEASE_DESKTOP,
    );
    expect(allowed).toBe(false);
  });

  it("never intercepts PC Web, mobile, coarse pointer, Android, DEV mode, Shift+right-click, or already handled events", () => {
    const blankEvent = { target: makeTarget(), defaultPrevented: false, shiftKey: false };

    expect(shouldAllowNativeContextMenu(blankEvent, { ...RELEASE_DESKTOP, isDesktop: false })).toBe(
      true,
    );
    expect(shouldAllowNativeContextMenu(blankEvent, { ...RELEASE_DESKTOP, isAndroid: true })).toBe(
      true,
    );
    expect(shouldAllowNativeContextMenu(blankEvent, { ...RELEASE_DESKTOP, isMobile: true })).toBe(
      true,
    );
    expect(
      shouldAllowNativeContextMenu(blankEvent, { ...RELEASE_DESKTOP, isCoarsePointer: true }),
    ).toBe(true);
    expect(shouldAllowNativeContextMenu(blankEvent, { ...RELEASE_DESKTOP, isDev: true })).toBe(
      true,
    );
    expect(
      shouldAllowNativeContextMenu(
        { target: makeTarget(), defaultPrevented: false, shiftKey: true },
        RELEASE_DESKTOP,
      ),
    ).toBe(true);
    expect(
      shouldAllowNativeContextMenu(
        { target: makeTarget(), defaultPrevented: true, shiftKey: false },
        RELEASE_DESKTOP,
      ),
    ).toBe(true);
  });

  it("allows Monaco, input, textarea, contenteditable, ProseMirror, and context-menu host targets", () => {
    for (const selector of [
      ".monaco-editor",
      "input",
      "textarea",
      ".ProseMirror",
      "[contenteditable]",
      "[data-context-menu-host]",
    ]) {
      expect(
        shouldAllowNativeContextMenu(
          {
            target: makeTarget({ matchesSelectors: [selector] }),
            defaultPrevented: false,
            shiftKey: false,
          },
          RELEASE_DESKTOP,
        ),
      ).toBe(true);
    }

    expect(
      shouldAllowNativeContextMenu(
        {
          target: makeTarget({ isContentEditable: true }),
          defaultPrevented: false,
          shiftKey: false,
        },
        RELEASE_DESKTOP,
      ),
    ).toBe(true);
  });

  it("allows non-empty text selection only when it matches the right-clicked target", () => {
    const target = makeTarget();

    // Matching selection allowed
    expect(
      shouldAllowNativeContextMenu(
        { target, defaultPrevented: false, shiftKey: false },
        {
          ...RELEASE_DESKTOP,
          getSelection: () => makeSelection({ text: "hello world", intersects: true }),
        },
      ),
    ).toBe(true);

    // Unrelated selection elsewhere does not unlock blank shell menu
    expect(
      shouldAllowNativeContextMenu(
        { target, defaultPrevented: false, shiftKey: false },
        {
          ...RELEASE_DESKTOP,
          getSelection: () => makeSelection({ text: "hello world", intersects: false }),
        },
      ),
    ).toBe(false);

    // Whitespace-only selection does not unlock
    expect(
      shouldAllowNativeContextMenu(
        { target, defaultPrevented: false, shiftKey: false },
        {
          ...RELEASE_DESKTOP,
          getSelection: () => makeSelection({ text: "   \n  ", intersects: true }),
        },
      ),
    ).toBe(false);

    // Ancestor target containing anchorNode is allowed
    const textNode = {} as Node;
    expect(
      shouldAllowNativeContextMenu(
        {
          target: makeTarget({ containsNode: textNode }),
          defaultPrevented: false,
          shiftKey: false,
        },
        {
          ...RELEASE_DESKTOP,
          getSelection: () =>
            makeSelection({ text: "selected", intersects: false, anchorNode: textNode }),
        },
      ),
    ).toBe(true);
  });

  it("registers listener in bubble phase and cleans up on dispose", () => {
    const addSpy = vi.fn();
    const removeSpy = vi.fn();
    vi.stubGlobal("window", {
      addEventListener: addSpy,
      removeEventListener: removeSpy,
      matchMedia: () => ({ matches: false }),
      getSelection: () => null,
    });

    const stop = initDesktopContextMenuGuard(RELEASE_DESKTOP);
    expect(addSpy).toHaveBeenCalledTimes(1);
    expect(addSpy.mock.calls[0]?.[0]).toBe("contextmenu");
    expect(addSpy.mock.calls[0]?.[2]).toBeUndefined();

    const listener = addSpy.mock.calls[0]?.[1] as (event: MouseEvent) => void;
    const preventDefault = vi.fn();
    listener({
      target: makeTarget(),
      defaultPrevented: false,
      shiftKey: false,
      preventDefault,
    } as unknown as MouseEvent);
    expect(preventDefault).toHaveBeenCalledTimes(1);

    stop();
    expect(removeSpy).toHaveBeenCalledWith("contextmenu", listener);
  });

  it("locks native edit context menu allowlist for TipTap SkillMessageEditor, search inputs, and form controls", () => {
    const editorEl = makeTarget({ matchesSelectors: [".ProseMirror", "[contenteditable]"] });
    const textNodeInsideEditor = { parentElement: editorEl } as unknown as EventTarget;
    const searchInputEl = makeTarget({ matchesSelectors: ["input"] });
    const textareaEl = makeTarget({ matchesSelectors: ["textarea"] });

    for (const target of [editorEl, textNodeInsideEditor, searchInputEl, textareaEl]) {
      const preventDefault = vi.fn();
      const event = {
        target,
        defaultPrevented: false,
        shiftKey: false,
        preventDefault,
      } as unknown as MouseEvent;
      expect(shouldAllowNativeContextMenu(event, RELEASE_DESKTOP)).toBe(true);
    }

    // Bubble listener must never call preventDefault on TipTap / input / search targets
    const addSpy = vi.fn();
    vi.stubGlobal("window", {
      addEventListener: addSpy,
      removeEventListener: vi.fn(),
      matchMedia: () => ({ matches: false }),
      getSelection: () => null,
    });
    initDesktopContextMenuGuard(RELEASE_DESKTOP);
    const listener = addSpy.mock.calls[0]?.[1] as (event: MouseEvent) => void;
    for (const target of [editorEl, textNodeInsideEditor, searchInputEl, textareaEl]) {
      const preventDefault = vi.fn();
      listener({
        target,
        defaultPrevented: false,
        shiftKey: false,
        preventDefault,
      } as unknown as MouseEvent);
      expect(preventDefault).not.toHaveBeenCalled();
    }
  });
});
