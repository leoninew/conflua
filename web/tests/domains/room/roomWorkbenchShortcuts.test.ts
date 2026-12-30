import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  KeepAlive,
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

import { createAppI18n } from "@/i18n";
import { roomCacheKey } from "@/services/cacheKeys";
import {
  clearShortcutBinding,
  resetKeyboardShortcutsForTest,
  setShortcutBinding,
} from "@/services/keyboardShortcuts";
import { useChannelsStore } from "@/stores/channels";
import { usePanelPreferencesStore } from "@/stores/panelPreferences";
import { useRoomsStore } from "@/stores/rooms";

const capturedSearchInputHandlers: Array<(event: KeyboardEvent) => void> = [];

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

vi.mock("@/domains/remote/ProjectDeviceShuttle.vue", () => ({
  default: {
    name: "ProjectDeviceShuttle",
    setup: () => () => null,
  },
}));

vi.mock("@/domains/remote/DesktopPeerSwitcher.vue", () => ({
  default: {
    name: "DesktopPeerSwitcher",
    setup: () => () => null,
  },
}));

vi.mock("@/domains/remote/desktopPeerSwitcher", () => ({
  useDesktopPeerSwitcher: () => ({ available: ref(false) }),
  useOptionalDesktopPeerSwitcher: () => undefined,
}));

vi.mock("@/domains/remote/RemoteInstanceButton.vue", () => ({
  default: {
    name: "RemoteInstanceButton",
    setup: () => () => null,
  },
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

const mockRoomFixture = vi.hoisted(() => ({
  room: {
    id: "conflua",
    name: "Conflua",
    description: "",
    workspacePath: "D:/SourceCodes/mywork/conflua",
    repositoryKey: null,
    createdAt: "2026-12-17T00:00:00Z",
    updatedAt: "2026-12-17T00:00:00Z",
  },
}));

vi.mock("@/services/roomApi", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    fetchRooms: vi.fn().mockResolvedValue([mockRoomFixture.room]),
    fetchRoom: vi
      .fn()
      .mockImplementation(
        async (_roomId: string, _query: unknown, _signal: unknown, channelId = "chan-1") => ({
          eventId: 10,
          room: mockRoomFixture.room,
          members: [],
          groups: [],
          sessions: [],
          messages: [],
          hasMore: false,
          hasNewer: false,
          nextBeforeSeq: null,
          nextAfterSeq: null,
          channelId,
          status: channelId === "chan-arch" ? "archived" : "active",
          archivedAt: channelId === "chan-arch" ? "2026-12-17T00:00:00Z" : null,
          workingPath: mockRoomFixture.room.workspacePath,
        }),
      ),
    fetchRoomMetadata: vi.fn().mockResolvedValue({
      room: mockRoomFixture.room,
      members: [],
      groups: [],
      sessions: [],
      channelId: "chan-1",
      status: "active",
      archivedAt: null,
      workingPath: mockRoomFixture.room.workspacePath,
    }),
    fetchRoomMessages: vi.fn().mockResolvedValue({
      messages: [],
      hasMore: false,
      nextBeforeSeq: null,
      hasNewer: false,
    }),
    fetchRoomSessions: vi.fn().mockResolvedValue([]),
    fetchRoomSkills: vi.fn().mockResolvedValue({ skills: [], issues: [] }),
  };
});

vi.mock("@/services/channelApi", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    fetchChannels: vi.fn().mockResolvedValue([
      {
        id: "chan-1",
        roomId: "conflua",
        name: "Default",
        description: "",
        workingPath: mockRoomFixture.room.workspacePath,
        isDefault: true,
        status: "active",
        workspaceKind: "existing",
        createdAt: null,
      },
      {
        id: "chan-2",
        roomId: "conflua",
        name: "API",
        description: "",
        workingPath: mockRoomFixture.room.workspacePath,
        isDefault: false,
        status: "active",
        workspaceKind: "existing",
        createdAt: null,
      },
      {
        id: "chan-arch",
        roomId: "conflua",
        name: "Old",
        description: "",
        workingPath: mockRoomFixture.room.workspacePath,
        isDefault: false,
        status: "archived",
        workspaceKind: "existing",
        createdAt: null,
        archivedAt: "2026-12-17T00:00:00Z",
      },
    ]),
  };
});

