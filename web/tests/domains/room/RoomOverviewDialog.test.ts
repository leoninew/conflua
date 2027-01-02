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
import { createMemoryHistory, createRouter } from "vue-router";
import { renderToString } from "vue/server-renderer";

import type { Room } from "@/services/roomApi";
import type * as desktopBridgeModule from "@/services/shell/desktopBridge";

const sampleRooms: Room[] = [
  {
    id: "room-1",
    name: "Alpha",
    workspacePath: "D:/work/alpha",
    rawWorkspacePath: "D:/work/alpha",
    description: "",
  },
  {
    id: "room-2",
    name: "Beta",
    workspacePath: "D:/work/beta",
    rawWorkspacePath: "D:/work/beta",
    description: "",
  },
  {
    id: "room-3",
    name: "Gamma",
    workspacePath: "D:/work/gamma",
    rawWorkspacePath: "D:/work/gamma",
    description: "",
  },
];

let capturedSearchProps: Record<string, unknown> = {};
let capturedOverviewDialogOpen: boolean | undefined;
let renderClosedDialogs = false;
let tooltipPropsList: Array<Record<string, unknown>> = [];
const capturedDropdownItems: Array<{
  menuLabel?: string;
  label: string;
  disabled: boolean;
  onSelect?: () => void;
}> = [];
let currentMenuLabel: string | undefined;
const mockCrudRooms = ref<Room[]>([...sampleRooms]);
const mockCrudLoading = ref(false);
const mockCrudLoadFailed = ref(false);
const startCreateMock = vi.fn();
const selectRoomMock = vi.fn();
const desktopBridgeMocks = vi.hoisted(() => ({
  bridge: undefined as desktopBridgeModule.DesktopShellBridge | undefined,
}));

vi.mock("@/services/shell/desktopBridge", async (importOriginal) => {
  const actual = await importOriginal<typeof desktopBridgeModule>();
  return {
    ...actual,
    getDesktopShellBridge: () =>
      typeof window !== "undefined" &&
      window.__confluaDesktopShell?.kind === "tauri" &&
      desktopBridgeMocks.bridge
        ? desktopBridgeMocks.bridge
        : actual.getDesktopShellBridge(),
  };
});

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  return {
    ...actual,
    Primitive: (props: { as?: string }, { attrs, slots }: SetupContext) =>
      h(props.as || "div", attrs, slots.default?.()),
    DialogRoot: (props: { open?: boolean }, { slots }: SetupContext) => {
      capturedOverviewDialogOpen = props.open;
      return props.open || renderClosedDialogs
        ? h("div", { "data-dialog-open": props.open ? "true" : "false" }, slots.default?.())
        : null;
    },
    DialogPortal: passthrough,
    DialogOverlay: () => h("div", { class: "dialog-overlay" }),
    DialogContent: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", { role: "dialog", class: attrs.class }, slots.default?.()),
    DialogTitle: (_props: Record<string, unknown>, { slots }: SetupContext) =>
      h("h2", slots.default?.()),
    DialogClose: passthrough,
    DialogTrigger: passthrough,
    DropdownMenuRoot: passthrough,
    DropdownMenuTrigger: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("button", { type: "button", ...attrs }, slots.default?.()),
    DropdownMenuPortal: passthrough,
    DropdownMenuContent: (props: Record<string, unknown>, { attrs, slots }: SetupContext) => {
      const label = attrs["aria-label"] ?? props["aria-label"];
      currentMenuLabel = typeof label === "string" ? label : undefined;
      return slots.default?.();
    },
    DropdownMenuItem: (props: Record<string, unknown>, { attrs, slots }: SetupContext) => {
      const rendered = slots.default?.() ?? [];
      const text = rendered
        .map((vnode) => (typeof vnode.children === "string" ? vnode.children : ""))
        .join("")
        .trim();
      const disabled = Boolean(props.disabled ?? attrs.disabled);
      const onSelect = attrs.onSelect ?? props.onSelect;
      capturedDropdownItems.push({
        menuLabel: currentMenuLabel,
        label: text,
        disabled,
        onSelect: typeof onSelect === "function" ? (onSelect as () => void) : undefined,
      });
      return h("button", { type: "button", disabled }, rendered);
    },
    DropdownMenuCheckboxItem: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", { ...attrs, role: "menuitemcheckbox" }, slots.default?.()),
    DropdownMenuItemIndicator: passthrough,
    DropdownMenuRadioGroup: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", attrs, slots.default?.()),
    DropdownMenuRadioItem: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", { ...attrs, role: "menuitemradio" }, slots.default?.()),
    DropdownMenuSeparator: () => h("hr"),
    TooltipProvider: passthrough,
    TooltipRoot: passthrough,
    TooltipTrigger: passthrough,
    TooltipPortal: passthrough,
    TooltipContent: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", { class: attrs.class }, slots.default?.()),
    TooltipArrow: () => h("span"),
  };
});

vi.mock("@/components/AppInput.vue", () => ({
  default: {
    name: "AppInput",
    props: ["modelValue", "placeholder", "ariaLabel", "clearLabel"],
    emits: ["update:modelValue"],
    setup(_props: Record<string, unknown>, { attrs }: SetupContext) {
      return () => {
        capturedSearchProps = attrs;
        return h("input", { id: attrs.id, ...attrs });
      };
    },
  },
}));

vi.mock("@/components/AppTooltip.vue", () => ({
  default: {
    name: "AppTooltip",
    props: ["text", "shortcut"],
    setup(props: Record<string, unknown>, { slots }: SetupContext) {
      tooltipPropsList.push({ ...props });
      return () => slots.default?.();
    },
  },
}));

vi.mock("@/domains/room/useRoomCrud", () => ({
  useRoomCrud: () => ({
    rooms: mockCrudRooms,
    moveRoom: vi.fn(),
    loading: mockCrudLoading,
    saving: ref(false),
    loadFailed: mockCrudLoadFailed,
    editingRoom: ref(undefined),
    roomDialogMode: ref(undefined),
    roomDialogError: ref(null),
    roomToDelete: ref(undefined),
    deleting: ref(false),
    deleteError: ref(null),
    roomDeletionPartial: ref(undefined),
    closeDeleteDialog: vi.fn(),
    deleteRoom: vi.fn(),
    load: vi.fn(),
    selectRoom: selectRoomMock,
    startCreate: startCreateMock,
    saveRoom: vi.fn(),
    startEdit: vi.fn(),
    renameRoom: vi.fn(),
    closeRoomDialog: vi.fn(),
    startDelete: vi.fn(),
  }),
}));

import RoomOverviewDialog from "@/domains/room/RoomOverviewDialog.vue";
import RoomOverviewItem from "@/domains/room/RoomOverviewItem.vue";
import RoomSwitcher from "@/domains/room/RoomSwitcher.vue";
import { createAppI18n } from "@/i18n";
import { appCacheKey } from "@/services/cacheKeys";
import {
  CONTEXT_MENU_TARGET_CLASS,
  isContextMenuOpen,
  resetContextMenuForTest,
  useContextMenu,
} from "@/services/contextMenu";
import { resetDesktopShellUxForTest } from "@/services/desktopShellUx";
import { clearShortcutBinding, resetKeyboardShortcutsForTest } from "@/services/keyboardShortcuts";
import { resetRemoteContextForTest, selectDesktopPeer } from "@/services/remoteContext";
import { useNavigationActivity } from "@/stores/navigationActivity";
import { useToastsStore } from "@/stores/toasts";
import { useUiOrderStore } from "@/stores/uiOrder";
import { desktopPeer } from "../../fixtures/desktopPeer";

function makeKeyEvent(key: string, extra: Partial<{ altKey: boolean; ctrlKey: boolean }> = {}) {
  const event = {
    key,
    altKey: false,
    ctrlKey: false,
    metaKey: false,
    shiftKey: false,
    isComposing: false,
    defaultPrevented: false,
    propagationStopped: false,
    preventDefault() {
      event.defaultPrevented = true;
    },
    stopPropagation() {
      event.propagationStopped = true;
    },
    ...extra,
  };
  return event as unknown as KeyboardEvent & {
    defaultPrevented: boolean;
    propagationStopped: boolean;
  };
}

