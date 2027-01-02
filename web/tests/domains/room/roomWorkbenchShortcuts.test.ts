import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  createRenderer,
  createSSRApp,
  effectScope,
  h,
  nextTick,
  ref,
  ssrContextKey,
  type SetupContext,
} from "vue";
import { renderToString } from "vue/server-renderer";

import { useRoomPanel } from "@/domains/room/useRoomPanel";
import { useRoomWorkbenchShortcuts } from "@/domains/room/useRoomWorkbenchShortcuts";
import { createAppI18n } from "@/i18n";
import {
  markContextMenuDismissEvent,
  openContextMenu,
  resetContextMenuForTest,
} from "@/services/contextMenu";
import {
  clearShortcutBinding,
  resetKeyboardShortcutsForTest,
  setShortcutBinding,
} from "@/services/keyboardShortcuts";
import { usePanelPreferencesStore } from "@/stores/panelPreferences";

const capturedSearchInputHandlers: Array<(event: KeyboardEvent) => void> = [];
const capturedDetailsDrawerHandlers = vi.hoisted(() => ({
  onInteractOutside: null as ((event: Event) => void) | null,
  onEscapeKeyDown: null as ((event: Event) => void) | null,
}));

vi.mock("@/components/AppTooltip.vue", () => ({
  default: {
    name: "AppTooltip",
    props: {
      text: { type: String, default: undefined },
      shortcut: { type: [String, Array], default: undefined },
    },
    setup(
      props: { text?: string; shortcut?: string | readonly string[] },
      { slots }: SetupContext,
    ) {
      return () => {
        const keys = Array.isArray(props.shortcut)
          ? props.shortcut
          : props.shortcut
            ? [props.shortcut]
            : [];
        return h(
          "span",
          {
            "data-tooltip-text": props.text ?? "",
            "data-tooltip-shortcut": keys.join("+"),
          },
          slots.default?.(),
        );
      };
    },
  },
}));

vi.mock("@/components/AppInput.vue", () => ({
  default: {
    name: "AppInput",
    inheritAttrs: false,
    props: {
      modelValue: { type: String, default: "" },
    },
    setup(props: { modelValue?: string }, { attrs }: SetupContext) {
      if (typeof attrs.onKeydown === "function") {
        capturedSearchInputHandlers.push(attrs.onKeydown as (event: KeyboardEvent) => void);
      }
      return () =>
        h("input", {
          type: attrs.type,
          name: attrs.name,
          value: props.modelValue,
        });
    },
  },
}));

vi.mock("@/domains/remote/DesktopPeerSwitcher.vue", () => ({
  default: { name: "DesktopPeerSwitcher", setup: () => () => null },
}));

vi.mock("@/domains/remote/RemoteInstanceButton.vue", () => ({
  default: { name: "RemoteInstanceButton", setup: () => () => null },
}));

vi.mock("@/domains/remote/desktopPeerSwitcher", () => ({
  useDesktopPeerSwitcher: () => ({ available: ref(false) }),
  useOptionalDesktopPeerSwitcher: () => undefined,
}));

vi.mock("@/domains/room/SkillMessageEditor.vue", () => ({
  default: {
    name: "SkillMessageEditor",
    setup(_props: Record<string, unknown>, { expose }: SetupContext) {
      const focus = vi.fn();
      const blur = vi.fn();
      const dismissQuery = vi.fn();
      expose({ focus, blur, dismissQuery });
      return () => h("div", { class: "mock-skill-editor" });
    },
  },
}));

vi.mock("@/domains/room/ComposerAutocompletePopup.vue", () => ({
  default: {
    name: "ComposerAutocompletePopup",
    setup(_props: Record<string, unknown>, { expose }: SetupContext) {
      expose({
        pickerOpen: false,
        activeDescendant: undefined,
        handleKeydown: () => false,
      });
      return () => null;
    },
  },
}));

