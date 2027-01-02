import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  createRenderer,
  createSSRApp,
  h,
  nextTick,
  ref,
  ssrContextKey,
  type Component,
  type SetupContext,
} from "vue";
import { renderToString } from "vue/server-renderer";

import type * as storage from "@/services/storage";

const saved = vi.hoisted(() => new Map<string, string>());
vi.mock("@/services/storage", async (importOriginal) => ({
  ...(await importOriginal<typeof storage>()),
  browserStorage: () => ({
    getItem: (key: string) => saved.get(key) ?? null,
    setItem: (key: string, value: string) => void saved.set(key, value),
    removeItem: (key: string) => void saved.delete(key),
  }),
}));

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    SplitterGroup: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", { "data-testid": "mock-splitter-group", ...attrs }, slots.default?.()),
    SplitterPanel: {
      name: "SplitterPanel",
      props: {
        sizeUnit: { type: String, default: "%" },
        defaultSize: { type: Number, default: undefined },
        minSize: { type: Number, default: undefined },
        maxSize: { type: Number, default: undefined },
        order: { type: Number, default: undefined },
      },
      setup(props: Record<string, unknown>, { attrs, slots }: SetupContext) {
        return () =>
          h(
            "div",
            {
              ...attrs,
              "data-size-unit": props.sizeUnit ?? "%",
              "data-default-size": String(props.defaultSize ?? ""),
              "data-min-size": String(props.minSize ?? ""),
              "data-max-size": String(props.maxSize ?? ""),
            },
            slots.default?.(),
          );
      },
    },
    SplitterResizeHandle: (_props: Record<string, unknown>, { attrs }: SetupContext) =>
      h("div", { role: "separator", ...attrs }),
  };
});

import AppResizableDrawer, { clampDrawerWidth } from "@/components/AppResizableDrawer.vue";
import { resetRemoteContextForTest } from "@/services/remoteContext";
import { usePanelPreferencesStore } from "@/stores/panelPreferences";

function makeRenderer() {
  interface MockNode {
    tag: string;
    parent: MockNode | null;
    children: MockNode[];
  }
  return createRenderer<MockNode, MockNode>({
    patchProp: () => undefined,
    insert: (child, parent) => {
      child.parent = parent;
      parent.children.push(child);
    },
    remove: () => undefined,
    createElement: (tag): MockNode => ({ tag, parent: null, children: [] }),
    createText: (): MockNode => ({ tag: "#text", parent: null, children: [] }),
    createComment: (): MockNode => ({ tag: "#comment", parent: null, children: [] }),
    setText: () => undefined,
    setElementText: () => undefined,
    parentNode: (node) => node.parent,
    nextSibling: () => null,
  });
}