vi.mock("@/services/appInfoApi", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    fetchAppInfo: vi.fn().mockResolvedValue({ sessionNameMaxLength: 64 }),
  };
});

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
    DialogContent: (_props: Record<string, unknown>, { slots }: SetupContext) =>
      h("div", slots.default?.()),
    DialogTitle: (_props: Record<string, unknown>, { slots }: SetupContext) =>
      h("h2", slots.default?.()),
  };
});

import MessageDetails from "@/domains/room/MessageDetails.vue";
import RoomComposer from "@/domains/room/RoomComposer.vue";
import RoomConversationHeader from "@/domains/room/RoomConversationHeader.vue";
import RoomPage from "@/domains/room/RoomPage.vue";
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

describe("RoomConversationHeader, RoomComposer & RoomWorkbench shortcuts", () => {
  let compactMatches = false;
  let mobileMatches = false;
  let keydownListeners: Array<(event: KeyboardEvent) => void> = [];
  let activeModalSelector: string | null = null;

  beforeEach(() => {
    capturedSearchInputHandlers.length = 0;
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

    // Customizing and cancelling shortcuts updates tooltips and aria-keyshortcuts reactively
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

    // Mobile view hides all PC shortcut hints
    const mobileApp = createSSRApp({
      render: () => h(RoomConversationHeader, { ...baseProps, mobile: true }),
    });
    mobileApp.use(createAppI18n("zh-CN"));
    const mobileHtml = await renderToString(mobileApp);
    expect(mobileHtml).not.toContain("aria-keyshortcuts");
    expect(mobileHtml).not.toContain("Ctrl+");
    expect(mobileHtml).not.toContain("Alt+");

    // Desktop expanded right panel hides details-toggle; archived tasks tab still shows it when collapsed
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

    // Compact/mobile open drawer keeps details-toggle mounted with aria-expanded="true" for focus return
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

    // Changed keyword falls back to regular form submission instead of stepping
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

    // RoomComposer exposes focus() delegating to SkillMessageEditor.focus()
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

    // Passive drawer-open requests (e.g. clicking a sidebar member or task) must not auto-expand a collapsed desktop right panel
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

    // Compact mode (721-1024px): toggleDetails emits toggleDetails and expandDetails emits openDetails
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

    // SSR check for RoomWorkbench: default state collapses right panel with zero rail and hides/disables resize handle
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

    // Expanded right panel re-enables resize handle and mounts context panel without footer/rail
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

    // Compact/mobile drawer passes drawer=true to #details slot
    compactMatches = true;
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
    compactMatches = false;

    // Right panel close buttons in MessageDetails & TaskDetails carry the toggle-right-panel shortcut tooltip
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

  it("registers all 8 RoomPage shortcuts with KeepAlive activation, archived, and mobile guards", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const roomsStore = useRoomsStore(pinia);
    const channelsStore = useChannelsStore(pinia);

    const fixture = roomFixture();
    fixture.room = { ...fixture.room, ...mockRoomFixture.room };
    roomsStore.rooms = [fixture.room];
    const channel1 = {
      id: "chan-1",
      roomId: fixture.room.id,
      name: "Default",
      description: "",
      workingPath: fixture.room.workspacePath,
      isDefault: true,
      status: "active" as const,
      workspaceKind: "existing" as const,
      createdAt: null,
    };
    const channel2 = {
      ...channel1,
      id: "chan-2",
      name: "API",
      isDefault: false,
    };
    const archivedChannel = {
      ...channel1,
      id: "chan-arch",
      name: "Old",
      isDefault: false,
      status: "archived" as const,
      archivedAt: "2026-12-17T00:00:00Z",
    };

    roomsStore.snapshots[roomsStore.snapshotKey(fixture.room.id, "chan-1")] = {
      ...fixture,
      status: "active",
    };
    roomsStore.snapshots[roomsStore.snapshotKey(fixture.room.id, "chan-2")] = {
      ...fixture,
      status: "active",
    };
    roomsStore.snapshots[roomsStore.snapshotKey(fixture.room.id, "chan-arch")] = {
      ...fixture,
      status: "archived",
      archivedAt: "2026-12-17T00:00:00Z",
    };
    channelsStore.byRoom[roomCacheKey(fixture.room.id, "channels")] = [
      channel1,
      channel2,
      archivedChannel,
    ];
    channelsStore.loadedRooms[roomCacheKey(fixture.room.id, "channels")] = true;

    const router = createRouter({
      history: createMemoryHistory(),
      routes: [
        {
          path: "/",
          name: "room",
          component: { render: () => h("div") },
        },
        {
          path: "/room/:roomId",
          name: "room-entry",
          component: { render: () => h("div") },
        },
        {
          path: "/channel/:channelId",
          name: "channel",
          component: { render: () => h("div") },
        },
        {
          path: "/preferences",
          name: "preferences",
          component: { render: () => h("div") },
        },
      ],
    });
    await router.push("/channel/chan-1");
    await router.isReady();
    const pushSpy = vi.spyOn(router, "push").mockImplementation(async (to) => {
      const target = to as { name?: string; params?: { channelId?: string } };
      if (target.name === "channel" && target.params?.channelId) {
        await router.replace(`/channel/${target.params.channelId}`);
      }
    });

    const composerFocusMock = vi.fn();
    const headerFocusSearchMock = vi.fn();
    const toggleNavigationMock = vi.fn();
    const toggleDetailsMock = vi.fn();

    const MockWorkbench = {
      setup(_props: Record<string, unknown>, { expose }: SetupContext) {
        expose({
          toggleNavigation: toggleNavigationMock,
          toggleDetails: toggleDetailsMock,
        });
        return () => h("div");
      },
    };
    const MockComposer = {
      setup(_props: Record<string, unknown>, { expose }: SetupContext) {
        expose({
          focus: composerFocusMock,
          reset: vi.fn(),
          quote: vi.fn(),
          expand: vi.fn(),
          collapse: vi.fn(),
          selectOnlyMember: vi.fn(),
          selectMember: vi.fn(),
          selectSenderIfEmpty: vi.fn(),
          clearMemberSelection: vi.fn(),
          selectGroup: vi.fn(),
          focusMember: vi.fn().mockResolvedValue(undefined),
          focusGroup: vi.fn().mockResolvedValue(undefined),
        });
        return () => h("div");
      },
    };
    const MockHeader = {
      setup(_props: Record<string, unknown>, { expose }: SetupContext) {
        expose({
          focusSearchInput: headerFocusSearchMock,
          focusSearch: headerFocusSearchMock,
        });
        return () => h("div");
      },
    };

    const RoomPageForMount = {
      ...RoomPage,
      ssrRender: undefined,
      render: () =>
        h("div", [
          h(MockWorkbench, { ref: "workbench" }),
          h(MockComposer, { ref: "composer" }),
          h(MockHeader, { ref: "conversationHeader" }),
        ]),
    } as unknown as typeof RoomPage;

    const showRoom = ref(true);
    const routeChannelId = ref("chan-1");
    let roomPageSetupState: Record<string, unknown> | undefined;
    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };
    const app = renderer.createApp({
      render: () =>
        h(KeepAlive, null, {
          default: () =>
            showRoom.value
              ? h(RoomPageForMount, {
                  key: "room-workbench",
                  roomId: fixture.room.id,
                  channelId: routeChannelId.value,
                  onVnodeMounted: (vnode) => {
                    roomPageSetupState = (
                      vnode.component as unknown as { setupState?: Record<string, unknown> }
                    )?.setupState;
                  },
                })
              : h("div", { key: "secondary" }),
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(router);
    app.use(createAppI18n("zh-CN"));
    app.mount(container);
    await vi.waitFor(() => {
      expect(roomPageSetupState).toBeDefined();
      expect(roomPageSetupState!.snapshot).toBeDefined();
    });
    expect(roomPageSetupState!.active).toBe(true);
    expect(roomPageSetupState!.mobile).toBe(false);
    expect(keydownListeners.length).toBeGreaterThan(0);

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

    // 1. switch-tab-tasks (Alt+2) & switch-tab-chat (Alt+1)
    // Switching from chat to tasks clears stale message detail target so TaskDetails shows instead
    const selectedMessage = fixture.messages[0]!;
    (
      roomPageSetupState!.roomPanel as { selectMessage: (msg: typeof selectedMessage) => void }
    ).selectMessage(selectedMessage);
    expect(roomPageSetupState!.showingTaskDetails).toBe(false);
    fireShortcut({ code: "Digit2", key: "2", altKey: true });
    expect(roomPageSetupState!.activeMainTab).toBe("tasks");
    expect(roomPageSetupState!.showingTaskDetails).toBe(true);
    expect(roomPageSetupState!.detailTarget).toBeUndefined();

    // 2. focus-composer (Ctrl+I) switches from tasks back to chat and focuses composer
    fireShortcut({ code: "KeyI", key: "i", ctrlKey: true });
    await nextTick();
    expect(roomPageSetupState!.activeMainTab).toBe("chat");
    expect(composerFocusMock).toHaveBeenCalledOnce();

    // 3. search-messages (Ctrl+F) from tasks tab switches back to chat and focuses search input
    fireShortcut({ code: "Digit2", key: "2", altKey: true });
    expect(roomPageSetupState!.activeMainTab).toBe("tasks");
    fireShortcut({ code: "KeyF", key: "f", ctrlKey: true });
    await nextTick();
    expect(roomPageSetupState!.activeMainTab).toBe("chat");
    expect(headerFocusSearchMock).toHaveBeenCalledOnce();

    // 4. switch-tab-chat (Alt+1)
    fireShortcut({ code: "Digit2", key: "2", altKey: true });
    fireShortcut({ code: "Digit1", key: "1", altKey: true });
    expect(roomPageSetupState!.activeMainTab).toBe("chat");

    // 5. toggle-left-sidebar (Ctrl+B) & toggle-right-panel (Ctrl+\)
    fireShortcut({ code: "KeyB", key: "b", ctrlKey: true });
    expect(toggleNavigationMock).toHaveBeenCalledOnce();
    fireShortcut({ code: "Backslash", key: "\\", ctrlKey: true });
    expect(toggleDetailsMock).toHaveBeenCalledOnce();

    // Compact details drawer open still allows Ctrl+\ self-toggle, while real modal blocks it
    roomPageSetupState!.drawerOpen = true;
    activeModalSelector = "drawer";
    fireShortcut({ code: "Backslash", key: "\\", ctrlKey: true });
    expect(toggleDetailsMock).toHaveBeenCalledTimes(2);

    activeModalSelector = "modal";
    fireShortcut({ code: "Backslash", key: "\\", ctrlKey: true });
    expect(toggleDetailsMock).toHaveBeenCalledTimes(2);
    activeModalSelector = null;
    roomPageSetupState!.drawerOpen = false;

    // 6. prev-channel (Ctrl+[) & next-channel (Ctrl+])
    const nextEvent = fireShortcut({ code: "BracketRight", key: "]", ctrlKey: true });
    expect(nextEvent.preventDefault).toHaveBeenCalledOnce();
    await vi.waitFor(() => {
      expect(roomPageSetupState!.currentChannelId).toBe("chan-2");
      expect(pushSpy).toHaveBeenCalledTimes(1);
    });

    const prevEvent = fireShortcut({ code: "BracketLeft", key: "[", ctrlKey: true });
    expect(prevEvent.preventDefault).toHaveBeenCalledOnce();
    await vi.waitFor(() => {
      expect(roomPageSetupState!.currentChannelId).toBe("chan-1");
      expect(pushSpy).toHaveBeenCalledTimes(2);
    });

    // 7. Archived channel disables focus-composer
    roomPageSetupState!.currentChannelId = "chan-arch";
    fireShortcut({ code: "Digit2", key: "2", altKey: true });
    await nextTick();
    const archivedComposerEvent = fireShortcut({ code: "KeyI", key: "i", ctrlKey: true });
    await nextTick();
    expect(archivedComposerEvent.preventDefault).not.toHaveBeenCalled();
    expect(roomPageSetupState!.activeMainTab).toBe("tasks");
    expect(composerFocusMock).toHaveBeenCalledOnce();
    roomPageSetupState!.currentChannelId = "chan-1";

    // 8. KeepAlive deactivation blocks all workbench shortcuts until re-activated
    showRoom.value = false;
    await nextTick();
    const deactivatedTabEvent = fireShortcut({ code: "Digit1", key: "1", altKey: true });
    const deactivatedSidebarEvent = fireShortcut({ code: "KeyB", key: "b", ctrlKey: true });
    expect(deactivatedTabEvent.preventDefault).not.toHaveBeenCalled();
    expect(deactivatedSidebarEvent.preventDefault).not.toHaveBeenCalled();
    expect(toggleNavigationMock).toHaveBeenCalledTimes(1);

    showRoom.value = true;
    await nextTick();
    fireShortcut({ code: "KeyB", key: "b", ctrlKey: true });
    expect(toggleNavigationMock).toHaveBeenCalledTimes(2);

    // 9. Mobile viewport disables all workbench shortcuts
    roomPageSetupState!.mobile = true;
    const mobileSidebarEvent = fireShortcut({ code: "KeyB", key: "b", ctrlKey: true });
    expect(mobileSidebarEvent.preventDefault).not.toHaveBeenCalled();
    expect(toggleNavigationMock).toHaveBeenCalledTimes(2);

    app.unmount();
  });
});
