import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  createRenderer,
  createSSRApp,
  h,
  nextTick,
  ref,
  ssrContextKey,
  type SetupContext,
} from "vue";
import { createMemoryHistory, createRouter } from "vue-router";
import { renderToString } from "vue/server-renderer";

let tooltipRenderCount = 0;
let contentPropsList: Array<Record<string, unknown>> = [];
let mockAvailable = ref(true);
let mockLocalLabel = ref("Workstation");
const selectMock = vi.fn();

vi.mock("@/components/AppTooltip.vue", () => ({
  default: {
    name: "AppTooltip",
    props: ["text", "shortcut"],
    setup(_props: Record<string, unknown>, { slots }: SetupContext) {
      tooltipRenderCount += 1;
      return () => slots.default?.();
    },
  },
}));

vi.mock("@/domains/remote/desktopPeerSwitcher", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    useDesktopPeerSwitcher: () => ({
      available: mockAvailable,
      localLabel: mockLocalLabel,
      targets: ref([]),
      liveStatuses: ref({}),
      setLiveStatus: vi.fn(),
      pruneLiveStatuses: vi.fn(),
      probeTargetStatus: vi.fn(),
      openAddDialog: vi.fn(),
      openLocalAddresses: vi.fn(),
      openPairing: vi.fn(),
      select: selectMock,
    }),
  };
});

vi.mock("@/services/remotePeersApi", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    listPeerDirectory: vi.fn().mockResolvedValue({ localLabel: "Workstation", targets: [] }),
  };
});

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  return {
    ...actual,
    DropdownMenuRoot: passthrough,
    DropdownMenuTrigger: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("button", { type: "button", ...attrs }, slots.default?.()),
    DropdownMenuPortal: passthrough,
    DropdownMenuContent: (props: Record<string, unknown>, { attrs, slots }: SetupContext) => {
      contentPropsList.push({ ...props, ...attrs });
      return slots.default?.();
    },
    DropdownMenuSeparator: () => h("hr"),
    DropdownMenuGroup: passthrough,
    DropdownMenuLabel: passthrough,
    DropdownMenuItem: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", { role: "menuitem", ...attrs }, slots.default?.()),
  };
});

import DesktopPeerSwitcher from "@/domains/remote/DesktopPeerSwitcher.vue";
import { createAppI18n } from "@/i18n";
import { clearShortcutBinding, resetKeyboardShortcutsForTest } from "@/services/keyboardShortcuts";
import { resetRemoteContextForTest } from "@/services/remoteContext";

async function makeRouter() {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [{ path: "/", name: "room", component: { render: () => h("div") } }],
  });
  await router.push("/");
  await router.isReady();
  return router;
}

