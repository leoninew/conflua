import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createRenderer, createSSRApp, h, nextTick, ssrContextKey } from "vue";
import { createMemoryHistory, createRouter } from "vue-router";
import { renderToString } from "vue/server-renderer";

import AppContextMenuHost from "@/components/AppContextMenuHost.vue";
import { createAppI18n } from "@/i18n";
import {
  CONTEXT_MENU_TARGET_CLASS,
  isContextMenuDismissEvent,
  isContextMenuOpen,
  openContextMenu,
  resetContextMenuForTest,
} from "@/services/contextMenu";

interface MockNode {
  tag: string;
  parent: MockNode | null;
  children: MockNode[];
}

const testRenderer = createRenderer<MockNode, MockNode>({
  patchProp: () => undefined,
  insert(child, parent, anchor) {
    child.parent = parent;
    if (anchor) {
      const index = parent.children.indexOf(anchor);
      if (index !== -1) {
        parent.children.splice(index, 0, child);
        return;
      }
    }
    parent.children.push(child);
  },
  remove(child) {
    const parent = child.parent;
    if (parent) {
      const index = parent.children.indexOf(child);
      if (index !== -1) {
        parent.children.splice(index, 1);
      }
      child.parent = null;
    }
  },
  createElement: (tag): MockNode => ({ tag, parent: null, children: [] }),
  createText: (): MockNode => ({ tag: "#text", parent: null, children: [] }),
  createComment: (): MockNode => ({ tag: "#comment", parent: null, children: [] }),
  setText: () => undefined,
  setElementText: () => undefined,
  parentNode: (node) => node.parent,
  nextSibling(node) {
    const parent = node.parent;
    if (!parent) {
      return null;
    }
    const index = parent.children.indexOf(node);
    return index >= 0 && index + 1 < parent.children.length ? parent.children[index + 1] : null;
  },
});

const AppContextMenuHostForMount = {
  ...AppContextMenuHost,
  render: () => null,
} as unknown as typeof AppContextMenuHost;

type ListenerMap = Map<string, Set<(event: unknown) => void>>;

function makeWindowStub() {
  const captureListeners: ListenerMap = new Map();
  const bubbleListeners: ListenerMap = new Map();

  const bucketFor = (capture: boolean) => (capture ? captureListeners : bubbleListeners);

  return {
    captureListeners,
    bubbleListeners,
    window: {
      innerWidth: 1280,
      innerHeight: 720,
      matchMedia: () => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
      addEventListener(type: string, listener: (event: unknown) => void, capture?: boolean) {
        const map = bucketFor(Boolean(capture));
        let set = map.get(type);
        if (!set) {
          set = new Set();
          map.set(type, set);
        }
        set.add(listener);
      },
      removeEventListener(type: string, listener: (event: unknown) => void, capture?: boolean) {
        bucketFor(Boolean(capture)).get(type)?.delete(listener);
      },
    },
    dispatch(type: string, event: unknown, capture = false) {
      for (const listener of [...(bucketFor(capture).get(type) ?? [])]) {
        listener(event);
      }
    },
  };
}

function makeKeyEvent(key: string) {
  const event = {
    key,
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
  };
  return event as unknown as KeyboardEvent & {
    defaultPrevented: boolean;
    propagationStopped: boolean;
  };
}

async function mountHost() {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: "/", name: "room", component: { template: "<div />" } },
      { path: "/settings", name: "preferences", component: { template: "<div />" } },
    ],
  });
  await router.push("/");
  await router.isReady();

  const container: MockNode = { tag: "root", parent: null, children: [] };
  let exposed: InstanceType<typeof AppContextMenuHost> | null = null;
  const app = testRenderer.createApp({
    render: () =>
      h(AppContextMenuHostForMount, {
        ref: (instance: unknown) => {
          exposed = instance as InstanceType<typeof AppContextMenuHost> | null;
        },
      }),
  });
  app.provide(ssrContextKey, { modules: new Set() });
  app.use(router);
  app.use(createAppI18n("zh-CN"));
  app.mount(container);

  if (!exposed) {
    throw new Error("Failed to capture AppContextMenuHost instance");
  }

  return {
    host: exposed as InstanceType<typeof AppContextMenuHost>,
    router,
    unmount: () => app.unmount(),
  };
}

