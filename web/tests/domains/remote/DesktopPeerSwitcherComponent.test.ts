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
let mockTargets = ref<RemotePeerTargetView[]>([]);
let mockLiveStatuses = ref<Record<string, DeviceLiveStatus>>({});
const selectMock = vi.fn();
const probeTargetStatusMock = vi.fn();
const listPeerDirectoryMock = vi.fn();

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
      targets: mockTargets,
      liveStatuses: mockLiveStatuses,
      setLiveStatus: vi.fn(),
      pruneLiveStatuses: vi.fn(),
      probeTargetStatus: (...args: unknown[]) => probeTargetStatusMock(...args),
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
    listPeerDirectory: (...args: unknown[]) => listPeerDirectoryMock(...args),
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
    DropdownMenuGroup: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", { role: "group", ...attrs }, slots.default?.()),
    DropdownMenuLabel: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", { ...attrs }, slots.default?.()),
    DropdownMenuSeparator: (_props: Record<string, unknown>, { attrs }: SetupContext) =>
      h("hr", { ...attrs }),
    DropdownMenuItem: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", { role: "menuitem", ...attrs }, slots.default?.()),
  };
});

import DesktopPeerSwitcher from "@/domains/remote/DesktopPeerSwitcher.vue";
import type { DeviceLiveStatus } from "@/domains/settings/unifiedDeviceTypes";
import { createAppI18n } from "@/i18n";
import {
  clearShortcutBinding,
  resetKeyboardShortcutsForTest,
  setShortcutBinding,
} from "@/services/keyboardShortcuts";
import { resetRemoteContextForTest } from "@/services/remoteContext";
import type { RemotePeerTargetView } from "@/services/remotePeersApi";
import { desktopPeer } from "../../fixtures/desktopPeer";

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
    mockTargets = ref([]);
    mockLiveStatuses = ref({});
    selectMock.mockReset();
    probeTargetStatusMock.mockReset().mockResolvedValue(undefined);
    listPeerDirectoryMock.mockReset().mockResolvedValue({ localLabel: "Workstation", targets: [] });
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
      expect(typeof contentPropsList[0]?.onKeydown).toBe("function");
      expect(typeof contentPropsList[0]?.onPointermove).toBe("function");
      expect(String(contentPropsList[0]?.class ?? "")).not.toContain("is-keyboard-nav");

      if (!rail) {
        const triggerMatch = html.match(
          /<button[^>]*class="remote-instance-button"[\s\S]*?<\/button>/,
        );
        expect(triggerMatch?.[0]).toBeTruthy();
        const triggerHtml = triggerMatch![0];
        // Left icon uses ArrowLeftRight (.remote-instance-icon), not activeIcon (monitor)
        expect(triggerHtml).toContain("lucide-arrow-left-right");
        expect(triggerHtml).toContain("remote-instance-icon");
        expect(triggerHtml).not.toContain("lucide-monitor");
        // Right action renders Ctrl + J keycaps without ArrowLeftRight
        expect(triggerHtml).toMatch(/class="remote-instance-shortcut-kbd"[^>]*>Ctrl<\/kbd>/);
        expect(triggerHtml).toMatch(/class="remote-instance-shortcut-kbd"[^>]*>J<\/kbd>/);
        expect(triggerHtml).not.toContain("remote-instance-action-label");
      } else {
        // Rail trigger keeps activeIcon (monitor)
        const railMatch = html.match(/<button[^>]*desktop-peer-rail-trigger[\s\S]*?<\/button>/);
        expect(railMatch?.[0]).toContain("lucide-monitor");
        expect(railMatch?.[0]).not.toContain("remote-instance-shortcut-kbd");
      }
    }

    // Drawer trigger renders action label without shortcut keycaps
    const drawerApp = createSSRApp({
      render: () => h(DesktopPeerSwitcher, { inDrawer: true }),
    });
    drawerApp.use(createPinia());
    drawerApp.use(router);
    drawerApp.use(createAppI18n("zh-CN"));
    const drawerHtml = await renderToString(drawerApp);
    expect(drawerHtml).toContain("remote-instance-action-label");
    expect(drawerHtml).not.toContain("remote-instance-shortcut-kbd");

    // Customized shortcut updates keycaps reactively
    setShortcutBinding("switch-device", {
      code: "KeyD",
      keyFallback: "d",
      mod: true,
      shift: true,
    });
    const customApp = createSSRApp({
      render: () => h(DesktopPeerSwitcher),
    });
    customApp.use(createPinia());
    customApp.use(router);
    customApp.use(createAppI18n("zh-CN"));
    const customHtml = await renderToString(customApp);
    expect(customHtml).toMatch(/class="remote-instance-shortcut-kbd"[^>]*>Ctrl<\/kbd>/);
    expect(customHtml).toMatch(/class="remote-instance-shortcut-kbd"[^>]*>Shift<\/kbd>/);
    expect(customHtml).toMatch(/class="remote-instance-shortcut-kbd"[^>]*>D<\/kbd>/);

    // Cancelled shortcut omits empty parens, aria-keyshortcuts, keycaps, and empty action wrapper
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
    expect(cancelledHtml).not.toContain("remote-instance-shortcut-kbd");
    expect(cancelledHtml).not.toContain("remote-instance-action");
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
    expect(exposed!.keyboardNavActive).toBe(false);

    // Arrow / Home / End activate keyboard nav outline; pointer move and close reset it
    exposed!.handleMenuKeydown({
      key: "Tab",
      altKey: false,
      ctrlKey: false,
      metaKey: false,
      isComposing: false,
    } as KeyboardEvent);
    expect(exposed!.keyboardNavActive).toBe(false);

    exposed!.handleMenuKeydown({
      key: "ArrowDown",
      altKey: false,
      ctrlKey: false,
      metaKey: false,
      isComposing: false,
    } as KeyboardEvent);
    expect(exposed!.keyboardNavActive).toBe(true);

    exposed!.handleMenuPointerMove();
    expect(exposed!.keyboardNavActive).toBe(false);

    exposed!.handleMenuKeydown({
      key: "End",
      altKey: false,
      ctrlKey: false,
      metaKey: false,
      isComposing: false,
    } as KeyboardEvent);
    expect(exposed!.keyboardNavActive).toBe(true);

    keydownHandlers.forEach((fn) => fn(shortcutEvent));
    await nextTick();
    expect(exposed!.menuOpen).toBe(false);
    expect(exposed!.keyboardNavActive).toBe(false);
    const cancelCloseEvent = { preventDefault: vi.fn() } as unknown as Event;
    exposed!.handleCloseAutoFocus(cancelCloseEvent);
    expect(cancelCloseEvent.preventDefault).toHaveBeenCalledOnce();
    expect(previousFocus.focus).toHaveBeenCalledOnce();

    sidebarApp.unmount();
  });

  it("frames device groups in lightweight cards, orders LAN first, and hides offline remote endpoints", async () => {
    const router = await makeRouter();
    mockTargets.value = [
      desktopPeer({
        targetId: "peer-gate",
        label: "Studio PC",
        mode: "gate",
        baseUrl: "https://conflua.preflite.cn",
        serverDeviceId: "studio-01",
      }),
      desktopPeer({
        targetId: "peer-lan",
        label: "Studio PC",
        mode: "lan",
        baseUrl: "http://10.126.126.5:9082",
        serverDeviceId: "studio-01",
      }),
      desktopPeer({
        targetId: "peer-office",
        label: "Office Mac",
        mode: "gate",
        baseUrl: "https://office.preflite.cn",
        serverDeviceId: "office-01",
      }),
      desktopPeer({
        targetId: "peer-offline",
        label: "Sleeping Box",
        mode: "gate",
        baseUrl: "https://sleep.preflite.cn",
        serverDeviceId: "sleep-01",
      }),
    ];
    mockLiveStatuses.value = {
      "peer-lan": "online",
      "peer-gate": "online",
      "peer-office": "online",
      "peer-offline": "offline",
    };

    const app = createSSRApp({
      render: () => h(DesktopPeerSwitcher),
    });
    app.use(createPinia());
    app.use(router);
    app.use(createAppI18n("zh-CN"));
    const html = await renderToString(app);

    // Only one separator exists (above the footer actions), never between local and remote devices
    expect(html.match(/<hr\b/g)).toHaveLength(1);
    expect(html.indexOf("peer-menu-local-card")).toBeGreaterThan(html.indexOf("peer-menu-list"));
    expect(html.indexOf("peer-menu-local-card")).toBeLessThan(html.indexOf("peer-device-group"));
    expect(html.indexOf("peer-device-group")).toBeLessThan(html.indexOf("<hr"));
    expect(html.indexOf("<hr")).toBeLessThan(html.indexOf("peer-menu-footer"));

    // Local and online remote hosts render in uniform lightweight cards; offline hosts are hidden
    expect(html.match(/peer-menu-card/g)).toHaveLength(3);
    expect(html.match(/peer-device-group-header/g)).toHaveLength(2);
    expect(html.match(/lucide-monitor-cloud/g)).toHaveLength(2);
    expect(html.match(/peer-menu-endpoint(?=["\s])/g)).toHaveLength(3);
    expect(html).not.toContain("peer-menu-single");
    expect(html.indexOf("10.126.126.5:9082")).toBeLessThan(html.indexOf("conflua.preflite.cn"));
    expect(html).not.toContain("Sleeping Box");
    expect(html).not.toContain("sleep.preflite.cn");
    expect(html).not.toContain('data-status="offline"');

    // When one endpoint of a multi-endpoint device goes offline, only the online endpoint remains
    mockLiveStatuses.value = {
      "peer-lan": "offline",
      "peer-gate": "online",
      "peer-office": "offline",
      "peer-offline": "offline",
    };
    const filteredApp = createSSRApp({
      render: () => h(DesktopPeerSwitcher),
    });
    filteredApp.use(createPinia());
    filteredApp.use(router);
    filteredApp.use(createAppI18n("zh-CN"));
    const filteredHtml = await renderToString(filteredApp);

    expect(filteredHtml.match(/peer-menu-card/g)).toHaveLength(2);
    expect(filteredHtml.match(/peer-device-group-header/g)).toHaveLength(1);
    expect(filteredHtml.match(/peer-menu-endpoint(?=["\s])/g)).toHaveLength(1);
    expect(filteredHtml).toContain("Studio PC");
    expect(filteredHtml).toContain("conflua.preflite.cn");
    expect(filteredHtml).not.toContain("10.126.126.5:9082");
    expect(filteredHtml).not.toContain("Office Mac");
    expect(filteredHtml).not.toContain("peer-menu-status");
  });

  it("shows probing and hidden-offline status hints when all configured remote devices are offline", async () => {
    const router = await makeRouter();
    const peerA = desktopPeer({
      targetId: "peer-a-lan",
      label: "Lab PC",
      mode: "lan",
      baseUrl: "http://10.0.0.2:9082",
      serverDeviceId: "dev-lab",
    });
    const peerAGate = desktopPeer({
      targetId: "peer-a-gate",
      label: "Lab PC",
      mode: "gate",
      baseUrl: "https://gate.example.com",
      serverDeviceId: "dev-lab",
    });
    const peerB = desktopPeer({
      targetId: "peer-b-gate",
      label: "MacBook",
      mode: "gate",
      baseUrl: "https://gate.example.com",
      serverDeviceId: "dev-mac",
    });

    // Empty remote list renders no status row.
    mockTargets.value = [];
    mockLiveStatuses.value = {};
    const emptyApp = createSSRApp({ render: () => h(DesktopPeerSwitcher) });
    emptyApp.use(createPinia());
    emptyApp.use(router);
    emptyApp.use(createAppI18n("zh-CN"));
    expect(await renderToString(emptyApp)).not.toContain("peer-menu-status");

    // All configured remote targets offline (2 distinct devices) -> shows offline count hint.
    mockTargets.value = [peerA, peerAGate, peerB];
    mockLiveStatuses.value = {
      "peer-a-lan": "offline",
      "peer-a-gate": "offline",
      "peer-b-gate": "offline",
    };
    const offlineApp = createSSRApp({ render: () => h(DesktopPeerSwitcher) });
    offlineApp.use(createPinia());
    offlineApp.use(router);
    offlineApp.use(createAppI18n("zh-CN"));
    const offlineHtml = await renderToString(offlineApp);
    expect(offlineHtml).toContain("peer-menu-status");
    expect(offlineHtml).toContain("其他 2 台设备当前离线");

    // Opening the menu sets probingMenu=true while background probes are in flight,
    // and resets probingMenu=false once all probes settle.
    listPeerDirectoryMock.mockResolvedValueOnce({
      localLabel: "Workstation",
      targets: [peerA, peerAGate, peerB],
    });
    const resolvers: Array<() => void> = [];
    probeTargetStatusMock.mockImplementation(
      () =>
        new Promise<void>((resolve) => {
          resolvers.push(resolve);
        }),
    );

    const renderer = createRenderer({
      patchProp: () => undefined,
      insert: () => undefined,
      remove: () => undefined,
      createElement: () => ({}),
      createText: () => ({}),
      createComment: () => ({}),
      setText: () => undefined,
      setElementText: () => undefined,
      parentNode: () => null,
      nextSibling: () => null,
    });
    const PeerMount = {
      ...DesktopPeerSwitcher,
      render: () => null,
    } as unknown as typeof DesktopPeerSwitcher;
    let exposed: InstanceType<typeof DesktopPeerSwitcher> | null = null;
    const mountApp = renderer.createApp({
      render: () =>
        h(PeerMount, {
          ref: (instance: unknown) => {
            exposed = instance as InstanceType<typeof DesktopPeerSwitcher> | null;
          },
        }),
    });
    mountApp.provide(ssrContextKey, { modules: new Set() });
    mountApp.use(createPinia());
    mountApp.use(router);
    mountApp.use(createAppI18n("zh-CN"));
    mountApp.mount({});

    exposed!.handleMenuOpenChange(true);
    expect(exposed!.probingMenu).toBe(true);
    expect(exposed!.hiddenOfflineDeviceCount).toBe(2);
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(probeTargetStatusMock).toHaveBeenCalledTimes(3);
    expect(exposed!.probingMenu).toBe(true);

    for (const resolve of resolvers) {
      resolve();
    }
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(exposed!.probingMenu).toBe(false);
    mountApp.unmount();
  });
});