describe("DesktopPeerSwitcher component", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    resetRemoteContextForTest();
    resetKeyboardShortcutsForTest();
    tooltipRenderCount = 0;
    contentPropsList = [];
    mockAvailable = ref(true);
    mockLocalLabel = ref("Workstation");
    selectMock.mockReset();
    vi.stubGlobal("navigator", {
      platform: "Win32",
      userAgent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64)",
    });
  });

  afterEach(() => {
    resetRemoteContextForTest();
    resetKeyboardShortcutsForTest();
    vi.unstubAllGlobals();
    vi.clearAllMocks();
  });

  it("renders sidebar and rail triggers without AppTooltip wrapper, enables loop, and includes shortcut hint", async () => {
    const router = await makeRouter();

    for (const rail of [false, true]) {
      tooltipRenderCount = 0;
      contentPropsList = [];
      const app = createSSRApp({
        render: () => h(DesktopPeerSwitcher, { rail }),
      });
      app.use(createPinia());
      app.use(router);
      app.use(createAppI18n("zh-CN"));
      const html = await renderToString(app);

      expect(tooltipRenderCount).toBe(0);
      expect(html).toContain('title="切换设备 · Workstation (本机) (Ctrl + J)"');
      expect(html).toContain('aria-keyshortcuts="Control+J"');
      expect("loop" in (contentPropsList[0] ?? {})).toBe(true);
    }

    // Cancelled shortcut omits empty parens and aria-keyshortcuts
    clearShortcutBinding("switch-device");
    const cancelledApp = createSSRApp({
      render: () => h(DesktopPeerSwitcher),
    });
    cancelledApp.use(createPinia());
    cancelledApp.use(router);
    cancelledApp.use(createAppI18n("zh-CN"));
    const cancelledHtml = await renderToString(cancelledApp);
    expect(cancelledHtml).toContain('title="切换设备 · Workstation (本机)"');
    expect(cancelledHtml).not.toContain("()");
    expect(cancelledHtml).not.toContain("aria-keyshortcuts");
  });

  it("toggles menu with switch-device shortcut, highlights current/first item, and restores focus on close", async () => {
    const router = await makeRouter();
    let keydownHandlers: Array<(event: KeyboardEvent) => void> = [];
    const previousFocus = {
      isConnected: true,
      focus: vi.fn(),
    } as unknown as HTMLElement;

    vi.stubGlobal("window", {
      matchMedia: () => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
      addEventListener: (type: string, handler: (event: KeyboardEvent) => void) => {
        if (type === "keydown") {
          keydownHandlers.push(handler);
        }
      },
      removeEventListener: (type: string, handler: (event: KeyboardEvent) => void) => {
        if (type === "keydown") {
          keydownHandlers = keydownHandlers.filter((item) => item !== handler);
        }
      },
    });
    vi.stubGlobal("HTMLElement", class {});
    Object.setPrototypeOf(
      previousFocus,
      (globalThis as unknown as { HTMLElement: { prototype: object } }).HTMLElement.prototype,
    );
    vi.stubGlobal("document", {
      activeElement: previousFocus,
      querySelector: () => null,
    });

    interface MockNode {
      tag: string;
      parent: MockNode | null;
      children: MockNode[];
    }
    const renderer = createRenderer<MockNode, MockNode>({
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

    const PeerMount = {
      ...DesktopPeerSwitcher,
      render: () => null,
    } as unknown as typeof DesktopPeerSwitcher;
    const container: MockNode = { tag: "root", parent: null, children: [] };

    // headerIcon mode must not intercept switch-device
    const headerApp = renderer.createApp({
      render: () => h(PeerMount, { headerIcon: true }),
    });
    headerApp.provide(ssrContextKey, { modules: new Set() });
    headerApp.use(createPinia());
    headerApp.use(router);
    headerApp.use(createAppI18n("zh-CN"));
    headerApp.mount(container);

    const shortcutEvent = {
      code: "KeyJ",
      key: "j",
      ctrlKey: true,
      shiftKey: false,
      metaKey: false,
      altKey: false,
      repeat: false,
      isComposing: false,
      keyCode: 0,
      preventDefault: vi.fn(),
      stopPropagation: vi.fn(),
    } as unknown as KeyboardEvent;
    keydownHandlers.forEach((fn) => fn(shortcutEvent));
    expect(shortcutEvent.preventDefault).not.toHaveBeenCalled();
    headerApp.unmount();

    // Sidebar mode responds when available
    let exposed: InstanceType<typeof DesktopPeerSwitcher> | null = null;
    const sidebarApp = renderer.createApp({
      render: () =>
        h(PeerMount, {
          ref: (instance: unknown) => {
            exposed = instance as InstanceType<typeof DesktopPeerSwitcher> | null;
          },
        }),
    });
    sidebarApp.provide(ssrContextKey, { modules: new Set() });
    sidebarApp.use(createPinia());
    sidebarApp.use(router);
    sidebarApp.use(createAppI18n("zh-CN"));
    sidebarApp.mount(container);

    // Unavailable ignores shortcut
    mockAvailable.value = false;
    keydownHandlers.forEach((fn) => fn(shortcutEvent));
    expect(shortcutEvent.preventDefault).not.toHaveBeenCalled();

    // Available opens controlled menu
    mockAvailable.value = true;
    keydownHandlers.forEach((fn) => fn(shortcutEvent));
    await nextTick();
    expect(shortcutEvent.preventDefault).toHaveBeenCalledOnce();
    expect(exposed!.menuOpen).toBe(true);

    // Falls back to first collection item when no aria-current item is found
    const firstItem = { focus: vi.fn() } as unknown as HTMLElement;
    const menuEl = {
      querySelector: vi.fn((selector: string) =>
        selector.includes('aria-current="true"') ? null : firstItem,
      ),
    } as unknown as HTMLElement;
    Object.setPrototypeOf(
      menuEl,
      (globalThis as unknown as { HTMLElement: { prototype: object } }).HTMLElement.prototype,
    );
    const openFocusEvent = {
      target: menuEl,
      currentTarget: menuEl,
      preventDefault: vi.fn(),
    } as unknown as Event;
    exposed!.handleOpenAutoFocus(openFocusEvent);
    expect(openFocusEvent.preventDefault).toHaveBeenCalledOnce();
    expect(firstItem.focus).toHaveBeenCalledOnce();

    // Selecting local suppresses previousFocus restoration
    exposed!.chooseLocal();
    expect(selectMock).toHaveBeenCalledOnce();
    const afterSelectCloseEvent = { preventDefault: vi.fn() } as unknown as Event;
    exposed!.handleCloseAutoFocus(afterSelectCloseEvent);
    expect(afterSelectCloseEvent.preventDefault).toHaveBeenCalledOnce();
    expect(previousFocus.focus).not.toHaveBeenCalled();

    // Closing via second shortcut restores previousFocus when not selected
    keydownHandlers.forEach((fn) => fn(shortcutEvent));
    await nextTick();
    expect(exposed!.menuOpen).toBe(true);
    keydownHandlers.forEach((fn) => fn(shortcutEvent));
    await nextTick();
    expect(exposed!.menuOpen).toBe(false);
    const cancelCloseEvent = { preventDefault: vi.fn() } as unknown as Event;
    exposed!.handleCloseAutoFocus(cancelCloseEvent);
    expect(cancelCloseEvent.preventDefault).toHaveBeenCalledOnce();
    expect(previousFocus.focus).toHaveBeenCalledOnce();

    sidebarApp.unmount();
  });
});