describe("AppContextMenuHost", () => {
  let windowStub: ReturnType<typeof makeWindowStub>;

  beforeEach(() => {
    windowStub = makeWindowStub();
    vi.stubGlobal("window", windowStub.window);
    vi.stubGlobal("document", { activeElement: null, querySelectorAll: () => [] });
    resetContextMenuForTest();
  });

  afterEach(() => {
    resetContextMenuForTest();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("renders ARIA roles, separators, destructive tone, shortcut, radio check state, and submenu trigger", async () => {
    const router = createRouter({
      history: createMemoryHistory(),
      routes: [{ path: "/", name: "room", component: { template: "<div />" } }],
    });
    await router.push("/");
    await router.isReady();

    openContextMenu({
      x: 100,
      y: 120,
      ariaLabel: "Task actions",
      items: [
        { id: "copy", label: "Copy", icon: "copy", shortcut: "Ctrl+C", onSelect: vi.fn() },
        { id: "radio-on", label: "Todo", checked: true, onSelect: vi.fn() },
        { id: "radio-off", label: "Done", checked: false, onSelect: vi.fn() },
        { kind: "separator" },
        {
          kind: "submenu",
          id: "status",
          label: "Change status",
          items: [{ id: "doing", label: "In progress", checked: true, onSelect: vi.fn() }],
        },
        {
          id: "delete",
          label: "Delete",
          tone: "destructive",
          disabled: true,
          onSelect: vi.fn(),
        },
      ],
    });

    const app = createSSRApp({ render: () => h(AppContextMenuHost) });
    app.use(router);
    app.use(createAppI18n("zh-CN"));
    const ctx: { teleports?: Record<string, string> } = {};
    await renderToString(app, ctx);
    const html = ctx.teleports?.body ?? "";

    expect(html).toContain('data-context-menu-host="true"');
    expect(html).toContain('role="menu"');
    expect(html).toContain('aria-label="Task actions"');
    expect(html).toContain('role="menuitem"');
    expect(html).toContain('role="menuitemradio"');
    expect(html).toContain('aria-checked="true"');
    expect(html).toContain('aria-checked="false"');
    expect(html).toContain('role="separator"');
    expect(html).toContain('aria-haspopup="menu"');
    expect(html).toContain("room-menu-danger");
    expect(html).toContain("Ctrl+C");
  });

  it("navigates items with arrow keys, opens/closes submenu, activates items, and restores focus on final Escape", async () => {
    const { host, unmount } = await mountHost();
    const copySelect = vi.fn();
    const subAction = vi.fn();
    const targetFocus = vi.fn();
    const targetEl = {
      isConnected: true,
      classList: { add: vi.fn(), remove: vi.fn() },
      focus: targetFocus,
    } as unknown as HTMLElement;

    openContextMenu({
      x: 50,
      y: 60,
      source: "keyboard",
      targetEl,
      items: [
        { id: "copy", label: "Copy", onSelect: copySelect },
        { id: "disabled", label: "Disabled", disabled: true, onSelect: vi.fn() },
        { kind: "separator" },
        {
          kind: "submenu",
          id: "status",
          label: "Status",
          items: [
            { id: "sub-disabled", label: "Blocked", disabled: true, onSelect: vi.fn() },
            { id: "sub-action", label: "Done", onSelect: subAction },
          ],
        },
      ],
    });
    await nextTick();

    expect(host.activeIndex).toBe(0);

    // ArrowDown skips disabled item (index 1) and separator (index 2) -> lands on submenu (index 3)
    host.handleKeydown(makeKeyEvent("ArrowDown"));
    expect(host.activeIndex).toBe(3);

    // ArrowRight opens submenu and enters its first enabled child (index 1)
    host.handleKeydown(makeKeyEvent("ArrowRight"));
    await nextTick();
    expect(host.openSubmenuIndex).toBe(3);
    expect(host.focusedLevel).toBe("submenu");
    expect(host.submenuActiveIndex).toBe(1);

    // First Escape closes only the submenu, marks event, and keeps root open
    const firstEsc = makeKeyEvent("Escape");
    host.handleKeydown(firstEsc);
    expect(firstEsc.defaultPrevented).toBe(true);
    expect(firstEsc.propagationStopped).toBe(true);
    expect(isContextMenuDismissEvent(firstEsc)).toBe(true);
    expect(host.openSubmenuIndex).toBeNull();
    expect(host.focusedLevel).toBe("root");
    expect(isContextMenuOpen()).toBe(true);
    expect(targetFocus).not.toHaveBeenCalled();

    // Second Escape closes the root menu, marks event, and restores target focus
    const secondEsc = makeKeyEvent("Escape");
    host.handleKeydown(secondEsc);
    expect(isContextMenuDismissEvent(secondEsc)).toBe(true);
    expect(isContextMenuOpen()).toBe(false);
    expect(targetFocus).toHaveBeenCalledWith({ preventScroll: true });

    // Re-open, enter submenu, and press Enter to execute child action
    openContextMenu({
      x: 50,
      y: 60,
      source: "keyboard",
      items: [
        { id: "copy", label: "Copy", onSelect: copySelect },
        {
          kind: "submenu",
          id: "status",
          label: "Status",
          items: [{ id: "sub-action", label: "Done", onSelect: subAction }],
        },
      ],
    });
    await nextTick();
    host.handleKeydown(makeKeyEvent("End"));
    expect(host.activeIndex).toBe(1);
    host.handleKeydown(makeKeyEvent("Enter"));
    await nextTick();
    expect(host.focusedLevel).toBe("submenu");
    expect(host.submenuActiveIndex).toBe(0);
    host.handleKeydown(makeKeyEvent("Enter"));
    expect(isContextMenuOpen()).toBe(false);
    expect(subAction).toHaveBeenCalledTimes(1);

    unmount();
  });

  it("ignores scroll inside menu host and closes on outside scroll, outside click, resize, blur, and route change", async () => {
    const { router, unmount } = await mountHost();
    const insideHostTarget = {
      closest: (selector: string) => (selector === "[data-context-menu-host]" ? {} : null),
    };
    const outsideTarget = {
      closest: () => null,
    };

    const reopen = async () => {
      openContextMenu({
        x: 20,
        y: 20,
        items: [{ id: "a", label: "A", onSelect: vi.fn() }],
      });
      await nextTick();
      expect(isContextMenuOpen()).toBe(true);
    };

    await reopen();
    // Scroll inside host stays open
    windowStub.dispatch("scroll", { target: insideHostTarget }, true);
    expect(isContextMenuOpen()).toBe(true);
    // Pointerdown inside host stays open
    windowStub.dispatch("pointerdown", { target: insideHostTarget }, true);
    expect(isContextMenuOpen()).toBe(true);

    // Scroll outside closes
    windowStub.dispatch("scroll", { target: outsideTarget }, true);
    expect(isContextMenuOpen()).toBe(false);

    // Outside pointerdown closes and marks event so AppDialog ignores the same event in bubble phase
    await reopen();
    const outsidePointerDown = { target: outsideTarget } as unknown as Event;
    windowStub.dispatch("pointerdown", outsidePointerDown, true);
    expect(isContextMenuOpen()).toBe(false);
    expect(isContextMenuDismissEvent(outsidePointerDown)).toBe(true);
    expect(
      isContextMenuDismissEvent({
        detail: { originalEvent: outsidePointerDown },
      } as unknown as Event),
    ).toBe(true);

    // Window resize closes
    await reopen();
    windowStub.dispatch("resize", {}, false);
    expect(isContextMenuOpen()).toBe(false);

    // Window blur closes
    await reopen();
    windowStub.dispatch("blur", {}, false);
    expect(isContextMenuOpen()).toBe(false);

    // Route change closes
    await reopen();
    await router.push("/settings");
    await nextTick();
    expect(isContextMenuOpen()).toBe(false);

    // Unmounting host while menu is open closes state and clears .is-context-target
    const removeHighlight = vi.fn();
    const targetEl = {
      isConnected: true,
      classList: { add: vi.fn(), remove: removeHighlight },
      focus: vi.fn(),
    } as unknown as HTMLElement;
    openContextMenu({
      x: 20,
      y: 20,
      targetEl,
      items: [{ id: "a", label: "A", onSelect: vi.fn() }],
    });
    await nextTick();
    expect(isContextMenuOpen()).toBe(true);

    unmount();
    expect(isContextMenuOpen()).toBe(false);
    expect(removeHighlight).toHaveBeenCalledWith(CONTEXT_MENU_TARGET_CLASS);

    // Listeners are fully released after close and unmount
    expect(windowStub.captureListeners.get("scroll")?.size ?? 0).toBe(0);
    expect(windowStub.captureListeners.get("pointerdown")?.size ?? 0).toBe(0);
    expect(windowStub.captureListeners.get("keydown")?.size ?? 0).toBe(0);
    expect(windowStub.bubbleListeners.get("resize")?.size ?? 0).toBe(0);
    expect(windowStub.bubbleListeners.get("blur")?.size ?? 0).toBe(0);
  });
});
