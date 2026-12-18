import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createRenderer, createSSRApp, h, nextTick, ssrContextKey, type SetupContext } from "vue";
import { renderToString } from "vue/server-renderer";

const shellMocks = vi.hoisted(() => ({
  isAndroid: false,
}));

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    RadioGroupRoot: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", { role: "radiogroup", class: attrs.class }, slots.default?.()),
    RadioGroupItem: (props: { value?: unknown }, { attrs, slots }: SetupContext) =>
      h(
        "button",
        { type: "button", role: "radio", class: attrs.class, "data-value": props.value },
        slots.default?.(),
      ),
  };
});

vi.mock("@/services/capacitorShell", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    isAndroidShell: () => shellMocks.isAndroid,
  };
});

import AppearanceSettingsCard from "@/domains/settings/AppearanceSettingsCard.vue";
import { createAppI18n } from "@/i18n";
import { resetUiZoomForTest, useUiZoom } from "@/services/uiZoom";

interface MockNode {
  tag: string;
  props: Record<string, unknown>;
  parent: MockNode | null;
  children: MockNode[];
}

function createMockRenderer() {
  return createRenderer<MockNode, MockNode>({
    patchProp: (el, key, _prev, next) => {
      el.props[key] = next;
    },
    insert(child, parent, anchor) {
      child.parent = parent;
      if (anchor) {
        const index = parent.children.indexOf(anchor);
        if (index >= 0) {
          parent.children.splice(index, 0, child);
          return;
        }
      }
      parent.children.push(child);
    },
    remove(child) {
      if (!child.parent) {
        return;
      }
      const index = child.parent.children.indexOf(child);
      if (index >= 0) {
        child.parent.children.splice(index, 1);
      }
    },
    createElement: (tag) => ({ tag, props: {}, parent: null, children: [] }),
    createText: (text) => ({ tag: "#text", props: { text }, parent: null, children: [] }),
    createComment: (text) => ({ tag: "#comment", props: { text }, parent: null, children: [] }),
    setText: () => {},
    setElementText: () => {},
    parentNode: (node) => node.parent,
    nextSibling: (node) => {
      if (!node.parent) {
        return null;
      }
      const index = node.parent.children.indexOf(node);
      return index >= 0 ? (node.parent.children[index + 1] ?? null) : null;
    },
  });
}

function stubBrowserEnv(initialMobile = false) {
  let changeListener: ((event: { matches: boolean }) => void) | undefined;
  const mediaQueryList = {
    matches: initialMobile,
    addEventListener: vi.fn((event: string, listener: (ev: { matches: boolean }) => void) => {
      if (event === "change") {
        changeListener = listener;
      }
    }),
    removeEventListener: vi.fn((event: string, listener: (ev: { matches: boolean }) => void) => {
      if (event === "change" && changeListener === listener) {
        changeListener = undefined;
      }
    }),
  };
  const style = {
    setProperty: vi.fn(),
    removeProperty: vi.fn(),
  };
  vi.stubGlobal("window", {
    matchMedia: vi.fn(() => mediaQueryList),
  });
  vi.stubGlobal("document", {
    documentElement: { style },
  });
  return {
    mediaQueryList,
    triggerMobileChange(matches: boolean) {
      mediaQueryList.matches = matches;
      changeListener?.({ matches });
    },
  };
}