describe("RoomOverviewDialog and RoomSwitcher", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    resetRemoteContextForTest();
    resetDesktopShellUxForTest();
    resetKeyboardShortcutsForTest();
    capturedSearchProps = {};
    capturedOverviewDialogOpen = undefined;
    renderClosedDialogs = false;
    tooltipPropsList = [];
    capturedDropdownItems.length = 0;
    currentMenuLabel = undefined;
    mockCrudRooms.value = [...sampleRooms];
    mockCrudLoading.value = false;
    mockCrudLoadFailed.value = false;
    startCreateMock.mockReset();
    selectRoomMock.mockReset();
    vi.stubGlobal("navigator", {
      platform: "Win32",
      userAgent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64)",
    });
  });

  afterEach(() => {
    desktopBridgeMocks.bridge = undefined;
    resetRemoteContextForTest();
    resetDesktopShellUxForTest();
    resetKeyboardShortcutsForTest();
    vi.unstubAllGlobals();
    vi.clearAllMocks();
  });

  it("highlights active room on open, cycles filtered rows with ArrowDown/ArrowUp, and selects on Enter", async () => {
    const onSelect = vi.fn();
    const onUpdateOpen = vi.fn();

    const app = createSSRApp({
      render: () =>
        h(RoomOverviewDialog, {
          open: true,
          rooms: sampleRooms,
          activeRoomId: "room-2",
          hasActivity: () => false,
          onSelect,
          "onUpdate:open": onUpdateOpen,
        }),
    });
    app.use(createAppI18n("zh-CN"));

    const html = await renderToString(app);
    // Initial highlight starts at active room ("room-2")
    expect(html).toContain('aria-activedescendant="');
    expect(html).toContain("is-current is-highlighted");

    const onKeydown = capturedSearchProps.onKeydown as ((event: KeyboardEvent) => void) | undefined;
    expect(onKeydown).toBeTypeOf("function");

    // ArrowDown moves from room-2 (index 1) -> room-3 (index 2) -> wraps to room-1 (index 0)
    const down1 = makeKeyEvent("ArrowDown");
    onKeydown?.(down1);
    expect(down1.defaultPrevented).toBe(true);
    const down2 = makeKeyEvent("ArrowDown");
    onKeydown?.(down2);
    expect(down2.defaultPrevented).toBe(true);

    // ArrowUp wraps back to room-3 (index 2)
    const up1 = makeKeyEvent("ArrowUp");
    onKeydown?.(up1);
    expect(up1.defaultPrevented).toBe(true);

    // Alt+ArrowDown is ignored by search input handler so row reordering stays untouched
    const altDown = makeKeyEvent("ArrowDown", { altKey: true });
    onKeydown?.(altDown);
    expect(altDown.defaultPrevented).toBe(false);

    // Enter selects the currently highlighted room (room-3) and closes dialog
    const enter = makeKeyEvent("Enter");
    onKeydown?.(enter);
    expect(enter.defaultPrevented).toBe(true);
    expect(onUpdateOpen).toHaveBeenCalledWith(false);
    expect(onSelect).toHaveBeenCalledWith(sampleRooms[2]);
  });

  it("renders option semantics and highlighted styling on RoomOverviewItem while keeping Alt+Up/Down reorder", async () => {
    const app = createSSRApp({
      render: () =>
        h(RoomOverviewItem, {
          room: sampleRooms[1],
          active: false,
          hasActivity: false,
          draggable: true,
          highlighted: true,
          keyboardHighlighted: false,
          choiceId: "opt-room-2",
        }),
    });
    app.use(createAppI18n("zh-CN"));
    const itemHtml = await renderToString(app);
    expect(itemHtml).toContain('id="opt-room-2"');
    expect(itemHtml).toContain('role="option"');
    expect(itemHtml).toContain('aria-selected="true"');
    expect(itemHtml).toContain("is-highlighted");
    expect(itemHtml).not.toContain("is-keyboard-highlighted");
    expect(itemHtml).not.toContain('data-keyboard-highlighted="true"');
    expect(itemHtml).toContain('aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown"');

    const kbApp = createSSRApp({
      render: () =>
        h(RoomOverviewItem, {
          room: sampleRooms[1],
          active: true,
          hasActivity: false,
          draggable: true,
          highlighted: true,
          keyboardHighlighted: true,
          choiceId: "opt-room-2",
        }),
    });
    kbApp.use(createAppI18n("zh-CN"));
    const kbHtml = await renderToString(kbApp);
    expect(kbHtml).toContain("is-current is-highlighted is-keyboard-highlighted");
    expect(kbHtml).toContain('data-keyboard-highlighted="true"');
  });

  it("tracks keyboardNavActive on ArrowUp/ArrowDown in search or list and resets on pointermove or close", async () => {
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

    const DialogMount = {
      ...RoomOverviewDialog,
      ssrRender: undefined,
      render: () => null,
    } as unknown as typeof RoomOverviewDialog;

    const dialogOpen = ref(true);
    let exposed: InstanceType<typeof RoomOverviewDialog> | null = null;
    const container: MockNode = { tag: "root", parent: null, children: [] };
    const app = renderer.createApp({
      setup: () => () =>
        h(DialogMount, {
          open: dialogOpen.value,
          rooms: sampleRooms,
          activeRoomId: "room-2",
          hasActivity: () => false,
          ref: (instance: unknown) => {
            exposed = instance as InstanceType<typeof RoomOverviewDialog> | null;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(createAppI18n("zh-CN"));
    app.mount(container);
    await nextTick();

    // Opening dialog does not activate keyboard outline until arrow navigation occurs
    expect(exposed!.keyboardNavActive).toBe(false);
    expect(exposed!.highlightedIndex).toBe(1);

    // Alt+ArrowDown must not activate keyboardNavActive
    exposed!.handleSearchKeydown(makeKeyEvent("ArrowDown", { altKey: true }));
    expect(exposed!.keyboardNavActive).toBe(false);

    // ArrowDown activates keyboardNavActive and advances highlight
    exposed!.handleSearchKeydown(makeKeyEvent("ArrowDown"));
    expect(exposed!.keyboardNavActive).toBe(true);
    expect(exposed!.highlightedIndex).toBe(2);

    // Pointer movement inside list resets keyboardNavActive
    exposed!.handleListPointerMove();
    expect(exposed!.keyboardNavActive).toBe(false);

    // List ArrowUp re-activates keyboardNavActive
    const listUp = makeKeyEvent("ArrowUp");
    exposed!.handleListKeydown(listUp);
    expect(listUp.defaultPrevented).toBe(true);
    expect(exposed!.keyboardNavActive).toBe(true);
    expect(exposed!.highlightedIndex).toBe(1);

    // Closing dialog resets keyboardNavActive
    dialogOpen.value = false;
    await nextTick();
    expect(exposed!.keyboardNavActive).toBe(false);

    app.unmount();
  });

  it("renders restrained top-bar overview button with AppTooltip shortcut and toggles via switch-project", async () => {
    const router = createRouter({
      history: createMemoryHistory(),
      routes: [{ path: "/", name: "room", component: { render: () => h("div") } }],
    });
    await router.push("/");
    await router.isReady();

    let keydownHandlers: Array<(event: KeyboardEvent) => void> = [];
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
      localStorage: {
        getItem: () => null,
        setItem: vi.fn(),
        removeItem: vi.fn(),
      },
    });

    const ssrApp = createSSRApp({
      render: () => h(RoomSwitcher),
    });
    ssrApp.use(createPinia());
    ssrApp.use(router);
    ssrApp.use(createAppI18n("zh-CN"));
    const html = await renderToString(ssrApp);

    const overviewTooltip = tooltipPropsList.find((item) => item.text === "项目总览");
    expect(overviewTooltip).toEqual({
      text: "项目总览",
      shortcut: ["Ctrl", "K"],
    });
    expect(html).toContain("project-switcher-overview");
    expect(html).not.toContain("project-switcher-add");
    expect(html).toContain('aria-keyshortcuts="Control+K"');

    // Cancelled shortcut hides tooltip keycaps and aria-keyshortcuts
    tooltipPropsList = [];
    clearShortcutBinding("switch-project");
    const cancelledSsrApp = createSSRApp({
      render: () => h(RoomSwitcher),
    });
    cancelledSsrApp.use(createPinia());
    cancelledSsrApp.use(router);
    cancelledSsrApp.use(createAppI18n("zh-CN"));
    const cancelledHtml = await renderToString(cancelledSsrApp);
    const cancelledTooltip = tooltipPropsList.find((item) => item.text === "项目总览");
    expect(cancelledTooltip).toEqual({
      text: "项目总览",
      shortcut: [],
    });
    expect(cancelledHtml).not.toContain('aria-keyshortcuts="Control+K"');

    // Restore default and test shortcut toggle via switch-project engine
    resetKeyboardShortcutsForTest();
    let modalOpen = false;
    vi.stubGlobal("document", {
      querySelector: (selector: string) =>
        selector.includes('[role="dialog"][data-state="open"]') && modalOpen
          ? ({} as Element)
          : null,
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

    const SwitcherMount = {
      ...RoomSwitcher,
      render: () => null,
    } as unknown as typeof RoomSwitcher;
    const mountApp = renderer.createApp({
      render: () => h(SwitcherMount),
    });
    mountApp.provide(ssrContextKey, { modules: new Set() });
    mountApp.use(createPinia());
    mountApp.use(router);
    mountApp.use(createAppI18n("zh-CN"));
    mountApp.mount({ tag: "root", parent: null, children: [] });

    const shortcutEvent = {
      code: "KeyK",
      key: "k",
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

    // First Ctrl+K opens overview (via RoomOverviewDialog props/state)
    expect(capturedOverviewDialogOpen).toBe(false);
    keydownHandlers.forEach((fn) => fn(shortcutEvent));
    await nextTick();
    expect(shortcutEvent.preventDefault).toHaveBeenCalledTimes(1);

    // Second Ctrl+K closes even while modal is open (self-toggle)
    modalOpen = true;
    keydownHandlers.forEach((fn) => fn(shortcutEvent));
    await nextTick();
    expect(shortcutEvent.preventDefault).toHaveBeenCalledTimes(2);

    // When rooms is empty, Ctrl+K triggers startCreate
    modalOpen = false;
    mockCrudRooms.value = [];
    keydownHandlers.forEach((fn) => fn(shortcutEvent));
    await nextTick();
    expect(startCreateMock).toHaveBeenCalledOnce();

    mountApp.unmount();
  });

  it("shows Open in file manager/terminal only in local desktop shell with workspacePath, passes only roomId, and maps errors to toasts", async () => {
    const router = createRouter({
      history: createMemoryHistory(),
      routes: [{ path: "/", name: "room", component: { render: () => h("div") } }],
    });
    await router.push("/");
    await router.isReady();

    // 1. Browser (no desktop shell marker) -> hidden in both RoomSwitcher and RoomOverviewItem
    vi.stubGlobal("window", {
      matchMedia: () => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
    });
    const browserApp = createSSRApp({ render: () => h(RoomSwitcher) });
    browserApp.use(createPinia());
    browserApp.use(router);
    browserApp.use(createAppI18n("zh-CN"));
    const browserHtml = await renderToString(browserApp);
    expect(browserHtml).not.toContain("在文件管理器中打开");
    expect(browserHtml).not.toContain("在终端中打开");
    expect(browserHtml).not.toContain("在外部 IDE 打开");

    // 2. Local desktop shell -> visible for rooms with workspacePath, hidden for empty workspacePath
    const openExplorerMock = vi
      .fn()
      .mockResolvedValueOnce({ status: "ok" })
      .mockResolvedValueOnce({ status: "missing_path", code: "workspace_path_not_found" })
      .mockResolvedValueOnce({ status: "not_found", code: "room_not_found" });
    const openTerminalMock = vi
      .fn()
      .mockResolvedValueOnce({ status: "ok" })
      .mockResolvedValueOnce({ status: "unsupported", code: "terminal_unavailable" })
      .mockRejectedValueOnce(new Error("boom"));
    const openEditorMock = vi
      .fn()
      .mockResolvedValueOnce({ status: "ok" })
      .mockResolvedValueOnce({ status: "unsupported", code: "editor_unavailable" });

    desktopBridgeMocks.bridge = {
      open_workspace_in_explorer: openExplorerMock,
      open_workspace_in_terminal: openTerminalMock,
      open_workspace_in_editor: openEditorMock,
    };
    vi.stubGlobal("window", {
      matchMedia: () => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
      __confluaDesktopShell: { kind: "tauri", apiVersion: 1 },
    });
    resetDesktopShellUxForTest();

    const noPathRoom: Room = {
      id: "room-no-path",
      name: "NoPath",
      workspacePath: "",
      rawWorkspacePath: "",
      description: "",
    };
    mockCrudRooms.value = [sampleRooms[0], noPathRoom];

    const pinia = createPinia();
    setActivePinia(pinia);
    capturedDropdownItems.length = 0;

    const i18n = createAppI18n("zh-CN");
    const desktopApp = createSSRApp({ render: () => h(RoomSwitcher) });
    desktopApp.use(pinia);
    desktopApp.use(router);
    desktopApp.use(i18n);
    const desktopHtml = await renderToString(desktopApp);

    expect(desktopHtml).toContain("在文件管理器中打开");
    expect(desktopHtml).toContain("在终端中打开");
    expect(desktopHtml).toContain("在外部 IDE 打开");

    const alphaLabel = i18n.global.t("navigation.manageRoom", { name: "Alpha" });
    const noPathLabel = i18n.global.t("navigation.manageRoom", { name: "NoPath" });
    expect(
      capturedDropdownItems.some(
        (item) => item.menuLabel === noPathLabel && item.label === "在文件管理器中打开",
      ),
    ).toBe(false);
    expect(
      capturedDropdownItems.some(
        (item) => item.menuLabel === noPathLabel && item.label === "在外部 IDE 打开",
      ),
    ).toBe(false);

    const alphaExplorer = capturedDropdownItems.find(
      (item) => item.menuLabel === alphaLabel && item.label === "在文件管理器中打开",
    );
    const alphaTerminal = capturedDropdownItems.find(
      (item) => item.menuLabel === alphaLabel && item.label === "在终端中打开",
    );
    const alphaEditor = capturedDropdownItems.find(
      (item) => item.menuLabel === alphaLabel && item.label === "在外部 IDE 打开",
    );
    expect(alphaExplorer).toBeDefined();
    expect(alphaTerminal).toBeDefined();
    expect(alphaEditor).toBeDefined();

    // Invokes bridge with ONLY roomId (no path) and maps failure statuses to toasts
    const toasts = useToastsStore(pinia);
    const observedToasts: string[] = [];
    for (const trigger of [
      () => alphaExplorer!.onSelect?.(),
      () => alphaExplorer!.onSelect?.(),
      () => alphaExplorer!.onSelect?.(),
      () => alphaTerminal!.onSelect?.(),
      () => alphaTerminal!.onSelect?.(),
      () => alphaTerminal!.onSelect?.(),
      () => alphaEditor!.onSelect?.(),
      () => alphaEditor!.onSelect?.(),
    ]) {
      const before = toasts.items.length;
      const lastIdBefore = toasts.items.at(-1)?.id;
      trigger();
      await nextTick();
      await Promise.resolve();
      const latest = toasts.items.at(-1);
      if (latest && (toasts.items.length > before || latest.id !== lastIdBefore)) {
        observedToasts.push(latest.message.key);
      }
    }

    expect(openExplorerMock).toHaveBeenNthCalledWith(1, "room-1", null);
    expect(openTerminalMock).toHaveBeenNthCalledWith(1, "room-1", null);
    expect(openEditorMock).toHaveBeenNthCalledWith(1, {
      roomId: "room-1",
      channelId: null,
      rootId: null,
      relativePath: null,
      line: null,
      column: null,
    });
    expect(observedToasts).toEqual([
      "desktopShell.openPathMissing",
      "desktopShell.openPathMissing",
      "desktopShell.openTerminalUnavailable",
      "desktopShell.openFailed",
      "externalEditor.unavailable",
    ]);

    // 3. RoomOverviewDialog bubbles openExplorer / openTerminal / openEditor from RoomOverviewItem
    const onOpenExplorer = vi.fn();
    const onOpenTerminal = vi.fn();
    const onOpenEditor = vi.fn();
    capturedDropdownItems.length = 0;
    const overviewApp = createSSRApp({
      render: () =>
        h(RoomOverviewDialog, {
          open: true,
          rooms: [sampleRooms[0]],
          activeRoomId: "room-1",
          hasActivity: () => false,
          canOpenWorkspace: true,
          onOpenExplorer,
          onOpenTerminal,
          onOpenEditor,
        }),
    });
    overviewApp.use(pinia);
    overviewApp.use(createAppI18n("zh-CN"));
    await renderToString(overviewApp);

    capturedDropdownItems.find((item) => item.label === "在文件管理器中打开")?.onSelect?.();
    capturedDropdownItems.find((item) => item.label === "在终端中打开")?.onSelect?.();
    capturedDropdownItems.find((item) => item.label === "在外部 IDE 打开")?.onSelect?.();
    expect(onOpenExplorer).toHaveBeenCalledWith(sampleRooms[0]);
    expect(onOpenTerminal).toHaveBeenCalledWith(sampleRooms[0]);
    expect(onOpenEditor).toHaveBeenCalledWith(sampleRooms[0]);

    // 4. Controlling a remote peer hides workspace open entries even in desktop shell
    selectDesktopPeer(desktopPeer({ targetId: "peer-remote", status: "authorized" }));
    const remoteApp = createSSRApp({ render: () => h(RoomSwitcher) });
    remoteApp.use(pinia);
    remoteApp.use(router);
    remoteApp.use(i18n);
    const remoteHtml = await renderToString(remoteApp);
    expect(remoteHtml).not.toContain("在文件管理器中打开");
    expect(remoteHtml).not.toContain("在终端中打开");
    expect(remoteHtml).not.toContain("在外部 IDE 打开");
  });

  it("collapses desktop project tabs via ... menu, flags collapsed unread activity, and uncollapses on selection", async () => {
    const router = createRouter({
      history: createMemoryHistory(),
      routes: [
        { path: "/", name: "room", component: { render: () => h("div") } },
        { path: "/room/:roomId", name: "room-entry", component: { render: () => h("div") } },
      ],
    });
    await router.push("/room/room-1");
    await router.isReady();

    vi.stubGlobal("window", {
      matchMedia: () => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
    });

    const pinia = createPinia();
    setActivePinia(pinia);
    const uiOrder = useUiOrderStore(pinia);
    const collapseSpy = vi.spyOn(uiOrder, "collapseRoom").mockImplementation((roomId: string) => {
      if (!uiOrder.collapsedRooms.includes(roomId)) {
        uiOrder.collapsedRooms = [...uiOrder.collapsedRooms, roomId];
      }
    });
    const uncollapseSpy = vi
      .spyOn(uiOrder, "uncollapseRoom")
      .mockImplementation((roomId: string) => {
        uiOrder.collapsedRooms = uiOrder.collapsedRooms.filter((id) => id !== roomId);
      });

    const i18n = createAppI18n("zh-CN");
    const renderSwitcher = async () => {
      capturedDropdownItems.length = 0;
      const app = createSSRApp({ render: () => h(RoomSwitcher) });
      app.use(pinia);
      app.use(router);
      app.use(i18n);
      return renderToString(app);
    };

    const initialHtml = await renderSwitcher();
    expect(initialHtml).toContain('data-room-id="room-1"');
    expect(initialHtml).toContain('data-room-id="room-2"');
    expect(initialHtml).toContain('data-room-id="room-3"');

    // Collapse non-active tab room-2 -> hides it from top bar without changing active room
    const betaMenuLabel = i18n.global.t("navigation.manageRoom", { name: "Beta" });
    const betaCollapse = capturedDropdownItems.find(
      (item) => item.menuLabel === betaMenuLabel && item.label === "折叠",
    );
    expect(betaCollapse).toBeDefined();
    expect(betaCollapse!.disabled).toBe(false);
    betaCollapse!.onSelect?.();
    expect(collapseSpy).toHaveBeenCalledWith("room-2");
    expect(selectRoomMock).not.toHaveBeenCalled();

    // Mark collapsed room-2 as having unread activity -> overview trigger shows unread dot
    const activity = useNavigationActivity(pinia);
    activity.unread.set("room-2", new Set(["ch-1"]));

    const afterCollapseHtml = await renderSwitcher();
    expect(afterCollapseHtml).toContain('data-room-id="room-1"');
    expect(afterCollapseHtml).not.toContain('data-room-id="room-2"');
    expect(afterCollapseHtml).toContain('data-room-id="room-3"');
    expect(afterCollapseHtml).toContain("project-switcher-overview-dot");

    // Collapsing active tab room-1 switches to adjacent visible tab room-3
    const alphaMenuLabel = i18n.global.t("navigation.manageRoom", { name: "Alpha" });
    const alphaCollapse = capturedDropdownItems.find(
      (item) => item.menuLabel === alphaMenuLabel && item.label === "折叠",
    );
    expect(alphaCollapse!.disabled).toBe(false);
    alphaCollapse!.onSelect?.();
    expect(collapseSpy).toHaveBeenCalledWith("room-1");
    expect(selectRoomMock).toHaveBeenCalledWith(sampleRooms[2]);

    // When only room-3 remains visible, its Collapse action is disabled
    await router.push("/room/room-3");
    await router.isReady();
    const lastVisibleHtml = await renderSwitcher();
    expect(lastVisibleHtml).toContain('data-room-id="room-3"');
    expect(lastVisibleHtml).not.toContain('data-room-id="room-1"');
    const gammaMenuLabel = i18n.global.t("navigation.manageRoom", { name: "Gamma" });
    const gammaCollapse = capturedDropdownItems.find(
      (item) => item.menuLabel === gammaMenuLabel && item.label === "折叠",
    );
    expect(gammaCollapse!.disabled).toBe(true);

    // Navigating to previously collapsed room-2 automatically uncollapses it
    await router.push("/room/room-2");
    await router.isReady();
    await renderSwitcher();
    expect(uncollapseSpy).toHaveBeenCalledWith("room-2");
    expect(uiOrder.collapsedRooms).not.toContain("room-2");

    // RoomOverviewDialog hides collapsed room-1 by default (Option A) and surfaces it in the sort menu
    const onCollapse = vi.fn();
    const onUncollapse = vi.fn();
    capturedDropdownItems.length = 0;
    const overviewApp = createSSRApp({
      render: () =>
        h(RoomOverviewDialog, {
          open: true,
          rooms: sampleRooms,
          activeRoomId: "room-2",
          hasActivity: () => false,
          collapsedRoomIds: new Set(["room-1"]),
          canCollapseRoom: (roomId: string) => roomId !== "room-1",
          onCollapse,
          onUncollapse,
        }),
    });
    overviewApp.use(pinia);
    overviewApp.use(i18n);
    const overviewHtml = await renderToString(overviewApp);
    expect(overviewHtml).toContain("project-sort-trigger");
    expect(overviewHtml).toContain("显示折叠项目（1）");
    expect(overviewHtml).not.toContain('id="opt-room-1"');
    expect(overviewHtml).not.toContain(">Alpha<");
    expect(overviewHtml).toContain(">Beta<");
    expect(overviewHtml).toContain(">Gamma<");

    const overviewCollapse = capturedDropdownItems.find(
      (item) => item.menuLabel === betaMenuLabel && item.label === "折叠",
    );
    expect(overviewCollapse).toBeDefined();
    overviewCollapse!.onSelect?.();
    expect(onCollapse).toHaveBeenCalledWith(sampleRooms[1]);
    expect(onUncollapse).not.toHaveBeenCalled();
  });

  it("supports PC RoomOverviewDialog sorting, Option A collapsed toggle, search penetration, drag guards, and persistent highlight", async () => {
    const values = new Map<string, string>();
    const local: Storage = {
      get length() {
        return values.size;
      },
      key: (index) => [...values.keys()][index] ?? null,
      getItem: (key) => values.get(key) ?? null,
      setItem: (key, value) => void values.set(key, value),
      removeItem: (key) => void values.delete(key),
      clear: () => values.clear(),
    };
    vi.stubGlobal("window", { localStorage: local });

    const rooms: Room[] = [
      { ...sampleRooms[0], name: "Alpha", createdAt: "2026-01-01T00:00:00Z" },
      { ...sampleRooms[1], name: "Beta", createdAt: "2026-06-01T00:00:00Z" },
      { ...sampleRooms[2], name: "Gamma", createdAt: "2026-12-01T00:00:00Z" },
    ];

    // 1. SSR renders persisted sort order with unread-first and collapsed unread dot
    values.set(
      appCacheKey("mobile-projects-sort"),
      JSON.stringify({ mode: "name-desc", unreadFirst: true }),
    );
    const ssrApp = createSSRApp({
      render: () =>
        h(RoomOverviewDialog, {
          open: true,
          rooms,
          activeRoomId: "room-2",
          hasActivity: (id) => id === "room-1",
          collapsedRoomIds: new Set(["room-1"]),
          canCollapseRoom: (id) => id !== "room-1",
        }),
    });
    ssrApp.use(createAppI18n("zh-CN"));
    const ssrHtml = await renderToString(ssrApp);
    expect(ssrHtml).toContain("project-sort-trigger is-active");
    expect(ssrHtml).toContain("project-sort-collapsed-dot");
    expect(ssrHtml).toContain("project-sort-collapsed-option-dot");
    expect(ssrHtml).toContain("显示折叠项目（1）");
    expect(ssrHtml).toContain('aria-label="项目排序：Z-A，未读优先 · 折叠项目有新消息"');
    const renderedNames = [
      ...ssrHtml.matchAll(/class="project-overview-item-name"[^>]*>([^<]+)</g),
    ].map((match) => match[1] ?? "");
    expect(renderedNames).toEqual(["Gamma", "Beta"]);

    // 2. Interactive mount checks default-hide, showCollapsed toggle, search penetration, drag guards, and highlight tracking
    values.clear();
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

    const DialogMount = {
      ...RoomOverviewDialog,
      ssrRender: undefined,
      render: () => null,
    } as unknown as typeof RoomOverviewDialog;

    const dialogOpen = ref(true);
    const roomsRef = ref<Room[]>([...rooms]);
    const collapsed = ref(new Set(["room-1"]));
    const onUpdateOpen = vi.fn((next: boolean) => {
      dialogOpen.value = next;
    });
    const onUpdateRooms = vi.fn((next: Room[]) => {
      roomsRef.value = next;
    });
    const onMove = vi.fn();
    const onCollapse = vi.fn();
    const onUncollapse = vi.fn();
    const onMarkRead = vi.fn();
    let exposed: InstanceType<typeof RoomOverviewDialog> | null = null;
    const app = renderer.createApp({
      setup: () => () =>
        h(DialogMount, {
          open: dialogOpen.value,
          rooms: roomsRef.value,
          activeRoomId: "room-2",
          hasActivity: (id: string) => id === "room-1",
          collapsedRoomIds: collapsed.value,
          canCollapseRoom: (id: string) => !collapsed.value.has(id),
          "onUpdate:open": onUpdateOpen,
          "onUpdate:rooms": onUpdateRooms,
          onMove,
          onCollapse,
          onUncollapse,
          onMarkRead,
          ref: (instance: unknown) => {
            exposed = instance as InstanceType<typeof RoomOverviewDialog> | null;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(createAppI18n("zh-CN"));
    app.mount({ tag: "root", parent: null, children: [] });
    await nextTick();

    const displayedIds = () => exposed!.displayedRooms.map((room) => room.id);

    // Hidden collapsed room-1 still allows dragging visible rooms while anchoring room-1's slot
    expect(exposed!.showCollapsed).toBe(false);
    expect(displayedIds()).toEqual(["room-2", "room-3"]);
    expect(exposed!.hasHiddenCollapsedActivity).toBe(true);
    expect(exposed!.canDragReorder).toBe(true);
    expect(exposed!.highlightedIndex).toBe(0);

    // Drag reorder swaps visible [room-2, room-3] -> [room-3, room-2], keeping collapsed room-1 at slot 0
    exposed!.draggableRooms = [rooms[2], rooms[1]];
    await nextTick();
    expect(onUpdateRooms).toHaveBeenLastCalledWith([rooms[0], rooms[2], rooms[1]]);
    expect(displayedIds()).toEqual(["room-3", "room-2"]);
    // Highlight follows room-2 to index 1
    expect(exposed!.highlightedIndex).toBe(1);

    // Reset order with collapsed room-2 sitting BETWEEN visible room-1 and room-3
    roomsRef.value = [...rooms];
    collapsed.value = new Set(["room-2"]);
    await nextTick();
    expect(displayedIds()).toEqual(["room-1", "room-3"]);
    expect(exposed!.highlightedIndex).toBe(0);

    // Out-of-bounds Alt+Up on first visible item does nothing
    exposed!.handleMoveRoom("room-1", -1);
    expect(onUpdateRooms).toHaveBeenCalledTimes(1);
    expect(onMove).not.toHaveBeenCalled();

    // Alt+Down on visible room-1 swaps directly with visible room-3 (skipping collapsed room-2 at slot 1)
    exposed!.handleMoveRoom("room-1", 1);
    await nextTick();
    expect(onUpdateRooms).toHaveBeenLastCalledWith([rooms[2], rooms[1], rooms[0]]);
    expect(onMove).not.toHaveBeenCalled();
    expect(displayedIds()).toEqual(["room-3", "room-1"]);
    // Highlight follows moved room-1 to index 1
    expect(exposed!.highlightedIndex).toBe(1);

    // Restore original fixture state for remaining assertions
    roomsRef.value = [...rooms];
    collapsed.value = new Set(["room-1"]);
    await nextTick();

    // Show collapsed reveals all rooms and enables drag reorder / direct move emit in default order
    exposed!.handleToggleShowCollapsed(true);
    await nextTick();
    expect(displayedIds()).toEqual(["room-1", "room-2", "room-3"]);
    expect(exposed!.hasHiddenCollapsedActivity).toBe(false);
    expect(exposed!.canDragReorder).toBe(true);
    expect(exposed!.sortAnnouncement).toBe("已显示折叠项目，共 3 个项目");
    expect(local.getItem(appCacheKey("mobile-projects-sort"))).toBeNull();
    // Highlight follows active room-2 to index 1
    expect(exposed!.highlightedIndex).toBe(1);

    // When all rooms are visible, Alt+Down delegates directly to emit('move')
    exposed!.handleMoveRoom("room-2", 1);
    expect(onMove).toHaveBeenCalledWith("room-2", 1);

    // Sort Z-A disables drag reorder and keeps highlight anchored on room-2
    exposed!.handleSelectSortMode("name-desc");
    await nextTick();
    expect(displayedIds()).toEqual(["room-3", "room-2", "room-1"]);
    expect(exposed!.canDragReorder).toBe(false);
    expect(exposed!.highlightedIndex).toBe(1);
    expect(exposed!.sortAnnouncement).toBe("已按名称倒序（Z → A）排列，共 3 个项目");

    // Disabled move is a no-op under custom sort
    const moveCallsBefore = onMove.mock.calls.length;
    exposed!.handleMoveRoom("room-3", 1);
    expect(onMove).toHaveBeenCalledTimes(moveCallsBefore);

    // Unread-first moves room-1 to top and keeps highlight anchored on room-2 (index 2)
    exposed!.handleToggleUnreadFirst(true);
    await nextTick();
    expect(displayedIds()).toEqual(["room-1", "room-3", "room-2"]);
    expect(exposed!.highlightedIndex).toBe(2);

    // Row actions keep dialog open
    exposed!.triggerUncollapse(rooms[0]);
    exposed!.triggerCollapse(rooms[2]);
    exposed!.triggerMarkRead(rooms[0]);
    expect(onUncollapse).toHaveBeenCalledWith(rooms[0]);
    expect(onCollapse).toHaveBeenCalledWith(rooms[2]);
    expect(onMarkRead).toHaveBeenCalledWith(rooms[0]);
    expect(onUpdateOpen).not.toHaveBeenCalledWith(false);

    // Closing and reopening resets showCollapsed while retaining persisted sort preference
    dialogOpen.value = false;
    await nextTick();
    dialogOpen.value = true;
    await nextTick();
    expect(exposed!.showCollapsed).toBe(false);
    expect(displayedIds()).toEqual(["room-3", "room-2"]);

    // Search penetrates collapsed rooms even while showCollapsed is false
    exposed!.searchQuery = "alpha";
    await nextTick();
    expect(displayedIds()).toEqual(["room-1"]);
    expect(exposed!.canDragReorder).toBe(false);

    app.unmount();
  });

  it("shows mark-as-read actions in RoomSwitcher, RoomOverviewItem, and RoomOverviewDialog only when unread exists", async () => {
    const router = createRouter({
      history: createMemoryHistory(),
      routes: [
        { path: "/room/:roomId", name: "room-entry", component: { render: () => h("div") } },
      ],
    });
    await router.push("/room/room-1");
    await router.isReady();

    vi.stubGlobal("window", {
      matchMedia: () => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
    });

    const pinia = createPinia();
    setActivePinia(pinia);
    const activity = useNavigationActivity(pinia);
    const markRoomSpy = vi.spyOn(activity, "markRoomRead").mockImplementation(() => {});
    const markAllSpy = vi.spyOn(activity, "markAllRead").mockImplementation(() => {});

    const i18n = createAppI18n("zh-CN");
    const alphaLabel = i18n.global.t("navigation.manageRoom", { name: "Alpha" });
    const betaLabel = i18n.global.t("navigation.manageRoom", { name: "Beta" });
    const gammaLabel = i18n.global.t("navigation.manageRoom", { name: "Gamma" });

    // 1. No unread -> no "标记已读" in tab menus and no "全部标为已读" in overview dialog
    capturedDropdownItems.length = 0;
    const cleanSwitcher = createSSRApp({ render: () => h(RoomSwitcher) });
    cleanSwitcher.use(pinia);
    cleanSwitcher.use(router);
    cleanSwitcher.use(i18n);
    await renderToString(cleanSwitcher);
    expect(capturedDropdownItems.some((item) => item.label === "标记已读")).toBe(false);

    const cleanOverview = createSSRApp({
      render: () =>
        h(RoomOverviewDialog, {
          open: true,
          rooms: sampleRooms,
          activeRoomId: "room-1",
          hasActivity: () => false,
          hasUnread: () => false,
          hasAnyUnread: false,
        }),
    });
    cleanOverview.use(pinia);
    cleanOverview.use(i18n);
    const cleanOverviewHtml = await renderToString(cleanOverview);
    expect(cleanOverviewHtml).not.toContain("全部标为已读");

    // 2. Unread on both active room-1 and inactive room-2 -> tab menu shows "标记已读" for both, hidden for room-3
    activity.apply([
      { roomId: "room-1", channelId: "c-other", latestSeq: 5, seenSeq: 1 },
      { roomId: "room-2", channelId: "c-default", latestSeq: 4, seenSeq: 0 },
      { roomId: "room-3", channelId: "c-default", latestSeq: 3, seenSeq: 3 },
    ]);
    capturedDropdownItems.length = 0;
    const unreadSwitcher = createSSRApp({ render: () => h(RoomSwitcher) });
    unreadSwitcher.use(pinia);
    unreadSwitcher.use(router);
    unreadSwitcher.use(i18n);
    await renderToString(unreadSwitcher);

    const alphaMarkRead = capturedDropdownItems.find(
      (item) => item.menuLabel === alphaLabel && item.label === "标记已读",
    );
    const betaMarkRead = capturedDropdownItems.find(
      (item) => item.menuLabel === betaLabel && item.label === "标记已读",
    );
    const gammaMarkRead = capturedDropdownItems.find(
      (item) => item.menuLabel === gammaLabel && item.label === "标记已读",
    );
    expect(alphaMarkRead).toBeDefined();
    expect(betaMarkRead).toBeDefined();
    expect(gammaMarkRead).toBeUndefined();

    alphaMarkRead!.onSelect?.();
    betaMarkRead!.onSelect?.();
    expect(markRoomSpy).toHaveBeenNthCalledWith(1, "room-1");
    expect(markRoomSpy).toHaveBeenNthCalledWith(2, "room-2");

    // 3. RoomOverviewDialog renders "标记已读" on unread room menus and "全部标为已读" in footer
    const onMarkRead = vi.fn();
    const onMarkAllRead = vi.fn();
    capturedDropdownItems.length = 0;
    const unreadOverview = createSSRApp({
      render: () =>
        h(RoomOverviewDialog, {
          open: true,
          rooms: sampleRooms,
          activeRoomId: "room-1",
          hasActivity: (id) => id === "room-2",
          hasUnread: (id) => activity.unread.has(id),
          hasAnyUnread: activity.unread.size > 0,
          onMarkRead,
          onMarkAllRead,
        }),
    });
    unreadOverview.use(pinia);
    unreadOverview.use(i18n);
    const unreadOverviewHtml = await renderToString(unreadOverview);
    expect(unreadOverviewHtml).toContain("全部标为已读");
    expect(unreadOverviewHtml).toContain("project-overview-mark-all-btn");

    const overviewBetaMarkRead = capturedDropdownItems.find(
      (item) => item.menuLabel === betaLabel && item.label === "标记已读",
    );
    expect(overviewBetaMarkRead).toBeDefined();
    overviewBetaMarkRead!.onSelect?.();
    expect(onMarkRead).toHaveBeenCalledWith(sampleRooms[1]);
    expect(markAllSpy).not.toHaveBeenCalled();
  });

  it("wires mobile RoomSwitcher collapsing, unread collapsed indicator, last-visible guard, and uncollapse on selection", async () => {
    const router = createRouter({
      history: createMemoryHistory(),
      routes: [
        { path: "/", name: "room", component: { render: () => h("div") } },
        { path: "/room/:roomId", name: "room-entry", component: { render: () => h("div") } },
      ],
    });
    await router.push("/room/room-1");
    await router.isReady();

    vi.stubGlobal("window", {
      matchMedia: () => ({
        matches: true,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
      localStorage: {
        getItem: () => null,
        setItem: vi.fn(),
        removeItem: vi.fn(),
      },
    });

    const pinia = createPinia();
    setActivePinia(pinia);
    const uiOrder = useUiOrderStore(pinia);
    const collapseSpy = vi.spyOn(uiOrder, "collapseRoom").mockImplementation((roomId: string) => {
      if (!uiOrder.collapsedRooms.includes(roomId)) {
        uiOrder.collapsedRooms = [...uiOrder.collapsedRooms, roomId];
      }
    });
    const uncollapseSpy = vi
      .spyOn(uiOrder, "uncollapseRoom")
      .mockImplementation((roomId: string) => {
        uiOrder.collapsedRooms = uiOrder.collapsedRooms.filter((id) => id !== roomId);
      });

    const i18n = createAppI18n("zh-CN");
    renderClosedDialogs = true;
    const renderMobileSwitcher = async () => {
      capturedDropdownItems.length = 0;
      const app = createSSRApp({ render: () => h(RoomSwitcher) });
      app.use(pinia);
      app.use(router);
      app.use(i18n);
      return renderToString(app);
    };

    const initialHtml = await renderMobileSwitcher();
    expect(initialHtml).toContain("mobile-room-trigger");
    expect(initialHtml).toContain(">Alpha<");
    expect(initialHtml).toContain(">Beta<");
    expect(initialHtml).toContain(">Gamma<");

    // Collapse non-active room-2 via mobile "..." menu
    const betaMenuLabel = i18n.global.t("navigation.manageRoom", { name: "Beta" });
    const betaCollapse = capturedDropdownItems.find(
      (item) => item.menuLabel === betaMenuLabel && item.label === "折叠",
    );
    expect(betaCollapse).toBeDefined();
    expect(betaCollapse!.disabled).toBe(false);
    betaCollapse!.onSelect?.();
    expect(collapseSpy).toHaveBeenCalledWith("room-2");
    expect(selectRoomMock).not.toHaveBeenCalled();

    // Collapsed room-2 with unread activity surfaces unread dot on sort trigger & count in menu
    const activity = useNavigationActivity(pinia);
    activity.apply([{ roomId: "room-2", channelId: "ch-1", latestSeq: 4, seenSeq: 0 }]);
    const afterCollapseHtml = await renderMobileSwitcher();
    expect(afterCollapseHtml).toContain(">Alpha<");
    expect(afterCollapseHtml).not.toContain(">Beta<");
    expect(afterCollapseHtml).toContain(">Gamma<");
    expect(afterCollapseHtml).toContain("mobile-project-sort-collapsed-dot");
    expect(afterCollapseHtml).toContain("mobile-project-sort-collapsed-option-dot");
    expect(afterCollapseHtml).toContain('aria-label="项目排序：默认 · 折叠项目有新消息"');
    expect(afterCollapseHtml).toContain("显示折叠项目（1）");

    // Collapse active room-1 -> switches to adjacent visible room-3
    const alphaMenuLabel = i18n.global.t("navigation.manageRoom", { name: "Alpha" });
    const alphaCollapse = capturedDropdownItems.find(
      (item) => item.menuLabel === alphaMenuLabel && item.label === "折叠",
    );
    expect(alphaCollapse).toBeDefined();
    expect(alphaCollapse!.disabled).toBe(false);
    alphaCollapse!.onSelect?.();
    expect(collapseSpy).toHaveBeenCalledWith("room-1");
    expect(selectRoomMock).toHaveBeenCalledWith(sampleRooms[2]);

    // When only room-3 remains visible, its collapse action is disabled while sort trigger stays visible
    await router.push("/room/room-3");
    await router.isReady();
    const lastVisibleHtml = await renderMobileSwitcher();
    expect(lastVisibleHtml).toContain(">Gamma<");
    expect(lastVisibleHtml).toContain("mobile-project-sort-trigger");
    expect(lastVisibleHtml).toContain("显示折叠项目（2）");
    const gammaMenuLabel = i18n.global.t("navigation.manageRoom", { name: "Gamma" });
    const gammaCollapse = capturedDropdownItems.find(
      (item) => item.menuLabel === gammaMenuLabel && item.label === "折叠",
    );
    expect(gammaCollapse?.disabled).toBe(true);

    // Navigating to collapsed room-2 automatically uncollapses it
    await router.push("/room/room-2");
    await router.isReady();
    await renderMobileSwitcher();
    expect(uncollapseSpy).toHaveBeenCalledWith("room-2");
    expect(uiOrder.collapsedRooms).not.toContain("room-2");
  });

  it("opens context menu on non-current RoomOverviewItem without selecting it and skips mobile viewports", async () => {
    let mobileMatches = false;
    vi.stubGlobal("window", {
      matchMedia: (query: string) => ({
        matches: query.includes("720px") ? mobileMatches : false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
      __confluaDesktopShell: { kind: "tauri", apiVersion: 1 },
    });
    resetContextMenuForTest();
    resetDesktopShellUxForTest();

    let setupState: Record<string, unknown> | undefined;
    const ItemForMount = {
      ...RoomOverviewItem,
      ssrRender: undefined,
      render: () => h("li"),
    } as unknown as Component;
    const root = { type: "root", props: {}, children: [] as unknown[], parent: null };
    const { createApp } = createRenderer<typeof root, typeof root>({
      patchProp: () => undefined,
      insert: (child, parent) => {
        child.parent = parent as never;
        parent.children.push(child);
      },
      remove: () => undefined,
      createElement: (type) => ({ type, props: {}, children: [], parent: null }),
      createText: (type) => ({ type, props: {}, children: [], parent: null }),
      createComment: (type) => ({ type, props: {}, children: [], parent: null }),
      setText: () => undefined,
      setElementText: () => undefined,
      parentNode: (node) => node.parent,
      nextSibling: () => null,
    });

    const onSelect = vi.fn();
    const onOpenEditor = vi.fn();
    const pinia = createPinia();
    setActivePinia(pinia);
    const itemProps = {
      room: sampleRooms[1]!,
      active: false,
      hasActivity: false,
      canOpenWorkspace: true,
      onSelect,
      onOpenEditor,
      onVnodeMounted: (vnode: { component?: { setupState?: Record<string, unknown> } }) => {
        setupState = vnode.component?.setupState;
      },
    };
    const app = createApp(ItemForMount, itemProps);
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(createAppI18n("zh-CN"));
    app.mount(root);

    const classes = new Set<string>();
    const rowEl = {
      classList: {
        add: (name: string) => classes.add(name),
        remove: (name: string) => classes.delete(name),
      },
      focus: vi.fn(),
      getBoundingClientRect: () => ({
        left: 10,
        top: 20,
        right: 200,
        bottom: 60,
        width: 190,
        height: 40,
      }),
    } as unknown as HTMLElement;

    const handleRowContextMenu = setupState?.handleRowContextMenu as (event: MouseEvent) => void;
    expect(handleRowContextMenu).toBeTypeOf("function");

    // Desktop right-click opens menu, marks row highlight, and never emits select
    const preventDefault = vi.fn();
    handleRowContextMenu({
      clientX: 100,
      clientY: 40,
      currentTarget: rowEl,
      preventDefault,
      stopPropagation: vi.fn(),
    } as unknown as MouseEvent);
    expect(isContextMenuOpen()).toBe(true);
    expect(preventDefault).toHaveBeenCalledOnce();
    expect(classes.has(CONTEXT_MENU_TARGET_CLASS)).toBe(true);
    expect(onSelect).not.toHaveBeenCalled();

    const openEditorItem = useContextMenu().state.items.find((item) => item.id === "openEditor");
    expect(openEditorItem).toBeDefined();
    if (
      openEditorItem &&
      openEditorItem.kind !== "separator" &&
      openEditorItem.kind !== "submenu"
    ) {
      useContextMenu().close({ reason: "select" });
      await openEditorItem.onSelect();
    }
    expect(onOpenEditor).toHaveBeenCalledOnce();
    expect(onSelect).not.toHaveBeenCalled();
    expect(classes.has(CONTEXT_MENU_TARGET_CLASS)).toBe(false);

    // Mobile narrow viewport ignores right-click completely
    mobileMatches = true;
    const mobilePrevent = vi.fn();
    handleRowContextMenu({
      clientX: 100,
      clientY: 40,
      currentTarget: rowEl,
      preventDefault: mobilePrevent,
      stopPropagation: vi.fn(),
    } as unknown as MouseEvent);
    expect(isContextMenuOpen()).toBe(false);
    expect(mobilePrevent).not.toHaveBeenCalled();

    app.unmount();
    resetContextMenuForTest();
  });

  it("pins direct room first with localized name without chat icon, hides edit/collapse/delete/drag, and suppresses empty menus", async () => {
    const directRoom: Room = {
      id: "direct-1",
      name: "Chats",
      roomKind: "direct",
      workspacePath: "/home/alice/.conflua/chats",
      rawWorkspacePath: "/home/alice/.conflua/chats",
      description: "",
    };
    const roomsWithDirect: Room[] = [sampleRooms[0], sampleRooms[1], directRoom];
    mockCrudRooms.value = roomsWithDirect;

    const router = createRouter({
      history: createMemoryHistory(),
      routes: [
        { path: "/", name: "room", component: { render: () => h("div") } },
        { path: "/room/:roomId", name: "room-entry", component: { render: () => h("div") } },
      ],
    });
    await router.push("/room/room-1");
    await router.isReady();

    vi.stubGlobal("window", {
      matchMedia: () => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
    });

    const pinia = createPinia();
    setActivePinia(pinia);
    const uiOrder = useUiOrderStore(pinia);
    uiOrder.collapsedRooms = ["direct-1"];
    const i18nZh = createAppI18n("zh-CN");

    capturedDropdownItems.length = 0;
    const switcherApp = createSSRApp({ render: () => h(RoomSwitcher) });
    switcherApp.use(pinia);
    switcherApp.use(router);
    switcherApp.use(i18nZh);
    const switcherHtml = await renderToString(switcherApp);

    // Direct room is pinned first, localized as "对话", carries direct class, and has NO chat icon
    const directPos = switcherHtml.indexOf('data-room-id="direct-1"');
    const alphaPos = switcherHtml.indexOf('data-room-id="room-1"');
    expect(directPos).toBeGreaterThan(-1);
    expect(alphaPos).toBeGreaterThan(directPos);
    expect(switcherHtml).toContain("is-direct");
    expect(switcherHtml).not.toContain("project-tab-direct-icon");
    expect(switcherHtml).toContain(">对话<");

    // In browser mode with no unread, direct room has zero actions so its "..." trigger is hidden
    const directMenuLabel = i18nZh.global.t("navigation.manageRoom", { name: "对话" });
    expect(switcherHtml).not.toContain(`aria-label="${directMenuLabel}"`);
    const directMenuItems = capturedDropdownItems.filter(
      (item) => item.menuLabel === directMenuLabel,
    );
    expect(directMenuItems).toEqual([]);

    const alphaMenuLabel = i18nZh.global.t("navigation.manageRoom", { name: "Alpha" });
    const alphaMenuItems = capturedDropdownItems.filter(
      (item) => item.menuLabel === alphaMenuLabel,
    );
    expect(alphaMenuItems.map((item) => item.label)).toEqual(["编辑", "折叠", "删除"]);

    // When direct room has unread activity, "..." menu shows only "标记已读" (no "编辑")
    const activity = useNavigationActivity(pinia);
    activity.unread.set("direct-1", new Set(["ch-direct"]));
    capturedDropdownItems.length = 0;
    const unreadSwitcherApp = createSSRApp({ render: () => h(RoomSwitcher) });
    unreadSwitcherApp.use(pinia);
    unreadSwitcherApp.use(router);
    unreadSwitcherApp.use(i18nZh);
    const unreadSwitcherHtml = await renderToString(unreadSwitcherApp);
    expect(unreadSwitcherHtml).toContain(`aria-label="${directMenuLabel}"`);
    expect(
      capturedDropdownItems
        .filter((item) => item.menuLabel === directMenuLabel)
        .map((item) => item.label),
    ).toEqual(["标记已读"]);
    activity.unread.clear();

    // Overview item hides icon, grip, edit, collapse, delete, collapsed badge, and empty "..." trigger
    capturedDropdownItems.length = 0;
    const enI18n = createAppI18n("en");
    const itemApp = createSSRApp({
      render: () =>
        h(RoomOverviewItem, {
          room: directRoom,
          active: false,
          hasActivity: false,
          canOpenWorkspace: false,
          draggable: true,
          collapsed: true,
          showCollapseAction: true,
        }),
    });
    itemApp.use(enI18n);
    const itemHtml = await renderToString(itemApp);
    expect(itemHtml).not.toContain("project-overview-direct-icon");
    expect(itemHtml).toContain(">Chats<");
    expect(itemHtml).not.toContain("project-overview-grip");
    expect(itemHtml).not.toContain("project-overview-collapsed-badge");
    expect(itemHtml).not.toContain("project-overview-row-actions");
    expect(itemHtml).not.toContain("project-overview-row-btn");
    expect(capturedDropdownItems).toEqual([]);

    // Overview item shows "..." menu without "Edit" when workspace actions are available
    capturedDropdownItems.length = 0;
    const itemOpenApp = createSSRApp({
      render: () =>
        h(RoomOverviewItem, {
          room: directRoom,
          active: false,
          hasActivity: false,
          canOpenWorkspace: true,
          draggable: true,
          collapsed: true,
          showCollapseAction: true,
        }),
    });
    itemOpenApp.use(enI18n);
    const itemOpenHtml = await renderToString(itemOpenApp);
    expect(itemOpenHtml).toContain("project-overview-row-actions");
    expect(capturedDropdownItems.map((item) => item.label)).not.toContain("Edit");
    expect(capturedDropdownItems.length).toBeGreaterThan(0);

    // Right-click on direct room with zero remaining items does not open an empty context menu
    resetContextMenuForTest();
    let directItemState: Record<string, unknown> | undefined;
    const DirectItemMount = {
      ...RoomOverviewItem,
      ssrRender: undefined,
      render: () => h("li"),
    } as unknown as Component;
    const root = { type: "root", props: {}, children: [] as unknown[], parent: null };
    const { createApp } = createRenderer<typeof root, typeof root>({
      patchProp: () => undefined,
      insert: (child, parent) => {
        child.parent = parent as never;
        parent.children.push(child);
      },
      remove: () => undefined,
      createElement: (type) => ({ type, props: {}, children: [], parent: null }),
      createText: (type) => ({ type, props: {}, children: [], parent: null }),
      createComment: (type) => ({ type, props: {}, children: [], parent: null }),
      setText: () => undefined,
      setElementText: () => undefined,
      parentNode: (node) => node.parent,
      nextSibling: () => null,
    });
    const directItemProps = {
      room: directRoom,
      active: false,
      hasActivity: false,
      canOpenWorkspace: false,
      onVnodeMounted: (vnode: { component?: { setupState?: Record<string, unknown> } }) => {
        directItemState = vnode.component?.setupState;
      },
    };
    const ctxApp = createApp(DirectItemMount, directItemProps);
    ctxApp.provide(ssrContextKey, { modules: new Set() });
    ctxApp.use(pinia);
    ctxApp.use(i18nZh);
    ctxApp.mount(root);
    const ctxPrevent = vi.fn();
    (directItemState?.handleRowContextMenu as (event: MouseEvent) => void)({
      clientX: 40,
      clientY: 40,
      preventDefault: ctxPrevent,
      stopPropagation: vi.fn(),
    } as unknown as MouseEvent);
    expect(isContextMenuOpen()).toBe(false);
    expect(ctxPrevent).not.toHaveBeenCalled();
    ctxApp.unmount();

    // Overview dialog keeps direct room pinned first even under Z-A + unread-first sort
    const storageValues = new Map<string, string>([
      [
        appCacheKey("mobile-projects-sort"),
        JSON.stringify({ mode: "name-desc", unreadFirst: true }),
      ],
    ]);
    vi.stubGlobal("window", {
      matchMedia: () => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
      localStorage: {
        getItem: (key: string) => storageValues.get(key) ?? null,
        setItem: (key: string, value: string) => void storageValues.set(key, value),
        removeItem: (key: string) => void storageValues.delete(key),
      },
    });
    const overviewApp = createSSRApp({
      render: () =>
        h(RoomOverviewDialog, {
          open: true,
          rooms: roomsWithDirect,
          activeRoomId: "room-1",
          hasActivity: (roomId) => roomId === "room-2",
          collapsedRoomIds: new Set(["direct-1"]),
        }),
    });
    overviewApp.use(pinia);
    overviewApp.use(i18nZh);
    const overviewHtml = await renderToString(overviewApp);
    const ovDirectPos = overviewHtml.indexOf(">对话<");
    const ovBetaPos = overviewHtml.indexOf(">Beta<");
    const ovAlphaPos = overviewHtml.indexOf(">Alpha<");
    expect(ovDirectPos).toBeGreaterThan(-1);
    expect(ovBetaPos).toBeGreaterThan(ovDirectPos);
    expect(ovAlphaPos).toBeGreaterThan(ovBetaPos);
  });
});