vi.mock("@/domains/room/RoomModelPicker.vue", () => ({
  default: {
    name: "RoomModelPicker",
    setup: () => () => null,
  },
}));

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  const TabsList = (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
    h("div", { role: "tablist", class: attrs.class }, slots.default?.());

  const TabsTrigger = (props: { value?: string }, { attrs, slots }: SetupContext) =>
    h(
      "button",
      {
        type: "button",
        role: "tab",
        class: attrs.class,
        "data-tab": props.value,
        "aria-keyshortcuts": attrs["aria-keyshortcuts"],
      },
      slots.default?.(),
    );

  const SplitterPanel = {
    name: "SplitterPanel",
    props: {
      id: { type: String, default: undefined },
      defaultSize: { type: Number, default: 280 },
      collapsedSize: { type: Number, default: 0 },
    },
    setup(
      props: { id?: string; defaultSize?: number; collapsedSize?: number },
      { attrs, slots, expose }: SetupContext,
    ) {
      const threshold = props.collapsedSize ?? 0;
      const isCollapsed = ref((props.defaultSize ?? 280) <= threshold);
      function collapse(): void {
        isCollapsed.value = true;
      }
      function resize(size: number): void {
        isCollapsed.value = size <= threshold;
      }
      expose({ isCollapsed, collapse, resize });
      return () =>
        h(
          "div",
          {
            id: props.id,
            class: attrs.class,
            "data-collapsed": String(isCollapsed.value),
            "data-collapsed-size": String(threshold),
          },
          slots.default?.({ isCollapsed: isCollapsed.value }),
        );
    },
  };

  const SplitterResizeHandle = {
    name: "SplitterResizeHandle",
    props: {
      disabled: { type: Boolean, default: false },
      tabindex: { type: Number, default: 0 },
    },
    setup(props: { disabled: boolean; tabindex: number }, { attrs }: SetupContext) {
      return () =>
        h("div", {
          class: attrs.class,
          "data-disabled": props.disabled ? "true" : "false",
          tabindex: props.tabindex,
          ...(attrs["data-drawer-resize-handle"] !== undefined
            ? { "data-drawer-resize-handle": "" }
            : {}),
          ...(attrs["aria-label"] !== undefined ? { "aria-label": attrs["aria-label"] } : {}),
        });
    },
  };

  return {
    ...actual,
    TabsList,
    TabsTrigger,
    SplitterGroup: passthrough,
    SplitterPanel,
    SplitterResizeHandle,
    DialogRoot: (props: { open?: boolean }, { slots }: SetupContext) =>
      props.open ? h("div", { role: "dialog", "data-state": "open" }, slots.default?.()) : null,
    DialogPortal: passthrough,
    DialogOverlay: () => h("div"),
    DialogContent: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) => {
      capturedDetailsDrawerHandlers.onInteractOutside =
        typeof attrs.onInteractOutside === "function"
          ? (attrs.onInteractOutside as (event: Event) => void)
          : null;
      capturedDetailsDrawerHandlers.onEscapeKeyDown =
        typeof attrs.onEscapeKeyDown === "function"
          ? (attrs.onEscapeKeyDown as (event: Event) => void)
          : null;
      return h("div", slots.default?.());
    },
    DialogTitle: (_props: Record<string, unknown>, { slots }: SetupContext) =>
      h("h2", slots.default?.()),
  };
});

import MessageDetails from "@/domains/room/MessageDetails.vue";
import RoomComposer from "@/domains/room/RoomComposer.vue";
import RoomConversationHeader from "@/domains/room/RoomConversationHeader.vue";
import RoomWorkbench from "@/domains/room/RoomWorkbench.vue";
import TaskDetails from "@/domains/room/TaskDetails.vue";
import { roomFixture } from "../../fixtures/room";

interface MockNode {
  tag: string;
  props: Record<string, unknown>;
  parent: MockNode | null;
  children: MockNode[];
  value?: string;
  focus?: () => void;
  select?: () => void;
  querySelector?: (selector: string) => MockNode | null;
}

function createMockRenderer(onInputCreated?: (node: MockNode) => void) {
  function findInTree(node: MockNode, selector: string): MockNode | null {
    if (
      selector === "input[type='search']" &&
      node.tag === "input" &&
      node.props.type === "search"
    ) {
      return node;
    }
    for (const child of node.children) {
      const match = findInTree(child, selector);
      if (match) {
        return match;
      }
    }
    return null;
  }

  return createRenderer<MockNode, MockNode>({
    patchProp: (el, key, _prev, next) => {
      el.props[key] = next;
      if (key === "value" && el.tag === "input") {
        el.value = typeof next === "string" ? next : "";
      }
    },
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
    createElement: (tag): MockNode => {
      const node: MockNode = {
        tag,
        props: {},
        parent: null,
        children: [],
        querySelector: (selector) => findInTree(node, selector),
      };
      if (tag === "input") {
        node.value = "";
        node.focus = vi.fn();
        node.select = vi.fn();
        onInputCreated?.(node);
      }
      return node;
    },
    createText: (): MockNode => ({ tag: "#text", props: {}, parent: null, children: [] }),
    createComment: (): MockNode => ({ tag: "#comment", props: {}, parent: null, children: [] }),
    setText: () => undefined,
    setElementText: () => undefined,
    parentNode: (node) => node.parent,
    nextSibling: (node) => {
      const parent = node.parent;
      if (!parent) {
        return null;
      }
      const index = parent.children.indexOf(node);
      return index >= 0 && index + 1 < parent.children.length ? parent.children[index + 1] : null;
    },
  });
}

