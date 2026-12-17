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

import type { Room } from "@/services/roomApi";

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
let tooltipPropsList: Array<Record<string, unknown>> = [];
const mockCrudRooms = ref<Room[]>([...sampleRooms]);
const mockCrudLoading = ref(false);
const mockCrudLoadFailed = ref(false);
const startCreateMock = vi.fn();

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
      return props.open ? h("div", { "data-dialog-open": "true" }, slots.default?.()) : null;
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
    DropdownMenuContent: passthrough,
    DropdownMenuItem: passthrough,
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
    selectRoom: vi.fn(),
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
import { clearShortcutBinding, resetKeyboardShortcutsForTest } from "@/services/keyboardShortcuts";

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
    resetKeyboardShortcutsForTest();
    capturedSearchProps = {};
    capturedOverviewDialogOpen = undefined;
    tooltipPropsList = [];
    mockCrudRooms.value = [...sampleRooms];
    mockCrudLoading.value = false;
    mockCrudLoadFailed.value = false;
    startCreateMock.mockReset();
    vi.stubGlobal("navigator", {
      platform: "Win32",
      userAgent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64)",
    });
  });

  afterEach(() => {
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
          choiceId: "opt-room-2",
        }),
    });
    app.use(createAppI18n("zh-CN"));
    const itemHtml = await renderToString(app);
    expect(itemHtml).toContain('id="opt-room-2"');
    expect(itemHtml).toContain('role="option"');
    expect(itemHtml).toContain('aria-selected="true"');
    expect(itemHtml).toContain("is-highlighted");
    expect(itemHtml).toContain('aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown"');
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
});
