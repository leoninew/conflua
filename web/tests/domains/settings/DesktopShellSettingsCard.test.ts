import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createRenderer, createSSRApp, h, nextTick, ssrContextKey, type SetupContext } from "vue";
import { renderToString } from "vue/server-renderer";

const mockFetchDesktopShellState = vi.fn();
const mockSaveDesktopCloseBehavior = vi.fn();

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    RadioGroupRoot: (
      props: { modelValue?: unknown; disabled?: boolean },
      { attrs, slots }: SetupContext,
    ) =>
      h(
        "div",
        {
          role: "radiogroup",
          class: attrs.class,
          "data-model-value": props.modelValue,
          "data-disabled": props.disabled ? "true" : undefined,
        },
        slots.default?.(),
      ),
    RadioGroupItem: (
      props: { value?: unknown; disabled?: boolean },
      { attrs, slots }: SetupContext,
    ) =>
      h(
        "button",
        {
          type: "button",
          role: "radio",
          class: attrs.class,
          "data-value": props.value,
          disabled: props.disabled || undefined,
          "data-disabled": props.disabled ? "true" : undefined,
        },
        slots.default?.(),
      ),
  };
});

vi.mock("@/services/desktopShellUx", () => ({
  fetchDesktopShellState: () => mockFetchDesktopShellState(),
  saveDesktopCloseBehavior: (behavior: string) => mockSaveDesktopCloseBehavior(behavior),
}));

import DesktopShellSettingsCard from "@/domains/settings/DesktopShellSettingsCard.vue";
import { createAppI18n } from "@/i18n";
import { useToastsStore } from "@/stores/toasts";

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

async function flushAsync() {
  await Promise.resolve();
  await Promise.resolve();
  await nextTick();
}

describe("DesktopShellSettingsCard", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    mockFetchDesktopShellState.mockReset();
    mockSaveDesktopCloseBehavior.mockReset();
  });

  afterEach(() => {
    vi.clearAllMocks();
  });

  it("renders title, section id, and all three close behavior options", async () => {
    const app = createSSRApp({
      render: () => h(DesktopShellSettingsCard, { sectionId: "settings-desktop-shell" }),
    });
    app.use(createPinia());
    app.use(createAppI18n("zh-CN"));

    const html = await renderToString(app);
    expect(html).toContain('id="settings-desktop-shell"');
    expect(html).toContain("桌面窗口与系统托盘");
    expect(html).toContain("每次询问");
    expect(html).toContain("最小化到系统托盘");
    expect(html).toContain("直接退出应用");
  });

  it("loads state on mount, disables minimize_to_tray when tray is unavailable, and saves changes with toast", async () => {
    mockFetchDesktopShellState.mockResolvedValueOnce({
      trayAvailable: false,
      closeBehavior: "ask",
      platform: "linux",
    });

    const pinia = createPinia();
    setActivePinia(pinia);
    const toasts = useToastsStore(pinia);
    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };

    let exposed:
      | {
          state: {
            value: { trayAvailable: boolean; closeBehavior: string; platform: string } | null;
          };
          trayUnavailable?: boolean;
          loadShellState: () => Promise<void>;
          selectCloseBehavior: (val: unknown) => Promise<void>;
        }
      | undefined;

    const CardMount = {
      ...DesktopShellSettingsCard,
      ssrRender: undefined,
      setup(props: Record<string, unknown>, ctx: SetupContext) {
        const result = (
          DesktopShellSettingsCard as unknown as {
            setup: (p: { sectionId: string }, c: SetupContext) => typeof exposed;
          }
        ).setup(props as { sectionId: string }, ctx);
        exposed = result;
        return result;
      },
      render() {
        return h("div");
      },
    };

    const app = renderer.createApp(CardMount, { sectionId: "settings-desktop-shell" });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(createAppI18n("zh-CN"));
    app.mount(container);
    await flushAsync();

    expect(mockFetchDesktopShellState).toHaveBeenCalledOnce();
    expect(exposed?.state.value).toEqual({
      trayAvailable: false,
      closeBehavior: "ask",
      platform: "linux",
    });

    // Guard blocks selecting minimize_to_tray when trayUnavailable is true
    await exposed?.selectCloseBehavior("minimize_to_tray");
    expect(mockSaveDesktopCloseBehavior).not.toHaveBeenCalled();

    // Selecting exit succeeds and shows toast
    mockSaveDesktopCloseBehavior.mockResolvedValueOnce({
      trayAvailable: false,
      closeBehavior: "exit",
      platform: "linux",
    });
    await exposed?.selectCloseBehavior("exit");
    expect(mockSaveDesktopCloseBehavior).toHaveBeenCalledWith("exit");
    expect(exposed?.state.value?.closeBehavior).toBe("exit");
    expect(
      toasts.items.some((item) => item.message.key === "desktopShell.closeBehaviorSaved"),
    ).toBe(true);

    // Reloading with trayAvailable: true enables minimize_to_tray
    mockFetchDesktopShellState.mockResolvedValueOnce({
      trayAvailable: true,
      closeBehavior: "ask",
      platform: "windows",
    });
    await exposed?.loadShellState();
    mockSaveDesktopCloseBehavior.mockResolvedValueOnce({
      trayAvailable: true,
      closeBehavior: "minimize_to_tray",
      platform: "windows",
    });
    await exposed?.selectCloseBehavior("minimize_to_tray");
    expect(mockSaveDesktopCloseBehavior).toHaveBeenLastCalledWith("minimize_to_tray");
    expect(exposed?.state.value?.closeBehavior).toBe("minimize_to_tray");

    app.unmount();
  });

  it("renders inline alert error when loading or saving desktop shell state fails", async () => {
    mockFetchDesktopShellState.mockRejectedValueOnce(new Error("bridge failure"));

    const pinia = createPinia();
    setActivePinia(pinia);
    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };

    let exposed:
      | {
          error: { value: { key: string } | null };
          loadShellState: () => Promise<void>;
          selectCloseBehavior: (val: unknown) => Promise<void>;
        }
      | undefined;

    const CardMount = {
      ...DesktopShellSettingsCard,
      ssrRender: undefined,
      setup(props: Record<string, unknown>, ctx: SetupContext) {
        const result = (
          DesktopShellSettingsCard as unknown as {
            setup: (p: { sectionId: string }, c: SetupContext) => typeof exposed;
          }
        ).setup(props as { sectionId: string }, ctx);
        exposed = result;
        return result;
      },
      render() {
        return h("div");
      },
    };

    const app = renderer.createApp(CardMount, { sectionId: "settings-desktop-shell" });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(createAppI18n("zh-CN"));
    app.mount(container);
    await flushAsync();

    expect(exposed?.error.value).toEqual({ key: "settings.loadFailed" });

    mockFetchDesktopShellState.mockResolvedValueOnce({
      trayAvailable: true,
      closeBehavior: "ask",
      platform: "windows",
    });
    await exposed?.loadShellState();
    expect(exposed?.error.value).toBeNull();

    mockSaveDesktopCloseBehavior.mockRejectedValueOnce(new Error("save failed"));
    await exposed?.selectCloseBehavior("minimize_to_tray");
    expect(exposed?.error.value).toEqual({ key: "errors.save" });

    app.unmount();
  });
});
