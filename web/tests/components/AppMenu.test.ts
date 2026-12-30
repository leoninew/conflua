import { createPinia, setActivePinia } from "pinia";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createRenderer, h, nextTick, ssrContextKey } from "vue";
import { createMemoryHistory, createRouter } from "vue-router";

vi.mock("@/services/appMeta", () => ({
  BRAND_ICON_URL: "/icon.png",
  loadAppVersion: vi.fn().mockResolvedValue(undefined),
}));

vi.mock("@/services/appUpdate", () => ({
  useAppUpdate: () => ({ hasUpdate: { value: false } }),
}));

import AppMenu from "@/components/AppMenu.vue";
import { createAppI18n } from "@/i18n";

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

const AppMenuForMount = {
  ...AppMenu,
  render: () => null,
} as unknown as typeof AppMenu;

async function mountAppMenu() {
  const listeners = new Map<string, Set<(event: unknown) => void>>();
  vi.stubGlobal("window", {
    addEventListener(type: string, listener: (event: unknown) => void) {
      let bucket = listeners.get(type);
      if (!bucket) {
        bucket = new Set();
        listeners.set(type, bucket);
      }
      bucket.add(listener);
    },
    removeEventListener(type: string, listener: (event: unknown) => void) {
      listeners.get(type)?.delete(listener);
    },
  });

  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: "/", name: "room", component: { template: "<div />" } },
      { path: "/settings", name: "preferences", component: { template: "<div />" } },
    ],
  });
  await router.push("/");
  await router.isReady();

  const pinia = createPinia();
  setActivePinia(pinia);
  const container: MockNode = { tag: "root", parent: null, children: [] };
  let exposed: InstanceType<typeof AppMenu> | null = null;
  const app = testRenderer.createApp({
    render: () =>
      h(AppMenuForMount, {
        ref: (instance: unknown) => {
          exposed = instance as InstanceType<typeof AppMenu> | null;
        },
        sessionReady: true,
        mobile: false,
        desktopShell: false,
      }),
  });
  app.provide(ssrContextKey, { modules: new Set() });
  app.use(pinia);
  app.use(router);
  app.use(createAppI18n("zh-CN"));
  app.mount(container);

  if (!exposed) {
    throw new Error("Failed to capture AppMenu instance");
  }

  return {
    menu: exposed as InstanceType<typeof AppMenu>,
    router,
    dispatchWindowPointerMove(target: unknown, pointerType = "mouse") {
      for (const listener of [...(listeners.get("pointermove") ?? [])]) {
        listener({ pointerType, target });
      }
    },
    unmount: () => app.unmount(),
  };
}

describe("AppMenu hover guard", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("ignores stationary pointerenter on mount and arms hover only after outside pointer movement or leave", async () => {
    const { menu, dispatchWindowPointerMove, unmount } = await mountAppMenu();

    // Stationary pointer right after returning from Settings must not auto-open the menu.
    menu.handleTriggerPointerEnter({ pointerType: "mouse" } as PointerEvent);
    await nextTick();
    expect(menu.menuOpen).toBe(false);

    // Touch pointermove does not arm hover.
    dispatchWindowPointerMove({}, "touch");
    menu.handleTriggerPointerEnter({ pointerType: "mouse" } as PointerEvent);
    await nextTick();
    expect(menu.menuOpen).toBe(false);

    // Moving the pointer outside the trigger arms hover; entering the trigger now opens the menu.
    dispatchWindowPointerMove({}, "mouse");
    menu.handleTriggerPointerEnter({ pointerType: "mouse" } as PointerEvent);
    await nextTick();
    expect(menu.menuOpen).toBe(true);

    // Leaving and re-entering continues to work normally.
    menu.handlePointerLeave({ pointerType: "mouse" } as PointerEvent);
    menu.handleMenuOpenChange(false);
    await nextTick();
    expect(menu.menuOpen).toBe(false);

    menu.handleTriggerPointerEnter({ pointerType: "mouse" } as PointerEvent);
    await nextTick();
    expect(menu.menuOpen).toBe(true);

    unmount();
  });

  it("preserves immediate click and keyboard open and closes menu on route navigation", async () => {
    const { menu, router, unmount } = await mountAppMenu();

    // Click immediately after mount (before any hover arm) opens menu cleanly.
    menu.handleTriggerPointerDown({ pointerType: "mouse", button: 0 } as PointerEvent);
    menu.handleMenuOpenChange(true);
    await nextTick();
    expect(menu.menuOpen).toBe(true);

    // Route change closes the menu and disarms hover again.
    await router.push("/settings");
    await nextTick();
    expect(menu.menuOpen).toBe(false);

    menu.handleTriggerPointerEnter({ pointerType: "mouse" } as PointerEvent);
    await nextTick();
    expect(menu.menuOpen).toBe(false);

    // Leaving the trigger arms hover, and keyboard activation always works immediately.
    menu.handleTriggerKeydown();
    menu.handleMenuOpenChange(true);
    await nextTick();
    expect(menu.menuOpen).toBe(true);

    menu.closeMenu();
    await nextTick();
    expect(menu.menuOpen).toBe(false);

    menu.handlePointerLeave({ pointerType: "mouse" } as PointerEvent);
    menu.handleTriggerPointerEnter({ pointerType: "mouse" } as PointerEvent);
    await nextTick();
    expect(menu.menuOpen).toBe(true);

    unmount();
  });
});