describe("AppResizableDrawer", () => {
  beforeEach(() => {
    resetRemoteContextForTest();
    saved.clear();
    setActivePinia(createPinia());
  });

  afterEach(() => {
    resetRemoteContextForTest();
  });

  it("clamps drawer width within bounds and rounds decimals", () => {
    expect(clampDrawerWidth(200, 340, 960)).toBe(340);
    expect(clampDrawerWidth(1200, 340, 960)).toBe(960);
    expect(clampDrawerWidth(512.6, 340, 960)).toBe(513);
    expect(clampDrawerWidth(Number.NaN, 340, 960)).toBe(340);
  });

  it("renders SplitterGroup, spacer, resize handle, and px-sized drawer panel when resizable", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    usePanelPreferencesStore(pinia).setWidth("assistant", 620);

    const app = createSSRApp({
      render: () =>
        h(
          AppResizableDrawer,
          {
            resizable: true,
            storageKey: "assistant",
            defaultWidth: 440,
            minWidth: 340,
            maxWidth: 960,
            resizeLabel: "Resize chat drawer",
            leftInset: "240px",
          },
          {
            default: () => h("aside", { "data-testid": "inner-drawer" }, "CONTENT"),
          },
        ),
    });
    app.use(pinia);
    const html = await renderToString(app);
    expect(html).toContain('data-testid="app-resizable-drawer"');
    expect(html).toContain('data-testid="mock-splitter-group"');
    expect(html).toContain("app-drawer-spacer");
    expect(html).toContain("data-drawer-resize-handle");
    expect(html).toContain('aria-label="Resize chat drawer"');
    expect(html).toContain('data-size-unit="px"');
    expect(html).toContain('data-default-size="620"');
    expect(html).toContain('data-min-size="340"');
    expect(html).toContain('data-max-size="960"');
    expect(html).toContain("left:240px;");
    expect(html).toContain('data-testid="inner-drawer"');
  });

  it("clamps restored widths and skips splitter markup when resizable is false", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    usePanelPreferencesStore(pinia).setWidth("detailsDrawer", 999);

    const clampedApp = createSSRApp({
      render: () =>
        h(
          AppResizableDrawer,
          {
            resizable: true,
            storageKey: "detailsDrawer",
            defaultWidth: 360,
            minWidth: 260,
            maxWidth: 640,
            resizeLabel: "Resize right panel",
          },
          { default: () => h("div", "DETAILS") },
        ),
    });
    clampedApp.use(pinia);
    const clampedHtml = await renderToString(clampedApp);
    expect(clampedHtml).toContain('data-default-size="640"');

    const nonResizableApp = createSSRApp({
      render: () =>
        h(
          AppResizableDrawer,
          {
            resizable: false,
            storageKey: "detailsDrawer",
            defaultWidth: 360,
            minWidth: 260,
            maxWidth: 640,
            resizeLabel: "Resize right panel",
          },
          { default: () => h("div", { "data-testid": "plain-slot" }, "FULLSCREEN") },
        ),
    });
    nonResizableApp.use(pinia);
    const nonResizableHtml = await renderToString(nonResizableApp);
    expect(nonResizableHtml).not.toContain('data-testid="app-resizable-drawer"');
    expect(nonResizableHtml).not.toContain("data-drawer-resize-handle");
    expect(nonResizableHtml).toContain('data-testid="plain-slot"');
  });

  it("persists clamped resized widths and emits dragging state", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const store = usePanelPreferencesStore(pinia);
    const onResize = vi.fn();
    const onDragging = vi.fn();

    let exposed: InstanceType<typeof AppResizableDrawer> | null = null;
    const Mount = {
      ...AppResizableDrawer,
      ssrRender: undefined,
      render: () => null,
    } as unknown as Component;
    const renderer = makeRenderer();
    const app = renderer.createApp({
      render: () =>
        h(Mount, {
          resizable: true,
          storageKey: "memberActivity",
          defaultWidth: 880,
          minWidth: 360,
          maxWidth: 1400,
          resizeLabel: "Resize activity drawer",
          onResize,
          onDragging,
          ref: (instance: unknown) => {
            exposed = instance as InstanceType<typeof AppResizableDrawer> | null;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.mount({ tag: "root", parent: null, children: [] });

    await nextTick();
    // Passive layout callbacks (e.g. initial mount or viewport clamp) must not overwrite saved preference
    exposed!.handleResize(42);
    expect(store.widths.memberActivity).toBeUndefined();

    exposed!.handleDragging(true);
    expect(exposed!.isDragging).toBe(true);
    expect(onDragging).toHaveBeenLastCalledWith(true);

    exposed!.handleResize(1050.4);
    expect(store.widths.memberActivity).toBe(1050);
    expect(onResize).toHaveBeenLastCalledWith(1050);

    // Clamps out-of-range sizes and ignores invalid sizes
    exposed!.handleResize(200);
    expect(store.widths.memberActivity).toBe(360);
    exposed!.handleResize(0);
    expect(store.widths.memberActivity).toBe(360);

    exposed!.handleDragging(false);
    expect(exposed!.isDragging).toBe(false);
    expect(onDragging).toHaveBeenLastCalledWith(false);

    // Keyboard resize persists width as well
    exposed!.handleResizeKeydown({ key: "ArrowLeft" } as KeyboardEvent);
    exposed!.handleResize(720);
    expect(store.widths.memberActivity).toBe(720);
    await Promise.resolve();
    exposed!.handleResize(500);
    expect(store.widths.memberActivity).toBe(720);
    app.unmount();
  });

  it("retains the latest dragged width across resizable true -> false -> true transitions", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const resizable = ref(true);

    let exposed: InstanceType<typeof AppResizableDrawer> | null = null;
    const Mount = {
      ...AppResizableDrawer,
      ssrRender: undefined,
      render: () => null,
    } as unknown as Component;
    const renderer = makeRenderer();
    const app = renderer.createApp({
      render: () =>
        h(Mount, {
          resizable: resizable.value,
          storageKey: "memberActivity",
          defaultWidth: 880,
          minWidth: 360,
          maxWidth: 1400,
          resizeLabel: "Resize activity drawer",
          ref: (instance: unknown) => {
            exposed = instance as InstanceType<typeof AppResizableDrawer> | null;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.mount({ tag: "root", parent: null, children: [] });

    await nextTick();
    expect(exposed!.initialWidth).toBe(880);
    exposed!.handleDragging(true);
    exposed!.handleResize(1100);
    exposed!.handleDragging(false);

    // Toggle fullscreen (resizable -> false) and restore (resizable -> true)
    resizable.value = false;
    await nextTick();
    resizable.value = true;
    await nextTick();
    expect(exposed!.initialWidth).toBe(1100);
    app.unmount();
  });
});