describe("RoomConversationHeader, RoomComposer, RoomWorkbench & workbench shortcuts", () => {
  let compactMatches = false;
  let mobileMatches = false;
  let keydownListeners: Array<(event: KeyboardEvent) => void> = [];
  let activeModalSelector: string | null = null;

  beforeEach(() => {
    capturedSearchInputHandlers.length = 0;
    capturedDetailsDrawerHandlers.onInteractOutside = null;
    capturedDetailsDrawerHandlers.onEscapeKeyDown = null;
    compactMatches = false;
    mobileMatches = false;
    keydownListeners = [];
    activeModalSelector = null;
    setActivePinia(createPinia());

    const sessionStorageMock = {
      getItem: () => null,
      setItem: vi.fn(),
      removeItem: vi.fn(),
      clear: vi.fn(),
      key: () => null,
      length: 0,
    };
    vi.stubGlobal("window", {
      localStorage: {
        getItem: () => null,
        setItem: vi.fn(),
        removeItem: vi.fn(),
        clear: vi.fn(),
        key: () => null,
        length: 0,
      },
      sessionStorage: sessionStorageMock,
      matchMedia: (query: string) => ({
        matches: query.includes("1024px")
          ? compactMatches
          : query.includes("720px")
            ? mobileMatches
            : false,
        media: query,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
      addEventListener: (type: string, handler: (event: KeyboardEvent) => void) => {
        if (type === "keydown") {
          keydownListeners.push(handler);
        }
      },
      removeEventListener: (type: string, handler: (event: KeyboardEvent) => void) => {
        if (type === "keydown") {
          keydownListeners = keydownListeners.filter((item) => item !== handler);
        }
      },
    });
    vi.stubGlobal("document", {
      querySelector: (selector: string) => {
        if (!activeModalSelector) {
          return null;
        }
        if (activeModalSelector === "drawer" && selector.includes(":not(.room-details-drawer)")) {
          return null;
        }
        return {} as Element;
      },
    });
    vi.stubGlobal("sessionStorage", sessionStorageMock);
    vi.stubGlobal("navigator", {
      platform: "Win32",
      userAgent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64)",
    });

    resetKeyboardShortcutsForTest();
  });

  afterEach(() => {
    resetContextMenuForTest();
    resetKeyboardShortcutsForTest();
    vi.unstubAllGlobals();
  });

  it("wires reactive tooltip shortcuts and aria-keyshortcuts in RoomConversationHeader and hides them when cancelled or mobile", async () => {
    const baseProps = {
      mobile: false,
      activeMainTab: "chat" as const,
      searchExpanded: false,
      searchActive: false,
      searchResultsOpen: false,
      searchLoading: false,
      searchResultCount: 0,
      searchHasMore: false,
      searchActiveIndex: -1,
      searchText: "",
      searchKeyword: "",
      searchDisabled: false,
      drawerOpen: false,
      isArchivedChannel: false,
      taskCreateDisabled: false,
    };

    const desktopApp = createSSRApp({
      render: () => h(RoomConversationHeader, baseProps),
    });
    desktopApp.use(createAppI18n("zh-CN"));
    const desktopHtml = await renderToString(desktopApp);

    expect(desktopHtml).toContain('data-tooltip-shortcut="Alt+1"');
    expect(desktopHtml).toContain('aria-keyshortcuts="Alt+1"');
    expect(desktopHtml).toContain('data-tooltip-shortcut="Alt+2"');
    expect(desktopHtml).toContain('aria-keyshortcuts="Alt+2"');
    expect(desktopHtml).toContain('data-tooltip-shortcut="Ctrl+F"');
    expect(desktopHtml).toContain('aria-keyshortcuts="Control+F"');
    expect(desktopHtml).toContain('data-tooltip-shortcut="Ctrl+\\"');
    expect(desktopHtml).toContain('aria-keyshortcuts="Control+\\"');

    setShortcutBinding("search-messages", {
      code: "KeyS",
      keyFallback: "s",
      mod: true,
      shift: true,
    });
    clearShortcutBinding("toggle-right-panel");

    const updatedApp = createSSRApp({
      render: () => h(RoomConversationHeader, baseProps),
    });
    updatedApp.use(createAppI18n("zh-CN"));
    const updatedHtml = await renderToString(updatedApp);

    expect(updatedHtml).toContain('data-tooltip-shortcut="Ctrl+Shift+S"');
    expect(updatedHtml).toContain('aria-keyshortcuts="Control+Shift+S"');
    expect(updatedHtml).not.toContain('data-tooltip-shortcut="Ctrl+\\"');
    expect(updatedHtml).not.toContain('aria-keyshortcuts="Control+\\"');

    const mobileApp = createSSRApp({
      render: () => h(RoomConversationHeader, { ...baseProps, mobile: true }),
    });
    mobileApp.use(createAppI18n("zh-CN"));
    const mobileHtml = await renderToString(mobileApp);
    expect(mobileHtml).not.toContain("aria-keyshortcuts");
    expect(mobileHtml).not.toContain("Ctrl+");
    expect(mobileHtml).not.toContain("Alt+");

    resetKeyboardShortcutsForTest();
    const expandedDetailsApp = createSSRApp({
      render: () => h(RoomConversationHeader, { ...baseProps, detailsVisible: true }),
    });
    expandedDetailsApp.use(createAppI18n("zh-CN"));
    const expandedDetailsHtml = await renderToString(expandedDetailsApp);
    expect(expandedDetailsHtml).not.toContain("details-toggle");

    const archivedTasksCollapsedApp = createSSRApp({
      render: () =>
        h(RoomConversationHeader, {
          ...baseProps,
          activeMainTab: "tasks",
          isArchivedChannel: true,
          detailsVisible: false,
        }),
    });
    archivedTasksCollapsedApp.use(createAppI18n("zh-CN"));
    const archivedTasksCollapsedHtml = await renderToString(archivedTasksCollapsedApp);
    expect(archivedTasksCollapsedHtml).toContain("details-toggle");
    expect(archivedTasksCollapsedHtml).toContain("lucide-info");
    expect(archivedTasksCollapsedHtml).toContain('data-tooltip-shortcut="Ctrl+\\"');

    const openDrawerApp = createSSRApp({
      render: () =>
        h(RoomConversationHeader, {
          ...baseProps,
          drawerOpen: true,
          detailsVisible: true,
        }),
    });
    openDrawerApp.use(createAppI18n("zh-CN"));
    const openDrawerHtml = await renderToString(openDrawerApp);
    expect(openDrawerHtml).toContain("details-toggle");
    expect(openDrawerHtml).toContain('aria-expanded="true"');
  });

  it("steps search matches on unchanged Enter / Shift+Enter and ignores changed keyword or IME composition", async () => {
    const onStep = vi.fn();
    const onClose = vi.fn();

    const unchangedApp = createSSRApp({
      render: () =>
        h(RoomConversationHeader, {
          mobile: false,
          activeMainTab: "chat",
          searchExpanded: true,
          searchActive: true,
          searchResultsOpen: false,
          searchLoading: false,
          searchResultCount: 3,
          searchHasMore: false,
          searchActiveIndex: 0,
          searchText: "  deploy  ",
          searchKeyword: "deploy",
          searchDisabled: false,
          drawerOpen: false,
          isArchivedChannel: false,
          taskCreateDisabled: false,
          onStepSearchResult: onStep,
          onCloseSearch: onClose,
        }),
    });
    unchangedApp.use(createAppI18n("zh-CN"));
    await renderToString(unchangedApp);

    const onKeydown = capturedSearchInputHandlers[0];
    expect(onKeydown).toBeTypeOf("function");

    const enterEvent = {
      key: "Enter",
      shiftKey: false,
      ctrlKey: false,
      metaKey: false,
      altKey: false,
      isComposing: false,
      keyCode: 13,
      preventDefault: vi.fn(),
    } as unknown as KeyboardEvent;
    onKeydown!(enterEvent);
    expect(enterEvent.preventDefault).toHaveBeenCalledOnce();
    expect(onStep).toHaveBeenNthCalledWith(1, 1);

    const shiftEnterEvent = {
      key: "Enter",
      shiftKey: true,
      ctrlKey: false,
      metaKey: false,
      altKey: false,
      isComposing: false,
      keyCode: 13,
      preventDefault: vi.fn(),
    } as unknown as KeyboardEvent;
    onKeydown!(shiftEnterEvent);
    expect(shiftEnterEvent.preventDefault).toHaveBeenCalledOnce();
    expect(onStep).toHaveBeenNthCalledWith(2, -1);

    const imeEvent = {
      key: "Enter",
      shiftKey: false,
      ctrlKey: false,
      metaKey: false,
      altKey: false,
      isComposing: true,
      keyCode: 229,
      preventDefault: vi.fn(),
    } as unknown as KeyboardEvent;
    onKeydown!(imeEvent);
    expect(imeEvent.preventDefault).not.toHaveBeenCalled();

    onKeydown!({
      key: "Escape",
      isComposing: false,
      keyCode: 27,
      preventDefault: vi.fn(),
    } as unknown as KeyboardEvent);
    expect(onClose).toHaveBeenCalledOnce();

    capturedSearchInputHandlers.length = 0;
    const changedApp = createSSRApp({
      render: () =>
        h(RoomConversationHeader, {
          mobile: false,
          activeMainTab: "chat",
          searchExpanded: true,
          searchActive: true,
          searchResultsOpen: false,
          searchLoading: false,
          searchResultCount: 3,
          searchHasMore: false,
          searchActiveIndex: 0,
          searchText: "other",
          searchKeyword: "deploy",
          searchDisabled: false,
          drawerOpen: false,
          isArchivedChannel: false,
          taskCreateDisabled: false,
          onStepSearchResult: onStep,
        }),
    });
    changedApp.use(createAppI18n("zh-CN"));
    await renderToString(changedApp);

    const changedKeydown = capturedSearchInputHandlers[0]!;
    const changedEnterEvent = {
      key: "Enter",
      shiftKey: false,
      ctrlKey: false,
      metaKey: false,
      altKey: false,
      isComposing: false,
      keyCode: 13,
      preventDefault: vi.fn(),
    } as unknown as KeyboardEvent;
    changedKeydown(changedEnterEvent);
    expect(changedEnterEvent.preventDefault).not.toHaveBeenCalled();
    expect(onStep).toHaveBeenCalledTimes(2);
  });

  it("focuses and selects non-empty search input in focusSearchInput / focusSearch and exposes focus on RoomComposer", async () => {
    let searchInputNode: MockNode | undefined;
    const renderer = createMockRenderer((node) => {
      searchInputNode = node;
    });
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };

    const HeaderForMount = {
      ...RoomConversationHeader,
      ssrRender: undefined,
      render: () => h("form", { ref: "searchForm" }, [h("input", { type: "search" })]),
    } as unknown as typeof RoomConversationHeader;

    let headerExposed: InstanceType<typeof RoomConversationHeader> | null = null;
    const headerApp = renderer.createApp({
      render: () =>
        h(HeaderForMount, {
          mobile: false,
          activeMainTab: "chat",
          searchExpanded: true,
          searchActive: false,
          searchResultsOpen: false,
          searchLoading: false,
          searchResultCount: 0,
          searchHasMore: false,
          searchActiveIndex: -1,
          searchText: "deploy",
          searchKeyword: "deploy",
          searchDisabled: false,
          drawerOpen: false,
          isArchivedChannel: false,
          taskCreateDisabled: false,
          ref: (instance: unknown) => {
            headerExposed = instance as InstanceType<typeof RoomConversationHeader> | null;
          },
        }),
    });
    headerApp.provide(ssrContextKey, { modules: new Set() });
    headerApp.use(createAppI18n("zh-CN"));
    headerApp.mount(container);

    expect(headerExposed).not.toBeNull();
    expect(searchInputNode).toBeDefined();
    searchInputNode!.value = "deploy";

    headerExposed!.focusSearchInput();
    expect(searchInputNode!.focus).toHaveBeenCalledTimes(1);
    expect(searchInputNode!.select).toHaveBeenCalledTimes(1);

    searchInputNode!.value = "";
    headerExposed!.focusSearch();
    expect(searchInputNode!.focus).toHaveBeenCalledTimes(2);
    expect(searchInputNode!.select).toHaveBeenCalledTimes(1);
    headerApp.unmount();

    let editorFocus: (() => void) | undefined;
    const MockEditor = {
      setup(_props: Record<string, unknown>, { expose }: SetupContext) {
        editorFocus = vi.fn();
        expose({ focus: editorFocus, blur: vi.fn(), dismissQuery: vi.fn() });
        return () => h("div");
      },
    };
    const ComposerForMount = {
      ...RoomComposer,
      ssrRender: undefined,
      render: () => h(MockEditor, { ref: "editor" }),
    } as unknown as typeof RoomComposer;

    let composerExposed: InstanceType<typeof RoomComposer> | null = null;
    const composerApp = renderer.createApp({
      render: () =>
        h(ComposerForMount, {
          roomId: "room-1",
          channelId: "chan-1",
          members: [],
          sessions: [],
          sending: false,
          ref: (instance: unknown) => {
            composerExposed = instance as InstanceType<typeof RoomComposer> | null;
          },
        }),
    });
    composerApp.provide(ssrContextKey, { modules: new Set() });
    composerApp.use(createPinia());
    composerApp.use(createAppI18n("zh-CN"));
    composerApp.mount(container);

    expect(composerExposed).not.toBeNull();
    composerExposed!.focus();
    expect(editorFocus).toHaveBeenCalledOnce();
    composerApp.unmount();
  });

  it("exposes toggleNavigation / toggleDetails / expandDetails on RoomWorkbench, collapses right panel with zero rail, and wires shortcuts to detail close buttons", async () => {
    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };
    const onOpenDetails = vi.fn();
    const onCollapseDetails = vi.fn();
    const onToggleDetails = vi.fn();
    const detailsOpen = ref(false);
    const resizedSizes: number[] = [];

    const MockPanel = {
      props: {
        initialCollapsed: { type: Boolean, default: false },
      },
      setup(props: { initialCollapsed: boolean }, { expose }: SetupContext) {
        const isCollapsed = ref(props.initialCollapsed);
        expose({
          isCollapsed,
          collapse: () => {
            isCollapsed.value = true;
          },
          resize: (size: number) => {
            resizedSizes.push(size);
            isCollapsed.value = size <= 40;
          },
        });
        return () => h("div");
      },
    };

    const WorkbenchForMount = {
      ...RoomWorkbench,
      ssrRender: undefined,
      render: () =>
        h("div", [
          h(MockPanel, { ref: "navigationPanel", initialCollapsed: false }),
          h(MockPanel, { ref: "detailsPanel", initialCollapsed: true }),
        ]),
    } as unknown as typeof RoomWorkbench;

    let exposed: InstanceType<typeof RoomWorkbench> | null = null;
    const app = renderer.createApp({
      render: () =>
        h(WorkbenchForMount, {
          detailsOpen: detailsOpen.value,
          onOpenDetails,
          onCollapseDetails: () => {
            detailsOpen.value = false;
            onCollapseDetails();
          },
          onToggleDetails,
          ref: (instance: unknown) => {
            exposed = instance as InstanceType<typeof RoomWorkbench> | null;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(createPinia());
    app.use(createAppI18n("zh-CN"));
    app.mount(container);

    const preferences = usePanelPreferencesStore();
    expect(preferences.collapsed.navigation).toBe(false);
    expect(preferences.collapsed.details).toBe(true);

    exposed!.toggleNavigation();
    await nextTick();
    expect(preferences.collapsed.navigation).toBe(true);

    exposed!.toggleNavigation();
    await nextTick();
    expect(preferences.collapsed.navigation).toBe(false);

    onCollapseDetails.mockClear();
    detailsOpen.value = true;
    await nextTick();
    expect(preferences.collapsed.details).toBe(true);
    expect(detailsOpen.value).toBe(false);
    expect(onCollapseDetails).toHaveBeenCalledOnce();

    exposed!.expandDetails();
    await nextTick();
    expect(preferences.collapsed.details).toBe(false);
    expect(resizedSizes.at(-1)).toBe(300);
    expect(onToggleDetails).not.toHaveBeenCalled();
    expect(onOpenDetails).not.toHaveBeenCalled();

    exposed!.toggleDetails();
    await nextTick();
    expect(preferences.collapsed.details).toBe(true);

    exposed!.toggleDetails();
    await nextTick();
    expect(preferences.collapsed.details).toBe(false);

    app.unmount();

    compactMatches = true;
    exposed = null;
    const compactApp = renderer.createApp({
      render: () =>
        h(WorkbenchForMount, {
          detailsOpen: false,
          onOpenDetails,
          onToggleDetails,
          ref: (instance: unknown) => {
            exposed = instance as InstanceType<typeof RoomWorkbench> | null;
          },
        }),
    });
    compactApp.provide(ssrContextKey, { modules: new Set() });
    compactApp.use(createPinia());
    compactApp.use(createAppI18n("zh-CN"));
    compactApp.mount(container);

    exposed!.toggleDetails();
    expect(onToggleDetails).toHaveBeenCalledOnce();
    exposed!.expandDetails();
    expect(onOpenDetails).toHaveBeenCalledOnce();
    compactApp.unmount();

    compactMatches = false;
    const ssrPinia = createPinia();
    const collapsedSsrApp = createSSRApp({
      render: () => h(RoomWorkbench, { detailsOpen: false }),
    });
    collapsedSsrApp.use(ssrPinia);
    collapsedSsrApp.use(createAppI18n("zh-CN"));
    const collapsedHtml = await renderToString(collapsedSsrApp);
    expect(collapsedHtml).toContain('data-tooltip-shortcut="Ctrl+B"');
    expect(collapsedHtml).toContain('aria-keyshortcuts="Control+B"');
    expect(collapsedHtml).toContain('id="room-details-panel"');
    expect(collapsedHtml).toContain('data-collapsed-size="0"');
    expect(collapsedHtml).not.toContain("panel-right-close");
    expect(collapsedHtml).not.toContain("panel-right-open");
    expect(collapsedHtml).toContain(
      'room-details-resize-handle is-hidden" data-disabled="true" tabindex="-1"',
    );
    expect(collapsedHtml).not.toContain("room-context-panel");
    expect(collapsedHtml).not.toContain("room-panel-rail");

    usePanelPreferencesStore(ssrPinia).setCollapsed("details", false);
    const expandedSsrApp = createSSRApp({
      render: () =>
        h(
          RoomWorkbench,
          { detailsOpen: false },
          {
            details: ({ drawer }: { drawer: boolean }) =>
              h("div", { "data-slot-drawer": String(drawer) }),
          },
        ),
    });
    expandedSsrApp.use(ssrPinia);
    expandedSsrApp.use(createAppI18n("zh-CN"));
    const expandedHtml = await renderToString(expandedSsrApp);
    expect(expandedHtml).toContain(
      'room-details-resize-handle" data-disabled="false" tabindex="0"',
    );
    expect(expandedHtml).toContain("room-context-panel");
    expect(expandedHtml).toContain('data-slot-drawer="false"');
    expect(expandedHtml).not.toContain("panel-right-close");

    compactMatches = true;
    mobileMatches = false;
    const drawerSsrApp = createSSRApp({
      render: () =>
        h(
          RoomWorkbench,
          { detailsOpen: true },
          {
            details: ({ drawer }: { drawer: boolean }) =>
              h("div", { "data-slot-drawer": String(drawer) }),
          },
        ),
    });
    drawerSsrApp.use(createPinia());
    drawerSsrApp.use(createAppI18n("zh-CN"));
    const drawerHtml = await renderToString(drawerSsrApp);
    expect(drawerHtml).toContain('data-slot-drawer="true"');
    expect(drawerHtml).toContain('data-testid="app-resizable-drawer"');
    expect(drawerHtml).toContain("data-drawer-resize-handle");
    expect(capturedDetailsDrawerHandlers.onInteractOutside).toBeTypeOf("function");
    expect(capturedDetailsDrawerHandlers.onEscapeKeyDown).toBeTypeOf("function");

    mobileMatches = true;
    const mobileDrawerSsrApp = createSSRApp({
      render: () =>
        h(
          RoomWorkbench,
          { detailsOpen: true },
          {
            details: ({ drawer }: { drawer: boolean }) =>
              h("div", { "data-slot-drawer": String(drawer) }),
          },
        ),
    });
    mobileDrawerSsrApp.use(createPinia());
    mobileDrawerSsrApp.use(createAppI18n("zh-CN"));
    const mobileDrawerHtml = await renderToString(mobileDrawerSsrApp);
    expect(mobileDrawerHtml).toContain('data-slot-drawer="true"');
    expect(mobileDrawerHtml).not.toContain('data-testid="app-resizable-drawer"');
    expect(mobileDrawerHtml).not.toContain("data-drawer-resize-handle");
    mobileMatches = false;

    const onDrawerInteractOutside = capturedDetailsDrawerHandlers.onInteractOutside!;
    const onDrawerEscapeKeyDown = capturedDetailsDrawerHandlers.onEscapeKeyDown!;

    // 1. Clicking inside [data-context-menu-host] or while context menu is open prevents closing drawer
    openContextMenu({
      x: 100,
      y: 120,
      items: [{ id: "queue-inspect", label: "Inspect", onSelect: vi.fn() }],
    });
    const hostClickEvent = {
      target: {
        closest: (selector: string) => (selector === "[data-context-menu-host]" ? {} : null),
      },
      preventDefault: vi.fn(),
    } as unknown as Event & { preventDefault: ReturnType<typeof vi.fn> };
    onDrawerInteractOutside(hostClickEvent);
    expect(hostClickEvent.preventDefault).toHaveBeenCalledTimes(1);

    const openEscapeEvent = {
      preventDefault: vi.fn(),
    } as unknown as Event & { preventDefault: ReturnType<typeof vi.fn> };
    onDrawerEscapeKeyDown(openEscapeEvent);
    expect(openEscapeEvent.preventDefault).toHaveBeenCalledTimes(1);
    resetContextMenuForTest();

    // 2. Dismiss events already marked by AppContextMenuHost (outside pointerdown / Escape) also prevent closing drawer
    const markedPointerDown = { target: { closest: () => null } } as unknown as Event;
    markContextMenuDismissEvent(markedPointerDown);
    const wrappedOutside = {
      target: { closest: () => null },
      detail: { originalEvent: markedPointerDown },
      preventDefault: vi.fn(),
    } as unknown as Event & { preventDefault: ReturnType<typeof vi.fn> };
    onDrawerInteractOutside(wrappedOutside);
    expect(wrappedOutside.preventDefault).toHaveBeenCalledTimes(1);

    const markedEscape = {
      preventDefault: vi.fn(),
    } as unknown as Event & { preventDefault: ReturnType<typeof vi.fn> };
    markContextMenuDismissEvent(markedEscape);
    onDrawerEscapeKeyDown(markedEscape);
    expect(markedEscape.preventDefault).toHaveBeenCalledTimes(1);

    // 3. Normal outside interaction and Escape still allow closing compact drawer
    const normalOutside = {
      target: { closest: () => null },
      detail: { originalEvent: { target: { closest: () => null } } },
      preventDefault: vi.fn(),
    } as unknown as Event & { preventDefault: ReturnType<typeof vi.fn> };
    onDrawerInteractOutside(normalOutside);
    expect(normalOutside.preventDefault).not.toHaveBeenCalled();

    const normalEscape = {
      preventDefault: vi.fn(),
    } as unknown as Event & { preventDefault: ReturnType<typeof vi.fn> };
    onDrawerEscapeKeyDown(normalEscape);
    expect(normalEscape.preventDefault).not.toHaveBeenCalled();

    compactMatches = false;

    const detailsCloseApp = createSSRApp({
      render: () =>
        h("div", [
          h(MessageDetails, {
            roomId: "room-1",
            channelId: "chan-1",
            members: [],
            sessions: [],
          }),
          h(TaskDetails, {
            tasks: [],
            members: [],
            saving: false,
          }),
        ]),
    });
    detailsCloseApp.use(createPinia());
    detailsCloseApp.use(createAppI18n("zh-CN"));
    const detailsCloseHtml = await renderToString(detailsCloseApp);
    expect(detailsCloseHtml.match(/data-tooltip-shortcut="Ctrl\+\\"/g)).toHaveLength(2);
    expect(detailsCloseHtml.match(/aria-keyshortcuts="Control\+\\"/g)).toHaveLength(2);

    clearShortcutBinding("toggle-left-sidebar");
    const cancelledSsrApp = createSSRApp({
      render: () => h(RoomWorkbench, { detailsOpen: false }),
    });
    cancelledSsrApp.use(createPinia());
    cancelledSsrApp.use(createAppI18n("zh-CN"));
    const cancelledHtml = await renderToString(cancelledSsrApp);
    expect(cancelledHtml).not.toContain('data-tooltip-shortcut="Ctrl+B"');
    expect(cancelledHtml).not.toContain('aria-keyshortcuts="Control+B"');
  });

  it("registers all 8 workbench shortcuts with active, archived, modal/drawer, channel-stepping, and mobile guards", async () => {
    const fixture = roomFixture();
    const active = ref(true);
    const mobile = ref(false);
    const hasRoomContext = ref(true);
    const isArchivedChannel = ref(false);
    const drawerOpen = ref(false);
    const currentChannelId = ref("chan-1");
    const sidebarView = ref<"channels" | "files">("files");
    const activeChannels = ref([{ id: "chan-1" }, { id: "chan-2" }]);

    const roomPanel = useRoomPanel(() => fixture.messages);
    const selectChannel = vi.fn((nextId: string) => {
      currentChannelId.value = nextId;
    });
    const focusEditorInChat = vi.fn(() => {
      roomPanel.mainTab.value = "chat";
    });
    const openSearch = vi.fn(() => {
      roomPanel.mainTab.value = "chat";
    });
    const toggleNavigation = vi.fn();
    const toggleDetails = vi.fn();

    const scope = effectScope();
    scope.run(() => {
      useRoomWorkbenchShortcuts({
        active: () => active.value,
        mobile: () => mobile.value,
        hasRoomContext: () => hasRoomContext.value,
        isArchivedChannel: () => isArchivedChannel.value,
        drawerOpen: () => drawerOpen.value,
        orderedActiveChannels: () => activeChannels.value,
        currentChannelId: () => currentChannelId.value,
        sidebarView,
        activeMainTab: roomPanel.mainTab,
        selectChannel,
        focusEditorInChat,
        openSearch,
        toggleNavigation,
        toggleDetails,
      });
    });

    function fireShortcut(init: {
      code: string;
      key: string;
      ctrlKey?: boolean;
      altKey?: boolean;
    }) {
      const event = {
        code: init.code,
        key: init.key,
        ctrlKey: Boolean(init.ctrlKey),
        metaKey: false,
        shiftKey: false,
        altKey: Boolean(init.altKey),
        repeat: false,
        isComposing: false,
        keyCode: 0,
        preventDefault: vi.fn(),
        stopPropagation: vi.fn(),
      } as unknown as KeyboardEvent;
      for (const listener of [...keydownListeners]) {
        listener(event);
      }
      return event;
    }

    try {
      expect(keydownListeners.length).toBeGreaterThan(0);

      // 1. switch-tab-tasks (Alt+2) switches sidebarView to channels and mainTab to tasks
      fireShortcut({ code: "Digit2", key: "2", altKey: true });
      await nextTick();
      expect(sidebarView.value).toBe("channels");
      expect(roomPanel.mainTab.value).toBe("tasks");

      // 2. focus-composer (Ctrl+I) restores sidebarView and delegates to focusEditorInChat
      sidebarView.value = "files";
      fireShortcut({ code: "KeyI", key: "i", ctrlKey: true });
      expect(sidebarView.value).toBe("channels");
      expect(roomPanel.mainTab.value).toBe("chat");
      expect(focusEditorInChat).toHaveBeenCalledOnce();

      // 3. search-messages (Ctrl+F) from tasks tab switches back to chat and calls openSearch
      fireShortcut({ code: "Digit2", key: "2", altKey: true });
      sidebarView.value = "files";
      fireShortcut({ code: "KeyF", key: "f", ctrlKey: true });
      expect(sidebarView.value).toBe("channels");
      expect(roomPanel.mainTab.value).toBe("chat");
      expect(openSearch).toHaveBeenCalledOnce();

      // 4. switch-tab-chat (Alt+1)
      fireShortcut({ code: "Digit2", key: "2", altKey: true });
      fireShortcut({ code: "Digit1", key: "1", altKey: true });
      expect(roomPanel.mainTab.value).toBe("chat");

      // 5. toggle-left-sidebar (Ctrl+B) & toggle-right-panel (Ctrl+\)
      fireShortcut({ code: "KeyB", key: "b", ctrlKey: true });
      expect(toggleNavigation).toHaveBeenCalledOnce();
      fireShortcut({ code: "Backslash", key: "\\", ctrlKey: true });
      expect(toggleDetails).toHaveBeenCalledOnce();

      // Compact drawer open allows Ctrl+\ self-toggle, while blocking modal prevents it
      drawerOpen.value = true;
      activeModalSelector = "drawer";
      fireShortcut({ code: "Backslash", key: "\\", ctrlKey: true });
      expect(toggleDetails).toHaveBeenCalledTimes(2);

      activeModalSelector = "modal";
      fireShortcut({ code: "Backslash", key: "\\", ctrlKey: true });
      expect(toggleDetails).toHaveBeenCalledTimes(2);
      activeModalSelector = null;
      drawerOpen.value = false;

      // 6. prev-channel (Ctrl+[) & next-channel (Ctrl+])
      const nextEvent = fireShortcut({ code: "BracketRight", key: "]", ctrlKey: true });
      expect(nextEvent.preventDefault).toHaveBeenCalledOnce();
      expect(selectChannel).toHaveBeenNthCalledWith(1, "chan-2");
      expect(currentChannelId.value).toBe("chan-2");

      const prevEvent = fireShortcut({ code: "BracketLeft", key: "[", ctrlKey: true });
      expect(prevEvent.preventDefault).toHaveBeenCalledOnce();
      expect(selectChannel).toHaveBeenNthCalledWith(2, "chan-1");
      expect(currentChannelId.value).toBe("chan-1");

      // 7. Archived channel disables focus-composer
      isArchivedChannel.value = true;
      fireShortcut({ code: "Digit2", key: "2", altKey: true });
      const archivedComposerEvent = fireShortcut({ code: "KeyI", key: "i", ctrlKey: true });
      expect(archivedComposerEvent.preventDefault).not.toHaveBeenCalled();
      expect(roomPanel.mainTab.value).toBe("tasks");
      expect(focusEditorInChat).toHaveBeenCalledOnce();
      isArchivedChannel.value = false;

      // 8. KeepAlive deactivation blocks all shortcuts until re-activated
      active.value = false;
      expect(
        fireShortcut({ code: "Digit1", key: "1", altKey: true }).preventDefault,
      ).not.toHaveBeenCalled();
      expect(
        fireShortcut({ code: "KeyB", key: "b", ctrlKey: true }).preventDefault,
      ).not.toHaveBeenCalled();
      expect(toggleNavigation).toHaveBeenCalledTimes(1);

      active.value = true;
      fireShortcut({ code: "KeyB", key: "b", ctrlKey: true });
      expect(toggleNavigation).toHaveBeenCalledTimes(2);

      // 9. Mobile viewport disables all workbench shortcuts
      mobile.value = true;
      expect(
        fireShortcut({ code: "KeyB", key: "b", ctrlKey: true }).preventDefault,
      ).not.toHaveBeenCalled();
      expect(toggleNavigation).toHaveBeenCalledTimes(2);
    } finally {
      scope.stop();
    }
  });
});