describe("AppearanceSettingsCard UI zoom controls", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    resetUiZoomForTest();
    shellMocks.isAndroid = false;
  });

  afterEach(() => {
    resetUiZoomForTest();
    vi.unstubAllGlobals();
    vi.clearAllMocks();
  });

  it("shows zoom controls on PC desktop viewport and hides them on mobile or Android shell", async () => {
    stubBrowserEnv(false);
    const pcApp = createSSRApp({
      render: () => h(AppearanceSettingsCard, { sectionId: "settings-appearance", local: true }),
    });
    pcApp.use(createPinia());
    pcApp.use(createAppI18n("zh-CN"));
    const pcHtml = await renderToString(pcApp);

    expect(pcHtml).toContain("界面缩放");
    expect(pcHtml).toContain('role="spinbutton"');
    expect(pcHtml).toContain('data-testid="appearance-zoom-value"');
    expect(pcHtml).toContain('value="100%"');
    expect(pcHtml).toContain('data-zoom-action="out"');
    expect(pcHtml).toContain('data-zoom-action="in"');
    expect(pcHtml).toContain('data-zoom-action="reset"');

    // Mobile viewport hides zoom controls
    stubBrowserEnv(true);
    const mobileApp = createSSRApp({
      render: () => h(AppearanceSettingsCard, { sectionId: "settings-appearance", local: true }),
    });
    mobileApp.use(createPinia());
    mobileApp.use(createAppI18n("zh-CN"));
    const mobileHtml = await renderToString(mobileApp);
    expect(mobileHtml).not.toContain('data-testid="appearance-zoom-value"');

    // Android shell hides zoom controls even on wide viewport
    stubBrowserEnv(false);
    shellMocks.isAndroid = true;
    const androidApp = createSSRApp({
      render: () => h(AppearanceSettingsCard, { sectionId: "settings-appearance", local: true }),
    });
    androidApp.use(createPinia());
    androidApp.use(createAppI18n("zh-CN"));
    const androidHtml = await renderToString(androidApp);
    expect(androidHtml).not.toContain('data-testid="appearance-zoom-value"');
  });

  it("updates zoom percentage, disables boundaries, and cleans up viewport listener on unmount", async () => {
    const env = stubBrowserEnv(false);
    const uiZoom = useUiZoom();
    uiZoom.setZoom(130);

    const atMaxApp = createSSRApp({
      render: () => h(AppearanceSettingsCard, { sectionId: "settings-appearance", local: true }),
    });
    atMaxApp.use(createPinia());
    atMaxApp.use(createAppI18n("zh-CN"));
    const atMaxHtml = await renderToString(atMaxApp);
    expect(atMaxHtml).toContain('value="130%"');
    expect(atMaxHtml).toMatch(/<button[^>]*disabled[^>]*data-zoom-action="in"/);

    uiZoom.setZoom(85);
    const atMinApp = createSSRApp({
      render: () => h(AppearanceSettingsCard, { sectionId: "settings-appearance", local: true }),
    });
    atMinApp.use(createPinia());
    atMinApp.use(createAppI18n("zh-CN"));
    const atMinHtml = await renderToString(atMinApp);
    expect(atMinHtml).toContain('value="85%"');
    expect(atMinHtml).toMatch(/<button[^>]*disabled[^>]*data-zoom-action="out"/);

    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };
    let setupResult: { showZoomControls: { value: boolean } } | undefined;
    const CardWrapper = {
      ...AppearanceSettingsCard,
      ssrRender: undefined,
      setup(props: Record<string, unknown>, ctx: SetupContext) {
        const result = (
          AppearanceSettingsCard as unknown as {
            setup: (
              p: { sectionId: string; local?: boolean },
              c: SetupContext,
            ) => { showZoomControls: { value: boolean } };
          }
        ).setup(props as { sectionId: string; local?: boolean }, ctx);
        setupResult = result;
        return result;
      },
      render() {
        return h("div");
      },
    };
    const app = renderer.createApp(CardWrapper, {
      sectionId: "settings-appearance",
      local: true,
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(createPinia());
    app.use(createAppI18n("zh-CN"));
    app.mount(container);
    await nextTick();

    expect(setupResult?.showZoomControls.value).toBe(true);
    expect(env.mediaQueryList.addEventListener).toHaveBeenCalledWith(
      "change",
      expect.any(Function),
    );

    env.triggerMobileChange(true);
    await nextTick();
    expect(setupResult?.showZoomControls.value).toBe(false);

    app.unmount();
    expect(env.mediaQueryList.removeEventListener).toHaveBeenCalledWith(
      "change",
      expect.any(Function),
    );
  });
});
